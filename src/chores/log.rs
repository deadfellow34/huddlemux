//! What a command in the background prints. Claude Code and Antigravity write that into a
//! file, and Codex tells it. It is read only when somebody wants to see it.
use crate::model::safe;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The last part of a long output. Nobody reads more of it in a window.
pub const END: usize = 64 * 1024;

/// Where it is found.
#[derive(Clone, Debug, Default)]
pub enum Log {
    #[default]
    None,
    File(PathBuf),
    /// The assistant tells it, and nobody else keeps it.
    Told(Arc<Mutex<Told>>),
}
impl PartialEq for Log {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::File(a), Self::File(b)) => a == b,
            (Self::Told(a), Self::Told(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for Log {}
#[derive(Debug, Default)]
pub struct Told {
    text: String,
    cut: bool,
}
/// The end of an output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    pub text: String,
    /// More stood before it.
    pub cut: bool,
}

impl Log {
    /// None when there is no output to be found.
    pub fn read(&self) -> Option<Printed> {
        match self {
            Self::None => None,
            Self::File(path) => end_of(path),
            Self::Told(told) => {
                let told = told.lock().ok()?;
                Some(Printed::of(&told.text, told.cut))
            }
        }
    }
    pub(super) fn tell(&self, more: &str) {
        let Self::Told(told) = self else { return };
        let Ok(mut told) = told.lock() else { return };
        told.text.push_str(more);
        if told.text.len() > 2 * END {
            let from = told.text.len() - end(&told.text, END).len();
            told.text.drain(..from);
            told.cut = true
        }
    }
}
impl Printed {
    fn of(text: &str, cut: bool) -> Self {
        let all = text.len();
        let mut text = end(text, END);
        let cut = cut || text.len() < all;
        // It begins with a whole line.
        if cut
            && let Some((_, rest)) = text.split_once('\n')
            && !rest.trim().is_empty()
        {
            text = rest
        }
        let lines = text.trim_end().split('\n').map(line);
        Self {
            text: lines.collect::<Vec<_>>().join("\n"),
            cut,
        }
    }
    /// The last lines, for a small place.
    pub fn last(&self, lines: usize) -> impl Iterator<Item = &str> {
        let all = self.text.lines().count();
        self.text.lines().skip(all.saturating_sub(lines))
    }
}
/// The last part of a text, at most so many bytes of it.
pub(crate) fn end(text: &str, most: usize) -> &str {
    let mut from = text.len().saturating_sub(most);
    while !text.is_char_boundary(from) {
        from += 1
    }
    &text[from..]
}
/// A line as a terminal shows it in the end: without colours, and only what was written last
/// over the same place, as by a progress bar.
fn line(text: &str) -> String {
    let text = text.trim_end_matches('\r');
    let last = text.rsplit('\r').find(|part| !part.trim().is_empty());
    safe(&colourless(last.unwrap_or_default()))
}
fn colourless(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        if sign != '\u{1b}' {
            out.push(sign);
            continue;
        }
        match signs.next() {
            Some('[') => while signs.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
            // A title or a link goes on to a bell, or to an escape and a stroke.
            Some(']') => {
                while let Some(c) = signs.next() {
                    if c == '\u{7}' || c == '\u{1b}' && signs.next_if_eq(&'\\').is_some() {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}
fn end_of(path: &Path) -> Option<Printed> {
    // Opening a pipe would wait for its writer.
    std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let mut file = File::open(path).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(END as u64);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(END as u64).read_to_end(&mut bytes).ok()?;
    Some(Printed::of(&String::from_utf8_lossy(&bytes), from > 0))
}
/// The path in a `file://` address.
pub(super) fn path(address: &str) -> Option<PathBuf> {
    let path = address.trim().strip_prefix("file://")?;
    // `file:///C:/a` on Windows.
    let drive = path.strip_prefix('/').filter(|rest| {
        let rest = rest.as_bytes();
        rest.first().is_some_and(u8::is_ascii_alphabetic) && rest.get(1) == Some(&b':')
    });
    let path = drive.unwrap_or(path).as_bytes();
    let (mut bytes, mut at) = (Vec::with_capacity(path.len()), 0);
    while let Some(&byte) = path.get(at) {
        let code = path.get(at + 1..at + 3).filter(|_| byte == b'%');
        let code = code.and_then(|hex| std::str::from_utf8(hex).ok());
        match code.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(sign) => (bytes.push(sign), at += 3).1,
            None => (bytes.push(byte), at += 1).1,
        }
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> String {
        Printed::of(text, false).text
    }
    #[test]
    fn an_output_reads_as_a_terminal_would_leave_it() {
        for (raw, seen) in [
            ("bir\niki\n\n", "bir\niki"),
            ("bir\r\niki\r\n", "bir\niki"),
            ("%10\r%50\r%100\nbitti", "%100\nbitti"),
            ("\u{1b}[1;32mok\u{1b}[0m", "ok"),
            ("\u{1b}]0;başlık\u{7}a\u{1b}]8;;http://x\u{1b}\\b", "ab"),
            ("a\u{7}\tb\u{202e}", "a\tb"),
            ("", ""),
        ] {
            assert_eq!(lines(raw), seen, "{raw:?}")
        }
    }
    #[test]
    fn only_the_end_of_a_long_output_is_read_and_begins_with_a_whole_line() {
        let dir = std::env::temp_dir().join(format!("ortak-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("uzun.output");
        let rows: String = (0..9000).map(|i| format!("satır {i:05}\n")).collect();
        std::fs::write(&file, &rows).unwrap();
        let all = Log::File(file).read().unwrap();
        assert!(all.cut && all.text.len() <= END && all.text.ends_with("satır 08999"));
        assert!(all.text.starts_with("satır ") && !all.text.contains('\u{fffd}'));
        assert_eq!(
            all.last(2).collect::<Vec<_>>(),
            ["satır 08998", "satır 08999"]
        );
        // One line that is longer than all that is read.
        let file = dir.join("tek.output");
        std::fs::write(&file, "x".repeat(2 * END) + "\n").unwrap();
        let one = Log::File(file).read().unwrap();
        assert!(one.cut && one.text.len() > END / 2);
        assert_eq!(Log::File(dir.join("yok")).read(), None);
        assert_eq!(Log::File(dir.clone()).read(), None, "a folder is none");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn what_an_assistant_tells_is_kept_up_to_a_limit() {
        let log = Log::Told(Arc::default());
        log.tell("bir\n");
        log.tell("iki");
        assert_eq!(log.read().unwrap().text, "bir\niki");
        for i in 0..20_000 {
            log.tell(&format!("satır {i}\n"))
        }
        let Log::Told(told) = &log else { panic!() };
        assert!(told.lock().unwrap().text.len() <= 2 * END);
        let all = log.read().unwrap();
        assert!(all.cut && all.text.ends_with("satır 19999"));
    }
    #[test]
    fn an_address_of_a_file_becomes_its_path() {
        #[cfg(unix)]
        let rows = [
            ("file:///tmp/a%20b/task-1.log", Some("/tmp/a b/task-1.log")),
            ("file:///tmp/%zz", Some("/tmp/%zz")),
            ("/tmp/a", None),
            ("file://a/b", None),
        ];
        #[cfg(windows)]
        let rows = [
            ("file:///C:/a%20b/t.log", Some("C:/a b/t.log")),
            ("file://a/b", None),
        ];
        for (address, expected) in rows {
            assert_eq!(path(address), expected.map(PathBuf::from), "{address}")
        }
    }
}
