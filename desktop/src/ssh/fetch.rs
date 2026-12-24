//! A file of the computer that a chat runs on, after a click on its name. It comes over the
//! connection of the chat into a folder of its own, and what opens here is a copy. Nobody
//! can write into it, for nothing of that would go back.
use super::{
    files::{FIRST, Way, next},
    *,
};
use crate::{open::Open, toast::Toast};
use huddlemux_core::{
    remote::bridge::{
        fetch::{FEATURE, LARGEST},
        files::{PIECE, decode, fresh, name as kept, shrink, sweep},
    },
    system,
};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicU64,
    time::SystemTime,
};

/// The folder of Ortak with the copies. They go when they were not made lately.
const FOLDER: &str = "ssh-opened";
/// All copies together take no more room than this.
const ROOM: u64 = 1024 * 1024 * 1024;
/// Windows reads what these name as soon as it shows them, also on another computer.
const SIGNS: &[&str] = &[
    "appref-ms",
    "deskthemepack",
    "library-ms",
    "lnk",
    "pif",
    "scf",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "theme",
    "themepack",
    "url",
    "website",
];
const DISK: &str = "Dosya bu bilgisayara yazılamadı. Diskte yer kaldığından emin ol.";
const ODD: &str = "Uzak bilgisayar dosyayı eksik gönderdi. Yeniden dene.";

/// The file that is on its way. There is one at most: a click on another one stops it.
pub struct Fetching {
    number: u64,
    /// As the answer names it.
    asked: String,
    line: Option<u32>,
    space: String,
    way: Arc<Way>,
}
impl Drop for Fetching {
    fn drop(&mut self) {
        self.way.stop.store(true, Ordering::Release)
    }
}

/// Runs on a worker and gives the path of the copy.
fn bring(
    pipe: &Pipe,
    (root, key): (&str, u64),
    asked: &str,
    folder: &Path,
    way: &Way,
) -> Result<PathBuf, String> {
    let ask = |mut request: Value| {
        request["op"] = json!(FEATURE);
        request["project"] = json!(root);
        match pipe.exchange(request) {
            Err(_) if pipe.closed() => Err("Bağlantı kesildi. Dosya getirilemedi.".into()),
            reply => reply.map(|(_, reply)| reply),
        }
    };
    let told = ask(json!({"name":asked,"key":key}))?;
    let id = get(&told, "file");
    let size = told["size"].as_u64().filter(|size| *size <= LARGEST);
    let size = size.filter(|_| safe_id(&id)).ok_or(ODD)?;
    way.all.store(size, Ordering::Relaxed);
    let brought = fits(asked, &get(&told, "name"))
        .and_then(|name| {
            shrink(folder, ROOM - size);
            fresh(folder, &name)
        })
        .and_then(|made| made.ok_or(DISK.into()))
        .and_then(|(_, path, mut file)| {
            // What does not come whole is of no use.
            let half = Half(Some(path));
            let (mut at, mut piece) = (0, FIRST);
            while at < size {
                if way.stop.load(Ordering::Acquire) {
                    return Err(String::new());
                }
                let since = Instant::now();
                let most = piece.min(PIECE) as u64;
                let reply = ask(json!({"file":id,"at":at,"most":most}))?;
                let bytes = reply["data"].as_str().and_then(decode).ok_or(ODD)?;
                let count = bytes.len() as u64;
                if count == 0 || count > most.min(size - at) {
                    return Err(ODD.into());
                }
                file.write_all(&bytes).map_err(|_| DISK)?;
                at += count;
                way.done.store(at, Ordering::Relaxed);
                piece = next(piece, since.elapsed())
            }
            finish(half.path(), file)?;
            Ok(half.whole())
        });
    if brought.is_err() && !pipe.closed() {
        let _ = ask(json!({"file":id,"drop":true}));
    }
    brought
}
fn ending(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let ending = Path::new(last).extension().unwrap_or_default();
    ending.to_string_lossy().to_lowercase()
}
/// The name that the copy gets. The file there can have another one than somebody pressed,
/// since a link may have led to it, but not one of another kind. Both are looked at as this
/// disk will have them: there a dot at the end is gone and says no longer that it was there.
fn fits(asked: &str, name: &str) -> Result<String, String> {
    let name = kept(name);
    let kind = ending(&name);
    let shown = clean(&name);
    if SIGNS.contains(&&*kind) || name.eq_ignore_ascii_case("desktop.ini") {
        return Err(format!(
            "{shown} bir Windows kısayolu. Güvenlik için getirilmedi."
        ));
    }
    if kind != ending(&kept(asked)) {
        return Err(format!(
            "Bu ad başka türden bir dosyaya götürüyor: {shown}. Getirilmedi."
        ));
    }
    Ok(name)
}
/// A copy that is not whole yet. It goes when nothing more comes of it.
struct Half(Option<PathBuf>);
impl Half {
    fn path(&self) -> &Path {
        self.0.as_deref().unwrap_or(Path::new(""))
    }
    fn whole(mut self) -> PathBuf {
        self.0.take().unwrap_or_default()
    }
}
impl Drop for Half {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
            // The folder was made for it alone, and only an empty one goes.
            let _ = path.parent().map(fs::remove_dir);
        }
    }
}
/// It is a copy from another computer, and says so to the programs that open it.
fn finish(path: &Path, file: File) -> Result<(), &'static str> {
    file.sync_all().map_err(|_| DISK)?;
    #[cfg(windows)]
    {
        // Office opens such a file in its protected view. Not every disk can keep it.
        const BARE: &str = "Bu diskte dosyanın başka bilgisayardan geldiği işaretlenemiyor. Güvenlik için açılmadı.";
        let mut zone = path.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        let marked = fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok();
        let office = ["docx", "odt", "pptx", "xlsx"].contains(&&*ending(&path.to_string_lossy()));
        if office && !marked {
            return Err(BARE);
        }
    }
    let rights = file.metadata().map(|about| about.permissions());
    let shut = rights.and_then(|mut rights| {
        rights.set_readonly(true);
        fs::set_permissions(path, rights)
    });
    shut.map_err(|_| DISK)
}
/// Takes away the copies of long ago, and the oldest when there are too many.
pub(crate) fn tidy() {
    if let Ok(own) = system::own() {
        let folder = own.join(FOLDER);
        sweep(&folder, SystemTime::now());
        shrink(&folder, ROOM)
    }
}
fn coming(name: &str) -> Toast {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let toast = Toast::working(format!("{} getiriliyor…", clean(name)));
    toast.action("Durdur", message(Ui::FetchStop))
}

impl App {
    /// Brings a file of the computer of the open chat and opens the copy.
    pub(crate) fn fetch(&mut self, asked: String, line: Option<u32>) -> Task<Msg> {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let far = self.current().ssh.as_ref();
        let far = far.map(|far| (far.space.clone(), far.key));
        let (Some((space, key)), Some(link)) = (far, self.ssh_link()) else {
            return Task::none();
        };
        if link.pipe.closed() {
            let words = "Bağlantı kesildi. Yeniden bağlanınca dosyayı açabilirsin.";
            return self.toast(Toast::error(words));
        }
        let (pipe, root) = (link.pipe.clone(), link.root.clone());
        let same = |f: &Fetching| f.asked == asked && f.line == line && f.space == space;
        if self.ssh.fetching.as_ref().is_some_and(same) {
            // Something else may have been told since.
            return self.toast(coming(&asked));
        }
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let way = Arc::new(Way::default());
        let shown = self.toast(coming(&asked));
        self.ssh.fetching = Some(Fetching {
            number,
            asked: asked.clone(),
            line,
            space,
            way: way.clone(),
        });
        let job = move || {
            let folder = system::own()?.join(FOLDER);
            bring(&pipe, (&root, key), &asked, &folder, &way)
        };
        let brought = blocking(job, move |done| message(Ui::Fetched(number, done)));
        Task::batch([shown, brought])
    }
    /// How much of it is here, once that is more than a moment's work.
    pub(crate) fn fetch_part(&self) -> Option<u64> {
        let way = &self.ssh.fetching.as_ref()?.way;
        let done = way.done.load(Ordering::Relaxed);
        (done * 100).checked_div(way.all.load(Ordering::Relaxed))
    }
    pub(super) fn fetch_stops(&mut self) -> Task<Msg> {
        if self.ssh.fetching.take().is_some() {
            self.toast = None
        }
        Task::none()
    }
    pub(super) fn fetched(&mut self, number: u64, done: Result<PathBuf, String>) -> Task<Msg> {
        let mine = |f: &mut Fetching| f.number == number;
        let Some(fetching) = self.ssh.fetching.take_if(mine) else {
            return Task::none();
        };
        match done {
            Ok(path) => self.update(Open::Copy(path, fetching.line).into()),
            Err(why) => {
                let copy = Msg::CopyLink(fetching.asked.clone());
                self.toast(Toast::error(why).action("Yolu kopyala", copy))
            }
        }
    }
}

#[cfg(test)]
mod tests;
