//! A file of the computer that a chat runs on, after a click on its name. It comes over the
//! connection of the chat into a folder of its own. Only a complete, current
//! transfer may be exported to Downloads. Cache cleanup never sees that folder.
use super::{
    files::{FIRST, Way, next},
    *,
};
use crate::{
    open::{Many, Open},
    platform,
    toast::Toast,
};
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
    tab: u64,
    /// As the answer names it.
    asked: String,
    target: Target,
    space: String,
    key: u64,
    way: Arc<Way>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Open(Option<u32>),
    Download,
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
        .and_then(|(_, path, file)| {
            let half = Half(Some(path));
            // Locals drop in reverse order. Windows needs the handle closed
            // before Half can remove both the partial file and its directory.
            let mut file = file;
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
#[cfg(windows)]
fn mark_remote(path: &Path) -> std::io::Result<()> {
    let mut zone = path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n")
}
/// It is a copy from another computer, and says so to the programs that open it.
fn finish(path: &Path, file: File) -> Result<(), &'static str> {
    file.sync_all().map_err(|_| DISK)?;
    #[cfg(windows)]
    {
        // Office opens such a file in its protected view. Not every disk can keep it.
        const BARE: &str = "Bu diskte dosyanın başka bilgisayardan geldiği işaretlenemiyor. Güvenlik için açılmadı.";
        let marked = mark_remote(path).is_ok();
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
/// Stage in the destination directory so publishing never replaces an existing
/// report, even if another download picked the same name in the meantime.
fn save_report(source: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    use std::io::{self, ErrorKind};
    let name = source
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(ErrorKind::InvalidInput)?;
    let (stem, ext) = name.rsplit_once('.').ok_or(ErrorKind::InvalidInput)?;
    if kept(name) != name || !matches!(ending(name).as_str(), "html" | "htm") {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut input = File::open(source)?;
    let size = input.metadata()?.len();
    fs::create_dir_all(folder)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".huddlemux-")
        .suffix(".part")
        .tempfile_in(folder)?;
    if io::copy(&mut input, &mut staged)? != size {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    staged.as_file().sync_all()?;
    // Copying the bytes does not copy the Windows origin marker.
    #[cfg(windows)]
    mark_remote(staged.path())?;
    for i in 0..1000 {
        let path = if i == 0 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({i}).{ext}"))
        };
        match staged.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => staged = e.file,
            Err(e) => return Err(e.error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn download(source: PathBuf) -> Task<Msg> {
    let fallback = source.clone();
    blocking(
        move || {
            let folder = platform::downloads().ok_or("İndirilenler klasörü bulunamadı.")?;
            let path = save_report(&source, &folder)
                .map_err(|e| format!("İndirilenler klasörüne kaydedilemedi: {e}"))?;
            let shown = platform::point_at(&path);
            Ok((path, shown))
        },
        move |result: Result<_, String>| {
            let toast = match result {
                Ok((saved, Ok(()))) => {
                    let name = saved.file_name().unwrap_or_default().to_string_lossy();
                    Toast::new(format!("{name} İndirilenler klasörüne kaydedildi."))
                        .action("Klasörde göster", Open::Reveal(saved).into())
                }
                Ok((saved, Err(_))) => {
                    Toast::error("Dosya İndirilenler klasörüne kaydedildi ancak klasör açılamadı.")
                        .action("Yolu kopyala", Msg::CopyLink(saved.display().to_string()))
                }
                Err(why) => Toast::error(why).action(
                    "Geçici kopyayı göster",
                    Open::Reveal(fallback.clone()).into(),
                ),
            };
            Msg::Say(toast)
        },
    )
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
    pub(crate) fn fetch(&mut self, asked: String, target: Target) -> Task<Msg> {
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
        // The server also looks up short names in this chat's log.
        let same = |f: &Fetching| {
            f.asked == asked && f.target == target && f.space == space && f.key == key
        };
        if self.ssh.fetching.as_ref().is_some_and(same) {
            // Something else may have been told since.
            return self.toast(coming(&asked));
        }
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let way = Arc::new(Way::default());
        let shown = self.toast(coming(&asked));
        self.ssh.fetching = Some(Fetching {
            number,
            tab: self.current().id,
            asked: asked.clone(),
            target,
            space,
            key,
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
            Ok(path) => match fetching.target {
                Target::Download => {
                    let saving = self.toast(Toast::working("İndirilenler klasörüne kaydediliyor…"));
                    Task::batch([saving, download(path)])
                }
                Target::Open(line) => self.update(Open::Copy(path, line).into()),
            },
            Err(why) if huddlemux_core::archive::named::many(&why) => {
                let line = match fetching.target {
                    Target::Open(line) => line,
                    Target::Download => None,
                };
                let (tab, name) = (fetching.tab, fetching.asked.clone());
                self.update(
                    Open::Many(Many {
                        tab,
                        name,
                        line,
                        why,
                    })
                    .into(),
                )
            }
            Err(why) => {
                let copy = Msg::CopyLink(fetching.asked.clone());
                self.toast(Toast::error(why).action("Yolu kopyala", copy))
            }
        }
    }
}

#[cfg(test)]
mod tests;
