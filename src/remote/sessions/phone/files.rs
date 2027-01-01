//! What went with a message of the user, for the page of the share: pictures by their place in
//! the chat, and other files by their names. The bytes of a picture come only for a question
//! of their own, which names the chat, the message and a number. A path never comes from the
//! page and never goes to it.
use super::*;
use crate::{
    picture::{self, Sent},
    time,
};
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::Component;

/// The most of a picture that goes to a page.
const LARGEST: u64 = 8 * 1024 * 1024;
/// The most dots of one. A phone keeps four bytes for each of them while it is drawn.
const DOTS: u64 = 40_000_000;
/// So many files of a message are named.
const MOST: usize = 32;
/// Where the files lie that another computer brought over SSH (remote::bridge::files).
const BROUGHT: &str = "ssh-files";
/// The clocks of a log and of a disk may differ by so many seconds.
const CLOCKS: i64 = 10;
const LOST: &str = "Görsel artık bilgisayarında bulunamadı.";
const CHANGED: &str = "Dosya mesajdan sonra değişmiş olabilir, bu yüzden görsel açılmıyor.";
const BIG: &str = "Görsel çok büyük. Burada en çok 8 MB olan görseller açılır.";
const WIDE: &str =
    "Görselin çözünürlüğü çok yüksek. Burada en çok 40 megapiksel olan görseller açılır.";
const OTHER: &str = "Bu dosya görsel olarak açılamıyor. PNG, JPEG, GIF ve WebP açılır.";

/// The absolute path that a text names here, and what is behind it. `at` stands before it.
fn named(at: &str) -> Option<(String, &str)> {
    let rest = at.strip_prefix('@')?;
    let (path, rest) = match rest.strip_prefix('"') {
        Some(rest) => {
            let ends = |(i, _): &(usize, &str)| !rest[..*i].ends_with('\\');
            let (end, _) = rest.match_indices('"').find(ends)?;
            (rest[..end].replace("\\\"", "\""), &rest[end + 1..])
        }
        None => {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let path = rest[..end].trim_end_matches([',', ';', ':', '.', '!', '?', ')']);
            (path.to_owned(), &rest[path.len()..])
        }
    };
    // An address of another computer would be looked for in the network.
    picture::local_path(Path::new(&path)).then_some((path, rest))
}
/// The files that a message names with their whole path, as the app writes it for one that
/// lies outside of the project.
fn mentions(text: &str) -> Vec<String> {
    let begins = |i: usize| {
        text[..i]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
    };
    let spots = text.match_indices('@').filter(|(i, _)| begins(*i));
    let paths = spots.filter_map(|(i, _)| Some(named(&text[i..])?.0));
    paths.take(MOST).collect()
}
/// A log and the local settings may spell the same drive as C: or \\?\C:.
/// Compare only the drive letters that way. Keep the original path for disk access.
fn below(path: &Path, folder: &Path) -> bool {
    if path.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix::{Disk, VerbatimDisk};
        let mut parts = path.components();
        folder.components().all(|part| match (parts.next(), part) {
            (Some(Component::Prefix(a)), Component::Prefix(b)) => matches!(
                (a.kind(), b.kind()),
                (Disk(a) | VerbatimDisk(a), Disk(b) | VerbatimDisk(b)) if a == b
            ),
            (got, want) => got == Some(want),
        })
    }
    #[cfg(not(windows))]
    path.starts_with(folder)
}
/// The message without the line that names what came over SSH. The program wrote that line.
fn written<'t>(text: &'t str, own: Option<&Path>) -> &'t str {
    let Some(at) = text.rfind("Ekteki dosya") else {
        return text;
    };
    let line = &text[at..];
    let names = ["Ekteki dosya: ", "Ekteki dosyalar: "];
    let names = names.iter().find_map(|head| line.strip_prefix(head));
    let alone = at == 0 || text[..at].ends_with("\n\n");
    let (Some(mut rest), Some(own), true) = (names, own, alone) else {
        return text;
    };
    while !rest.is_empty() {
        match named(rest).filter(|(path, _)| below(Path::new(path), own)) {
            Some((_, behind)) => rest = behind.trim_start(),
            None => return text,
        }
    }
    text[..at].trim_end()
}
/// How large a file is that a message names. Only what lies in the folder of the user is looked
/// at: a drive in the network that no longer answers would hold up the share.
fn size(path: &Path, home: Option<&Path>) -> Option<u64> {
    if !below(path, home?) {
        return None;
    }
    let about = fs::metadata(path).ok()?;
    about.is_file().then_some(about.len())
}
/// The name of a file and its size, as far as they are known.
fn file(picture: bool, path: Option<&Path>, size: Option<u64>) -> String {
    let name = path.and_then(Path::file_name).unwrap_or_default();
    let picture = if picture { r#""picture":true,"# } else { "" };
    let size = size.map_or(String::new(), |n| format!(r#","size":{n}"#));
    format!(
        r#"{{{picture}"name":{}{size}}}"#,
        quote(&clean(&name.to_string_lossy()))
    )
}
/// The row of a message with what went along. `place` names the message for `picture`.
pub(super) fn along(entry: &Entry, text: &str, place: &str) -> String {
    let own = system::own().ok().map(|dir| dir.join(BROUGHT));
    let pictures = entry.sent.iter().map(|sent| match sent {
        Sent::File(path) => {
            let size = here(path).map(|about| about.len());
            file(true, Some(path), size)
        }
        Sent::Data(bytes) => file(true, None, Some(bytes.len() as u64)),
    });
    let others = mentions(text);
    let home = crate::model::home().map(PathBuf::from);
    let others = others.iter().map(|path| {
        let path = Path::new(path);
        file(false, Some(path), size(path, home.as_deref()))
    });
    let files: Vec<_> = pictures.chain(others).collect();
    let lost = entry.pictures.saturating_sub(entry.sent.len());
    // These words stand for pictures that came without any.
    let count = format!("[{} görsel]", entry.pictures);
    let silent = entry.pictures > 0 && (text == "[Görsel]" || text == count);
    let text = match silent {
        true => "",
        false => written(text, own.as_deref()),
    };
    let entry = Entry {
        part: Part::Text(text.to_owned()),
        ..entry.clone()
    };
    let mut row = encode(&entry, Some(Steps::Short));
    row.pop();
    if !entry.sent.is_empty() {
        row.push_str(&format!(r#","place":{}"#, quote(place)))
    }
    if !files.is_empty() {
        row.push_str(&format!(r#","files":[{}]"#, files.join(",")))
    }
    if lost > 0 {
        row.push_str(&format!(r#","lost":{lost}"#))
    }
    row + "}"
}
/// What lies in this place itself, if it is a file. A link could lead to any other one.
fn here(path: &Path) -> Option<Metadata> {
    fs::symlink_metadata(path).ok().filter(Metadata::is_file)
}
/// Whether both are the same file, and not another one that came into its place.
fn same(one: &Metadata, two: &Metadata) -> bool {
    #[cfg(unix)]
    let place = |about: &Metadata| {
        use std::os::unix::fs::MetadataExt;
        (about.dev(), about.ino())
    };
    #[cfg(not(unix))]
    let place = |about: &Metadata| (about.len(), about.modified().ok());
    place(one) == place(two)
}
/// The bytes of a file that went with a message at this time. Nobody knows what was sent once
/// the file has changed: it may be anything by now. A pipe could wait for ever.
fn read(path: &Path, at: Option<i64>) -> Result<Vec<u8>, &'static str> {
    let there = here(path).ok_or(LOST)?;
    let file = File::open(path).map_err(|_| LOST)?;
    let about = file.metadata().map_err(|_| LOST)?;
    if !same(&there, &about) {
        return Err(CHANGED);
    }
    let changed = about.modified().map(time::seconds).map_err(|_| CHANGED)?;
    if at.is_none_or(|at| changed > at.saturating_add(CLOCKS)) {
        return Err(CHANGED);
    }
    // One more than is allowed tells that there is more.
    let mut bytes = Vec::new();
    let read = file.take(LARGEST + 1).read_to_end(&mut bytes);
    read.map(|_| bytes).map_err(|_| LOST)
}
/// What a picture is by its first bytes, and all of it. `at` is the time of its message.
fn load(sent: &Sent, at: Option<i64>) -> Result<Shot, String> {
    let bytes = match sent {
        Sent::Data(bytes) => bytes.clone(),
        Sent::File(path) => read(path, at)?.into(),
    };
    if bytes.len() as u64 > LARGEST {
        return Err(BIG.into());
    }
    let kind = picture::mime(&bytes).ok_or(OTHER)?;
    // One that does not say how large it is cannot be drawn either.
    let (wide, high) = picture::extent(&bytes).ok_or(OTHER)?;
    if u64::from(wide) * u64::from(high) > DOTS {
        return Err(WIDE.into());
    }
    Ok((kind, bytes))
}
/// Its kind and its bytes.
pub(in crate::remote) type Shot = (&'static str, Arc<[u8]>);
impl Board {
    /// One picture of a message, by the chat, the place of the message and its number there.
    pub fn picture(&self, data: &[u8]) -> Result<Shot, String> {
        let v = json::parse(data).ok_or(BAD)?;
        if self.stop.load(Ordering::Acquire) {
            return Err(EXPIRED.into());
        }
        let key = v["key"].number::<u64>().ok_or(BAD)?;
        let index = v["index"].number::<usize>().ok_or(BAD)?;
        let place = v["place"].text();
        if place.is_empty() {
            return Err(BAD.into());
        }
        let mut found = None;
        self.story(key, place, &mut |entry| {
            let sent = entry.sent.get(index).filter(|_| entry.user);
            found = sent.map(|sent| (sent.clone(), entry.at));
            false
        })?;
        let (sent, at) = found.ok_or(LOST)?;
        load(&sent, at)
    }
}
#[cfg(test)]
mod tests;
