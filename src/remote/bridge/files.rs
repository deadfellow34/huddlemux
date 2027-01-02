//! Files that a client brings for a message. They lie in a folder of Ortak that only the
//! user of this computer can read, each one in a folder of its own with a random name. The
//! client gets an id and never says a path, and an id is only good in the connection that
//! brought it.
use super::{BAD, random_code};
use crate::{
    chat::Chat,
    engine::Engine,
    files::mention,
    json::{Value, quote},
    picture::{self, Picture},
    stream::Sink,
    system,
};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The word in the answer to hello.
pub const FEATURE: &str = "files";
/// The largest file, and the bytes of one piece. As text a piece stays below the limit
/// of a request.
pub const LARGEST: u64 = 32 * 1024 * 1024;
pub const PIECE: usize = 384 * 1024;
/// The most files of a message.
pub const MOST: usize = picture::MOST;
/// What one connection can bring, all of it together.
const TOGETHER: u64 = 512 * 1024 * 1024;
const COUNT: usize = 1000;
/// Letters of a message, with the names of its files.
const LETTERS: usize = 96 * 1024;
const FOLDER: &str = "ssh-files";
/// The assistant may come back to a file as long as somebody still thinks of the chat.
const AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
const GONE: &str = "Dosya uzak bilgisayarda bulunamadı. Mesajı yeniden gönder.";
const DISK: &str = "Dosya uzak bilgisayara yazılamadı. Orada yer kaldığından emin ol.";

struct Brought {
    path: PathBuf,
    size: u64,
    have: u64,
    /// Open until all of it is there.
    file: Option<File>,
    /// It went with a message.
    used: bool,
}
pub(super) struct Files {
    dir: PathBuf,
    all: HashMap<String, Brought>,
    bytes: u64,
}
impl Files {
    /// Also takes away what was brought long ago.
    pub fn new() -> Result<Self, String> {
        let files = Self::at(system::own()?.join(FOLDER));
        sweep(&files.dir, SystemTime::now());
        Ok(files)
    }
    pub(super) fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            all: HashMap::new(),
            bytes: 0,
        }
    }
    /// Without an id a new file begins. With one comes its next piece, or its end.
    pub fn request(&mut self, v: &Value<'_>) -> Result<String, String> {
        let id = v["file"].text();
        if id.is_empty() {
            let id = self.begin(v["name"].text(), v["size"].number().ok_or(BAD)?)?;
            return Ok(format!(r#"{{"file":{}}}"#, quote(&id)));
        }
        if v["drop"].yes() {
            self.forget(id);
            return Ok("{}".into());
        }
        let bytes = decode(v["data"].text()).ok_or(BAD)?;
        let have = self.add(id, v["at"].number().ok_or(BAD)?, &bytes)?;
        Ok(format!(r#"{{"have":{have}}}"#))
    }
    fn begin(&mut self, given: &str, size: u64) -> Result<String, String> {
        if size > LARGEST {
            let most = LARGEST / 1024 / 1024;
            return Err(format!("Bir dosya en çok {most} MB olabilir."));
        }
        if self.all.len() >= COUNT || self.bytes + size > TOGETHER {
            return Err("Bu bağlantıda çok fazla dosya gönderildi. Yeniden bağlan.".into());
        }
        let (id, path, file) = fresh(&self.dir, given)?.ok_or(DISK)?;
        let brought = Brought {
            path,
            size,
            have: 0,
            file: (size > 0).then_some(file),
            used: false,
        };
        self.bytes += size;
        self.all.insert(id.clone(), brought);
        Ok(id)
    }
    fn add(&mut self, id: &str, at: u64, bytes: &[u8]) -> Result<u64, String> {
        let brought = self.all.get_mut(id).ok_or(GONE)?;
        let have = brought.have + bytes.len() as u64;
        let file = brought.file.as_mut().ok_or(BAD)?;
        if at != brought.have || bytes.is_empty() || have > brought.size {
            return Err(BAD.into());
        }
        if file.write_all(bytes).is_err() {
            self.forget(id);
            return Err(DISK.into());
        }
        brought.have = have;
        if have == brought.size {
            brought.file = None
        }
        Ok(have)
    }
    fn forget(&mut self, id: &str) {
        if let Some(brought) = self.all.remove(id) {
            self.bytes -= brought.size;
            brought.remove()
        }
    }
    /// The files of a message that is about to go.
    pub fn take(&mut self, ids: &Value<'_>, text: &str) -> Result<Vec<PathBuf>, String> {
        let paths = self.resolve(ids, text, false)?;
        self.mark_used(ids);
        Ok(paths)
    }
    /// A valid upload may still be rejected by the turn or queue. Keep
    /// unused images eligible for cleanup when this connection closes.
    pub(super) fn steer(
        &mut self,
        slot: &mut super::Slot,
        root: &super::Root,
        v: &Value<'_>,
    ) -> Result<String, String> {
        let mut forwarded = false;
        let reply = slot.steer_request(root, v, &mut forwarded, |ids, text| {
            self.resolve(ids, text, true)
        });
        if reply.is_ok() || forwarded {
            self.mark_used(&v["files"]);
        }
        reply
    }
    fn resolve(
        &self,
        ids: &Value<'_>,
        text: &str,
        images_only: bool,
    ) -> Result<Vec<PathBuf>, String> {
        let ids = ids.items();
        if ids.len() > MOST {
            return Err(BAD.into());
        }
        let mut paths = Vec::new();
        for id in ids {
            let brought = self.all.get(id.text()).filter(|b| b.file.is_none());
            paths.push(brought.ok_or(GONE)?.path.clone())
        }
        // The client hears it now. Later only the turn would fail.
        let (pictures, others) = kinds(&paths, true);
        if images_only && !others.is_empty() {
            return Err(BAD.into());
        }
        picture::fit(&pictures)?;
        if words(text, &paths).len() > LETTERS {
            return Err("Mesaj ve dosya adları sınırı aştı. Mesajı kısalt.".into());
        }
        Ok(paths)
    }
    fn mark_used(&mut self, ids: &Value<'_>) {
        for id in ids.items() {
            if let Some(brought) = self.all.get_mut(id.text()) {
                brought.used = true
            }
        }
    }
}
impl Brought {
    fn remove(self) {
        // Windows removes no file that is open.
        drop(self.file);
        if let Some(own) = self.path.parent() {
            let _ = fs::remove_dir_all(own);
        }
    }
}
impl Drop for Files {
    /// What went with no message is of no use to anybody.
    fn drop(&mut self) {
        let unused = self.all.drain().filter(|(_, b)| !b.used);
        unused.for_each(|(_, b)| b.remove())
    }
}

/// Pictures by what is in them, and all others.
fn kinds(files: &[PathBuf], sees: bool) -> (Vec<Picture>, Vec<PathBuf>) {
    let (mut pictures, mut others) = (Vec::new(), Vec::new());
    for path in files {
        match Picture::open(path) {
            Ok(picture) if sees => pictures.push(picture),
            _ => others.push(path.clone()),
        }
    }
    (pictures, others)
}
/// The message as the assistant gets it: it finds the files by their path.
fn words(text: &str, files: &[PathBuf]) -> String {
    if files.is_empty() {
        return text.to_owned();
    }
    let names = files.iter().map(|path| mention(&path.to_string_lossy()));
    let names = names.collect::<Vec<_>>().join(" ");
    let head = if files.len() == 1 {
        "Ekteki dosya"
    } else {
        "Ekteki dosyalar"
    };
    format!("{text}\n\n{head}: {names}")
}
/// Sends a message with the files that came for it. An assistant that takes no pictures can
/// still read them.
pub(super) fn send(
    engine: &mut Engine,
    chat: &mut Chat,
    (text, files): (&str, &[PathBuf]),
    out: &mut dyn Sink,
) -> Result<(), String> {
    let mut sees = true;
    if !files.is_empty() && chat.connection.profile().is_some() {
        engine.open(chat, false, out)?;
        sees = engine.local.as_ref().is_some_and(|c| c.caps.pictures)
    }
    let (pictures, others) = kinds(files, sees);
    let text = words(text, &others);
    engine.send_with(chat, &system::own()?, &text, &pictures, out)
}

/// A new file in a folder of its own in `dir`, with a random name that is given back as well.
/// Only the user can read it. None if the disk does not take it.
pub fn fresh(dir: &Path, given: &str) -> Result<Option<(String, PathBuf, File)>, String> {
    let id = random_code()?;
    let own = dir.join(&id);
    if dir.is_symlink() || system::private(&own).is_err() {
        return Ok(None);
    }
    let path = own.join(name(given));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).ok();
    Ok(file.map(|file| (id, path, file)))
}
/// The name as a file of this computer can have it, whatever the client says. In a message
/// it stands behind an "@", so there is nothing in it that could begin another one.
pub fn name(given: &str) -> String {
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    let keeps = |c: char| {
        // A Mac writes the dots of a letter as a sign of their own.
        c.is_alphanumeric() || " ._-()".contains(c) || ('\u{300}'..='\u{36f}').contains(&c)
    };
    let plain: String = last
        .chars()
        .map(|c| if keeps(c) { c } else { '_' })
        .collect();
    let plain = plain.trim_matches([' ', '.']);
    let (stem, kind) = match plain.rsplit_once('.') {
        Some((stem, kind)) if kind.len() <= 16 => (stem, format!(".{kind}")),
        _ => (plain, String::new()),
    };
    let mut end = stem.len().min(100);
    while !stem.is_char_boundary(end) {
        end -= 1
    }
    let stem = stem[..end].trim_end_matches([' ', '.']);
    match stem {
        "" => format!("dosya{kind}"),
        _ if device(stem) => format!("_{stem}{kind}"),
        _ => format!("{stem}{kind}"),
    }
}
/// Windows opens no file but a device by these names, also with an ending.
fn device(stem: &str) -> bool {
    let word = stem.split('.').next().unwrap_or_default().trim_end();
    let word = word.to_uppercase();
    let numbered = |rest: &str| {
        let mut rest = rest.chars();
        rest.next().is_some_and(char::is_numeric) && rest.next().is_none()
    };
    matches!(&*word, "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"]
            .iter()
            .any(|port| word.strip_prefix(port).is_some_and(numbered))
}
/// Takes away the folders of files that were brought long ago, and nothing else.
pub fn sweep(dir: &Path, now: SystemTime) {
    let old = |at| now.duration_since(at).is_ok_and(|age| age > AGE);
    for (at, folder) in folders(dir) {
        if old(at) {
            let _ = fs::remove_dir_all(folder);
        }
    }
}
/// Removes the files of the longest ago until the others take no more than this.
pub fn shrink(dir: &Path, most: u64) {
    let mut all = folders(dir);
    all.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut taken = 0;
    for (_, folder) in all {
        let files = fs::read_dir(&folder).into_iter().flatten().flatten();
        let sizes = files.filter_map(|file| Some(file.metadata().ok()?.len()));
        taken += sizes.sum::<u64>();
        if taken > most {
            let _ = fs::remove_dir_all(folder);
        }
    }
}
/// The folders that `fresh` made, with their times.
fn folders(dir: &Path) -> Vec<(SystemTime, PathBuf)> {
    let code = |n: &str| n.len() == 24 && n.bytes().all(|b| b.is_ascii_hexdigit());
    let all = (!dir.is_symlink())
        .then(|| fs::read_dir(dir).ok())
        .flatten();
    let all = all.into_iter().flatten().flatten();
    let ours = all.filter(|entry| entry.file_name().to_str().is_some_and(code));
    ours.filter_map(|entry| {
        let about = entry.metadata().ok().filter(|about| about.is_dir())?;
        Some((about.modified().ok()?, entry.path()))
    })
    .collect()
}

/// Bytes as the text of a piece.
pub fn encode(bytes: &[u8]) -> String {
    let mut text = String::new();
    picture::encode(bytes, &mut text);
    text
}
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let sign = |b: u8| {
        Some(match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let body = text.strip_suffix('=').unwrap_or(text);
    let body = body.strip_suffix('=').unwrap_or(body).as_bytes();
    let mut bytes = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for part in body.chunks(4) {
        let mut bits = 0u32;
        for (i, b) in part.iter().enumerate() {
            bits |= u32::from(sign(*b)?) << (18 - 6 * i)
        }
        bytes.extend(&bits.to_be_bytes()[1..part.len()])
    }
    Some(bytes)
}

#[cfg(test)]
mod tests;
