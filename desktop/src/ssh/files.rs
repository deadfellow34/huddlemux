//! Files of this computer for a chat on another one. They stand in the message box as
//! pictures do. Sending brings them over first, and the message follows when all of them
//! are there. Until then the words and the files stay in the box.
use super::*;
use crate::worker::Message;
use huddlemux_core::{
    picture::Picture,
    remote::bridge::files::{FEATURE, LARGEST, PIECE, encode},
};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64},
    time::Duration,
};

/// The first piece. The others follow the speed of the line.
pub(crate) const FIRST: usize = 64 * 1024;

/// Why the other computer takes no files.
pub(super) fn lacks(hello: &Value) -> Option<String> {
    let takes = items(&hello["features"]).iter().any(|f| f == FEATURE);
    let version: String = get(hello, "version").chars().take(20).collect();
    let help = super::install::hint();
    let why = || format!("Uzak bilgisayardaki Huddlemux ({version}) dosya alamıyor. {help}");
    (!takes).then(why)
}
fn name(path: &Path) -> String {
    clean(
        &path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy(),
    )
}
fn lost(path: &Path) -> String {
    let name = name(path);
    format!("{name} okunamadı. Taşınmış ya da silinmiş olabilir.")
}
/// Looks at a file that is to go with a message, of whatever kind it is.
pub(crate) fn open(path: &Path) -> Result<Picture, String> {
    let why = match Picture::open(path) {
        Ok(picture) => return Ok(picture),
        Err(why) => why,
    };
    let size = size(path)?;
    // It says of itself that it is a picture, and it is broken or too large.
    if crate::pictures::named(path) {
        return Err(why);
    }
    if size > LARGEST {
        let (name, most) = (name(path), LARGEST / 1024 / 1024);
        return Err(format!(
            "{name} çok büyük. Uzak bilgisayara en çok {most} MB’lık dosya gönderilir."
        ));
    }
    let path = std::path::absolute(path).map_err(|_| lost(path))?;
    let meta = fs::metadata(&path).map_err(|_| lost(&path))?;
    Ok(Picture::document(path, &meta))
}
fn size(path: &Path) -> Result<u64, String> {
    let about = fs::metadata(path).map_err(|_| lost(path))?;
    if about.is_file() {
        return Ok(about.len());
    }
    let name = name(path);
    Err(format!(
        "{name} bir klasör. Uzak bilgisayara yalnızca dosya gönderilir."
    ))
}

/// How far the files are. Whoever waits for them can stop them here.
#[derive(Default)]
pub(super) struct Way {
    pub stop: AtomicBool,
    pub done: AtomicU64,
    pub all: AtomicU64,
}
/// Dropping the active turn or losing the connection also stops its upload.
#[derive(Default)]
pub(crate) struct LiveUpload(Arc<Way>);
impl LiveUpload {
    pub(super) fn way(&self) -> Arc<Way> {
        self.0.clone()
    }
    pub(crate) fn uploading(&self) -> bool {
        let all = self.0.all.load(Ordering::Relaxed);
        all == 0 || self.0.done.load(Ordering::Relaxed) < all
    }
}
impl Drop for LiveUpload {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Release);
    }
}
/// A message whose files are on their way.
pub struct Bringing {
    number: u64,
    message: Message,
    retry: Option<u64>,
    queued: Option<huddlemux_core::queue::Entry>,
    way: Arc<Way>,
    /// What came of it, until the message can go.
    done: Option<Result<Vec<String>, String>>,
}
impl Drop for Bringing {
    fn drop(&mut self) {
        self.way.stop.store(true, Ordering::Release)
    }
}
/// Other chats use the same connection, so a piece should take about a second.
pub(crate) fn next(piece: usize, took: Duration) -> usize {
    let next = match took.as_millis() {
        0..=500 => piece * 2,
        501..=1500 => piece,
        _ => piece / 2,
    };
    next.clamp(FIRST / 4, PIECE)
}
/// Brings the files over and returns what the other computer calls them.
pub(super) fn carry(
    pipe: &Pipe,
    root: &str,
    shots: &[crate::pictures::Shot],
    way: &Way,
    images_only: bool,
) -> Result<Vec<String>, String> {
    let ask = |mut request: Value| {
        request["op"] = json!("file");
        request["project"] = json!(root);
        pipe.exchange(request).map(|(_, reply)| reply)
    };
    // One that is gone is told before the first one goes.
    let mut images = Vec::new();
    let files = shots.iter().map(|shot| {
        let path = &shot.file.path;
        let size = size(path)?;
        let mut file = File::open(path).map_err(|_| lost(path))?;
        shot.file
            .verify_selection(&file.metadata().map_err(|_| lost(path))?)?;
        if images_only {
            images.push(Picture::inspect(path, &mut file)?);
            file.rewind().map_err(|_| lost(path))?;
            if file.metadata().map_err(|_| lost(path))?.len() != size {
                return Err(lost(path));
            }
        }
        Ok((file, name(path), size, &shot.file))
    });
    let files = files.collect::<Result<Vec<_>, String>>()?;
    huddlemux_core::picture::fit(&images)?;
    way.all
        .store(files.iter().map(|f| f.2).sum(), Ordering::Relaxed);
    let mut ids = Vec::new();
    let mut bring = |(mut file, name, size, picture): (File, String, u64, &Picture)| {
        let check = |file: &File| {
            let metadata = file.metadata().map_err(|_| lost(&picture.path))?;
            if metadata.len() != size {
                return Err(format!("{name} okunurken değişti."));
            }
            picture.verify_selection(&metadata)
        };
        check(&file)?;
        if way.stop.load(Ordering::Acquire) {
            return Err(String::new());
        }
        let id = get(&ask(json!({"name":name,"size":size}))?, "file");
        if !safe_id(&id) {
            return Err("Uzak bilgisayar dosyayı almadı.".to_owned());
        }
        ids.push(id.clone());
        let (mut at, mut piece) = (0, FIRST);
        while at < size {
            if way.stop.load(Ordering::Acquire) {
                return Err(String::new());
            }
            let mut bytes = vec![0; piece.min((size - at) as usize)];
            let read = file.read_exact(&mut bytes);
            read.map_err(|_| format!("{name} okunurken değişti."))?;
            check(&file)?;
            let since = Instant::now();
            ask(json!({"file":id,"at":at,"data":encode(&bytes)}))?;
            at += bytes.len() as u64;
            way.done.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            piece = next(piece, since.elapsed())
        }
        check(&file)
    };
    let brought = files.into_iter().try_for_each(&mut bring);
    match brought {
        Ok(()) => Ok(ids),
        Err(_) if pipe.closed() => Err("Bağlantı kesildi.".into()),
        Err(why) => {
            // Without the rest nobody needs them there.
            for id in ids {
                let _ = ask(json!({"file":id,"drop":true}));
            }
            Err(why)
        }
    }
}

impl Target {
    /// While local files are in flight the host still owns this queue row.
    pub(crate) fn uploading_row(
        &self,
    ) -> Option<(&huddlemux_core::queue::Entry, &[crate::pictures::Shot])> {
        let b = self.bringing.as_ref()?;
        Some((b.queued.as_ref()?, &b.message.pictures))
    }
    /// Marks the upload in flight as belonging to a dequeued message.
    pub(crate) fn bring_entry(&mut self, entry: huddlemux_core::queue::Entry) {
        if let Some(b) = &mut self.bringing {
            b.queued = Some(entry);
        }
    }
    /// Cancels an upload in flight, returning its queued entry and files if it came from the queue.
    pub(crate) fn cancel_bringing(
        &mut self,
    ) -> Option<(huddlemux_core::queue::Entry, Vec<crate::pictures::Shot>)> {
        let mut bringing = self.bringing.take()?;
        let entry = bringing.queued.take()?;
        Some((entry, std::mem::take(&mut bringing.message.pictures)))
    }
}
impl Tab {
    pub(crate) fn uploading_head(&self) -> bool {
        self.ssh.as_ref().and_then(Target::uploading_row).is_some()
    }
    fn bringing(&self) -> Option<&Bringing> {
        self.ssh.as_ref()?.bringing.as_ref()
    }
    /// Its message waits for its files.
    pub(crate) fn brings(&self) -> bool {
        self.bringing().is_some()
    }
    /// The other computer is asked something else, or has a question here. It takes no
    /// message before that is over.
    fn engaged(&self) -> bool {
        self.occupied() || self.ssh.as_ref().is_some_and(Target::asks)
    }
    /// The chat itself takes no message now.
    pub(crate) fn occupied(&self) -> bool {
        let asked = self.loading || self.followups.pending.is_some();
        asked || self.busy || self.waiting() || self.transfer.is_some()
    }
    /// The message whose files are done, as soon as it can go.
    fn brought(&mut self) -> Option<(Bringing, Result<Vec<String>, String>)> {
        let engaged = self.engaged();
        let far = self.ssh.as_mut()?;
        let lost = far.lost;
        let ready = |b: &mut Bringing| match &b.done {
            Some(Ok(_)) => lost || !engaged,
            done => done.is_some(),
        };
        let mut bringing = far.bringing.take_if(ready)?;
        let mut done = bringing.done.take()?;
        if lost {
            done = Err("Bağlantı kesildi.".into())
        }
        Some((bringing, done))
    }
    /// How far they are.
    pub(crate) fn brings_words(&self) -> Option<String> {
        let bringing = self.bringing()?;
        let way = &bringing.way;
        if bringing.done.is_some() {
            let first = match self.waiting() {
                true => "Bekleyen isteği yanıtlayınca",
                false => "Süren istek bitince",
            };
            return Some(format!("Dosyalar hazır. {first} mesajın gider."));
        }
        let done = way.done.load(Ordering::Relaxed);
        let part = (done * 100).checked_div(way.all.load(Ordering::Relaxed));
        let part = part.map(|part| format!(" %{part}")).unwrap_or_default();
        let later = match self.picks.is_empty() {
            true => "",
            false => " · Seçimin sonraki mesajda geçerli olur",
        };
        Some(format!(
            "Dosyalar uzak bilgisayara gönderiliyor…{part}{later}"
        ))
    }
}
impl App {
    /// The files of this message have to go first.
    pub(super) fn files_first(&self, cmd: &Command) -> bool {
        let there = |s: &Target| !s.files.is_empty();
        let far = self.current().ssh.as_ref();
        matches!(cmd, Command::Send(m) if !m.pictures.is_empty()) && !far.is_some_and(there)
    }
    pub(super) fn bring_files(&mut self, cmd: Command, retry: Option<u64>) -> Task<Msg> {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let (Command::Send(words), Some(link)) = (cmd, self.ssh_link()) else {
            return Task::none();
        };
        if let Some(why) = link.lacks.clone() {
            self.tab().error = why;
            return Task::none();
        }
        let (pipe, root) = (link.pipe.clone(), link.root.clone());
        let shots = words.pictures.clone();
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let way = Arc::new(Way::default());
        let bringing = Bringing {
            number,
            message: words,
            retry,
            queued: None,
            way: way.clone(),
            done: None,
        };
        self.menu = None;
        let t = self.tab();
        let id = t.id;
        t.error.clear();
        t.notice.clear();
        t.ssh.as_mut().unwrap().bringing = Some(bringing);
        blocking(
            move || carry(&pipe, &root, &shots, &way, false),
            move |done| message(Ui::Brought(id, number, done)),
        )
    }
    /// The files are over there, or not. `send_brought` goes on with it.
    pub(super) fn files_brought(
        &mut self,
        id: u64,
        number: u64,
        done: Result<Vec<String>, String>,
    ) {
        let mut tabs = self.tabs.iter_mut().filter(|t| t.id == id);
        let far = tabs.find_map(|t| t.ssh.as_mut()?.bringing.as_mut());
        // Nobody waits any more after Stop, or when the chat was closed.
        if let Some(bringing) = far.filter(|b| b.number == number) {
            bringing.done = Some(done)
        }
    }
    /// The messages whose files are there go out, also behind another chat, or the box
    /// says why not.
    pub(crate) fn send_brought(&mut self) -> Task<Msg> {
        let open = self.active;
        let mut tasks = Vec::new();
        for i in 0..self.tabs.len() {
            if let Some((bringing, done)) = self.tabs[i].brought() {
                self.active = i;
                self.behind = i != open;
                let held = self.current().held_goes();
                tasks.push(match held {
                    true => self.keeping_box(|app| app.send_with(&bringing, done)),
                    false => self.send_with(&bringing, done),
                })
            }
        }
        self.active = open;
        self.behind = false;
        if !tasks.is_empty() {
            self.arrange()
        }
        Task::batch(tasks)
    }
    fn send_with(&mut self, b: &Bringing, done: Result<Vec<String>, String>) -> Task<Msg> {
        let turn = self.current().turn;
        let sent = match done {
            Ok(ids) => {
                if let Some(far) = &mut self.tab().ssh {
                    far.files = ids;
                    far.claim.clone_from(&b.queued);
                }
                // A queue upload dispatches twice. The editor can already
                // hold an unrelated draft by the time the files arrive.
                let draft = b
                    .queued
                    .as_ref()
                    .map(|_| std::mem::take(&mut self.tab().draft));
                let task = self.dispatch(Command::Send(b.message.clone()), b.retry);
                if let Some(draft) = draft {
                    self.tab().draft = draft;
                }
                task
            }
            Err(why) => {
                let stays = if b.queued.is_some() {
                    "Mesajın sırada bekliyor, dosyaları korundu."
                } else {
                    "Mesajın gönderilmedi, dosyalarıyla burada duruyor."
                };
                self.tab().error = format!("{why} {stays}");
                Task::none()
            }
        };
        let behind = self.behind;
        let t = self.tab();
        if let Some(far) = &mut t.ssh {
            far.files.clear();
            far.claim = None;
        }
        if t.turn == turn {
            t.unread = behind;
            if let Some(entry) = b.queued.clone() {
                t.followups.put_back(entry, b.message.pictures.clone());
            }
        } else if b.retry.is_none() && b.queued.is_none() {
            // An older message that is sent again never stood in the box. What came into
            // the box meanwhile is for the next one.
            t.pictures.retain(|shot| !b.message.pictures.contains(shot));
            t.went(&b.message.text)
        }
        sent
    }
}

#[cfg(feature = "visual-test")]
impl App {
    /// The files of the open box are on their way and stay there.
    pub(crate) fn far_brings(&mut self, part: u64) {
        let way = Arc::new(Way::default());
        way.done.store(part, Ordering::Relaxed);
        way.all.store(100, Ordering::Relaxed);
        self.tab().ssh.as_mut().unwrap().bringing = Some(Bringing {
            number: 0,
            message: "".into(),
            retry: None,
            queued: None,
            way,
            done: None,
        })
    }
}
#[cfg(test)]
mod tests;
