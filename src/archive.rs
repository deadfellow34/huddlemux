use crate::{
    chat::{self, Chat, Message},
    fork, json,
    model::{Provider, safe},
};
use std::{
    fs::File,
    io::{self, BufRead, Read, Seek, SeekFrom},
    path::Path,
};
pub mod aide;
pub mod author;
pub(crate) mod crew;
pub mod deeds;
pub mod follow;
mod given;
pub mod goal;
pub mod ledger;
mod lines;
pub mod named;
pub mod story;
pub mod week;
mod whole;
pub mod working;

const WINDOW: u64 = 1024 * 1024;
const RECORD_LIMIT: u64 = 16 * WINDOW;
const PAGE_LIMIT: usize = 96 * 1024;
/// Windows read for one page while none of them holds a message.
const SCANNED: usize = 8;

pub fn fold(text: &str) -> String {
    text.replace('İ', "i").to_lowercase()
}

/// Lines from a log, with the messages as they were written.
pub(crate) fn restored(path: &Path, provider: Provider, lines: Vec<u8>) -> Vec<u8> {
    match whole::Whole::beside(path, provider) {
        Some(mut whole) => whole.restore(lines),
        None => lines,
    }
}
pub type Page = (Vec<Message>, Option<u64>);
pub struct Archive {
    file: File,
    pub provider: Provider,
    api: bool,
    pub query: String,
    // Exclusive end offsets, newest window first. Earlier windows can be
    // revisited without retaining their text or loading the entire log.
    pub ends: Vec<u64>,
    pub window: usize,
    pub entries: Vec<Message>,
    previous: Option<u64>,
    /// The turn of Codex that is being read.
    turn: Option<String>,
    pub current: usize,
    /// The log beside this one that has its long messages.
    whole: Option<whole::Whole>,
}
impl Archive {
    pub fn new(path: &Path, chat: &Chat, query: &str) -> io::Result<Self> {
        let log = Self::of(path, chat.connection.provider(), chat.connection.api())?;
        let query = fold(&crate::model::clean(query));
        let whole = whole::Whole::beside(path, chat.connection.provider());
        Ok(Self {
            query,
            whole,
            ..log
        })
    }
    fn of(path: &Path, provider: Provider, api: bool) -> io::Result<Self> {
        // One of the archive of old chats is opened for it.
        Self::over(File::open(crate::storage::ready(path)?)?, provider, api)
    }
    fn over(file: File, provider: Provider, api: bool) -> io::Result<Self> {
        let end = file.metadata()?.len();
        Ok(Self {
            file,
            provider,
            api,
            query: String::new(),
            ends: vec![end],
            window: 0,
            entries: Vec::new(),
            previous: None,
            turn: None,
            current: 0,
            whole: None,
        })
    }
    fn chunk(&mut self, end: u64) -> io::Result<(u64, Vec<u8>)> {
        let mut span = WINDOW;
        let mut tail = Vec::new();
        loop {
            let start = end.saturating_sub(span + 1);
            // When a record spans several windows, read and search just the
            // newly exposed prefix. The tail has no interior line breaks.
            let size = (end - start) as usize;
            let mut buf = Vec::with_capacity(size);
            buf.resize(size - tail.len(), 0);
            self.file.seek(SeekFrom::Start(start))?;
            self.file.read_exact(&mut buf)?;
            if start == 0 {
                buf.extend_from_slice(&tail);
                return Ok((0, buf));
            }
            // Skip the partial first line. Don't discard the last record just
            // because its terminating newline happens to be the only one.
            let skip = buf.as_slice().skip_until(b'\n')?;
            if skip < size && buf[..skip].ends_with(b"\n") {
                buf.drain(..skip);
                buf.extend_from_slice(&tail);
                return Ok((start + skip as u64, buf));
            }
            if span == RECORD_LIMIT {
                return Ok((start, Vec::new()));
            }
            buf.extend_from_slice(&tail);
            tail = buf;
            span *= 2;
        }
    }
    /// The same for what is shown of it. These lines can be longer than those of the log.
    fn told(&mut self, end: u64) -> io::Result<(u64, Vec<u8>)> {
        let (start, bytes) = self.chunk(end)?;
        let bytes = match &mut self.whole {
            Some(whole) => whole.restore(bytes),
            None => bytes,
        };
        Ok((start, bytes))
    }
    fn push(&mut self, user: bool, text: &str, at: Option<i64>) {
        let (query, entries) = (&self.query, &mut self.entries);
        parts(&mut self.previous, user, text, |part| {
            if query.is_empty() || fold(part).contains(query) {
                entries.push(Message {
                    user,
                    text: part.to_owned(),
                    at,
                    ..Default::default()
                })
            }
        })
    }
    /// Reads one record of the log.
    fn record(&mut self, line: &[u8]) {
        let Some(v) = json::parse(line) else {
            return;
        };
        let first = self.entries.len();
        let mark = fork::mark(&v, self.api, self.provider, &mut self.turn);
        let codex = !self.api && self.provider == Provider::Codex;
        if self.provider == chat::ONCE || codex && codex_boundary(&v) {
            self.previous = None;
        }
        chat::message(&v, self.api, self.provider, |user, text, at| {
            self.push(user, text, at)
        });
        match pictured(&v, self.api, self.provider) {
            Pictured::No => {}
            Pictured::Alone(words) => self.push(true, &words, chat::logged(&v)),
            Pictured::Beside(count) => {
                if let Some(m) = self.entries.get_mut(first).filter(|m| m.user) {
                    m.pictures = count
                }
            }
        }
        for m in &mut self.entries[first..] {
            m.mark.clone_from(&mark)
        }
    }
    fn load(&mut self, window: usize) -> io::Result<()> {
        let end = self.ends[window];
        let (start, bytes) = self.told(end)?;
        self.entries.clear();
        (self.previous, self.turn) = (None, None);
        for line in bytes.split(|&b| b == b'\n') {
            if line.is_empty() {
                continue;
            }
            self.record(line)
        }
        self.window = window;
        if start > 0 && window + 1 == self.ends.len() {
            self.ends.push(start)
        }
        Ok(())
    }
    pub fn seek_page(&mut self, mut window: usize, older: bool) -> io::Result<()> {
        // Skip tool-only gaps without making a key press scan an unbounded file.
        let mut scanned = 0;
        loop {
            self.load(window)?;
            scanned += 1;
            if !self.entries.is_empty() || scanned >= SCANNED {
                break;
            }
            if older && window + 1 < self.ends.len() {
                window += 1
            } else if !older && window > 0 {
                window -= 1
            } else {
                break;
            }
        }
        self.current = if older {
            self.entries.len().saturating_sub(1)
        } else {
            0
        };
        Ok(())
    }
    pub fn step(&mut self, older: bool) -> io::Result<bool> {
        if older && self.current > 0 {
            self.current -= 1;
            return Ok(true);
        }
        if !older && self.current + 1 < self.entries.len() {
            self.current += 1;
            return Ok(true);
        }
        let next = if older {
            self.window + 1
        } else if self.window > 0 {
            self.window - 1
        } else {
            return Ok(false);
        };
        if next >= self.ends.len() {
            return Ok(false);
        }
        self.seek_page(next, older)?;
        Ok(true)
    }
    pub fn begin(&mut self) -> io::Result<()> {
        self.seek_page(0, true)
    }
}
impl Archive {
    pub fn page(path: &Path, chat: &Chat, query: &str, end: Option<u64>) -> io::Result<Page> {
        let mut a = Self::new(path, chat, query)?;
        if let Some(n) = end {
            a.ends[0] = a.ends[0].min(n)
        }
        a.begin()?;
        Ok((a.entries, a.ends.get(a.window + 1).copied()))
    }
    /// Hands over the messages of a log, the last one first, until `each` has
    /// enough. Only a line at which `last` points is read: it tells where in
    /// some bytes something may stand that matters, looking from their end.
    /// Goes on from window to window while it is `wanted`.
    pub fn sift(
        path: &Path,
        chat: &Chat,
        last: &dyn Fn(&[u8]) -> Option<usize>,
        wanted: &dyn Fn() -> bool,
        each: &mut dyn FnMut(Message) -> bool,
    ) -> io::Result<()> {
        let (api, provider) = (chat.connection.api(), chat.connection.provider());
        if let Some((lines, all)) = crate::storage::lines(path, last, wanted)? {
            let mut fits =
                |line: &[u8]| !said(line, api, provider).into_iter().rev().all(&mut *each);
            if !lines.iter().rev().any(|line| fits(line)) && !all {
                // Many lines looked right and none was. Now every one is tried, from the
                // first to the last, and the last that was right is told again.
                if let Some(line) = crate::storage::line(path, last, wanted, &mut fits)? {
                    fits(&line);
                }
            }
            return Ok(());
        }
        // Whoever looks through all chats has not opened this one.
        let mut a = Self::over(File::open(crate::storage::found(path)?)?, provider, api)?;
        a.whole = whole::Whole::beside(path, provider);
        let mut end = a.ends[0];
        while end > 0 && wanted() {
            let (start, bytes) = a.told(end)?;
            let mut rest = &bytes[..];
            while let Some(at) = last(rest) {
                let new = |b: &u8| *b == b'\n';
                let from = rest[..at].iter().rposition(new).map_or(0, |i| i + 1);
                let to = rest[at..].iter().position(new);
                let line = &rest[from..to.map_or(rest.len(), |i| at + i)];
                if !said(line, a.api, a.provider)
                    .into_iter()
                    .rev()
                    .all(&mut *each)
                {
                    return Ok(());
                }
                rest = &rest[..from.saturating_sub(1)]
            }
            end = start
        }
        Ok(())
    }
}
/// The messages in one line.
fn said(line: &[u8], api: bool, provider: Provider) -> Vec<Message> {
    let mut found = Vec::new();
    if let Some(v) = json::parse(line) {
        chat::message(&v, api, provider, |user, text, at| {
            let text = safe(text).trim_matches('\n').to_owned();
            if !text.trim().is_empty() {
                found.push(Message {
                    user,
                    text,
                    at,
                    ..Default::default()
                })
            }
        })
    }
    found
}
/// The pictures in a record of the user.
enum Pictured {
    No,
    /// So many go with its words.
    Beside(usize),
    /// Nothing was written. These words stand for the message; the brackets say
    /// that they are not from the user.
    Alone(String),
}
/// A retry may have the same words as a question that produced no output.
/// Message-only pages and detailed history must keep the same questions.
fn codex_boundary(v: &json::Value<'_>) -> bool {
    v["type"].text() == "event_msg"
        && matches!(
            v["payload"]["type"].text(),
            "task_started" | "turn_started" | "turn_aborted"
        )
}
fn pictured(v: &json::Value<'_>, api: bool, provider: Provider) -> Pictured {
    let count = chat::pictures(v, api, provider).len();
    if count == 0 {
        return Pictured::No;
    }
    let mut silent = true;
    chat::message(v, api, provider, |_, text, _| {
        silent &= text.trim().is_empty()
    });
    match count {
        n if !silent => Pictured::Beside(n),
        1 => Pictured::Alone("[Görsel]".into()),
        n => Pictured::Alone(format!("[{n} görsel]")),
    }
}
/// The parts of a message that are shown: none when it is empty or only repeats
/// the event before it.
fn parts(previous: &mut Option<u64>, user: bool, text: &str, part: impl FnMut(&str)) {
    let cleaned = safe(text);
    let rest = cleaned.trim_matches('\n');
    if rest.trim().is_empty() {
        return;
    }
    // Compare adjacent provider events before filtering or splitting.
    // A hidden answer still separates two identical user messages. The
    // time is left out: a repeated event may carry a later one.
    let event = crate::cache::hash((user, rest));
    if previous.replace(event) == Some(event) {
        return;
    }
    split(rest, part)
}
fn split(mut rest: &str, mut part: impl FnMut(&str)) {
    while !rest.is_empty() {
        let mut cut = rest.len().min(PAGE_LIMIT);
        while !rest.is_char_boundary(cut) {
            cut -= 1
        }
        if cut < rest.len()
            && let Some(n) = rest[..cut].rfind('\n')
            && n > cut / 2
        {
            cut = n + 1
        }
        part(&rest[..cut]);
        rest = &rest[cut..];
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_record_can_begin_exactly_at_a_window_boundary() {
        let file = std::env::temp_dir().join(format!(
            "ortak-boundary-{}",
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let window = WINDOW as usize;
        let earlier = format!("{}\n", "x".repeat(3 * window));
        let last = format!("{}{}\n", "a".repeat(window), "b".repeat(window));
        std::fs::write(&file, format!("{earlier}{last}")).unwrap();
        let mut archive = Archive::of(&file, Provider::Codex, false).unwrap();
        for missing in [0, 1] {
            let (start, bytes) = archive.chunk(archive.ends[0] - missing).unwrap();
            assert_eq!(start, earlier.len() as u64);
            assert!(bytes == last.as_bytes()[..last.len() - missing as usize]);
        }
        let (start, bytes) = archive.chunk(earlier.len() as u64).unwrap();
        assert_eq!(start, 0);
        assert!(bytes == earlier.as_bytes());
        drop(archive);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn search_navigates_across_tool_output_in_both_directions() {
        let file = std::env::temp_dir().join(format!(
            "ortak-reader-{}",
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let first =
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"İlk ödeme"}}"#;
        let last =
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"İkinci ÖDEME"}}"#;
        let middle = r#"{"type":"event_msg","payload":{"type":"agent_message","phase":"commentary","message":"ödeme"}}"#;
        let log = format!(
            "{first}\n{{\"type\":\"tool\",\"payload\":\"{}\"}}\n{middle}\n{last}",
            "x".repeat(WINDOW as usize * 2)
        );
        std::fs::write(&file, log).unwrap();
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let mut data = Archive::new(&file, &chat, "ödeme").unwrap();
        data.begin().unwrap();
        let current = |data: &Archive| {
            let m = &data.entries[data.current];
            (m.user, m.text.clone())
        };
        assert_eq!(current(&data), (false, "İkinci ÖDEME".into()));
        assert!(data.step(true).unwrap());
        assert_eq!(current(&data), (true, "İlk ödeme".into()));
        assert!(!data.step(true).unwrap());
        assert!(data.step(false).unwrap());
        assert_eq!(current(&data), (false, "İkinci ÖDEME".into()));
        assert!(!data.step(false).unwrap());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_message_tells_how_many_pictures_it_had() {
        let read = |provider, lines: &[&str]| {
            let chat = Chat::new(provider, None).unwrap();
            let mut data = Archive::new(Path::new("Cargo.toml"), &chat, "").unwrap();
            lines.iter().for_each(|line| data.record(line.as_bytes()));
            let row = |m: Message| (m.user, m.text, m.pictures);
            data.entries.into_iter().map(row).collect::<Vec<_>>()
        };
        let picture =
            r#"{"type":"image","source":{"type":"base64","media_type":"image/png","data":"aaaa"}}"#;
        let claude =
            |parts: &str| format!(r#"{{"type":"user","message":{{"content":[{parts}]}}}}"#);
        let (both, two) = (
            claude(&format!(r#"{picture},{{"type":"text","text":"Bu ne?"}}"#)),
            claude(&format!("{picture},{picture}")),
        );
        // Claude Code tells the model where its copy lies. That is not for the user.
        let copy = r#"{"type":"user","isMeta":true,"message":{"content":[{"type":"text","text":"[Image: source: /x.png]"}]}}"#;
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"image"}]}]}}"#;
        assert_eq!(
            read(Provider::Claude, &[&both, copy, &two, result]),
            [(true, "Bu ne?".into(), 1), (true, "[2 görsel]".into(), 0)]
        );
        let codex = |parts: &str| {
            format!(
                r#"{{"type":"event_msg","payload":{{"type":"item_completed","item":{{"type":"UserMessage","content":[{parts}]}}}}}}"#
            )
        };
        let picture = r#"{"type":"local_image","path":"/a.png"}"#;
        let both = codex(&format!(
            r#"{picture},{picture},{{"type":"text","text":"Bak"}}"#
        ));
        assert_eq!(
            read(Provider::Codex, &[&both, &codex(picture)]),
            [(true, "Bak".into(), 2), (true, "[Görsel]".into(), 0)]
        );
    }

    #[test]
    fn repeated_questions_survive_a_filter_that_hides_the_answers() {
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let mut data = Archive::new(Path::new("Cargo.toml"), &chat, "durum").unwrap();
        for _ in 0..2 {
            data.push(true, "Durum?", Some(1));
            data.push(true, "Durum?", Some(2)); // Duplicate provider event.
            data.push(false, "Tamamlandı", None);
        }
        assert_eq!(data.entries.len(), 2);
    }

    #[test]
    fn sifting_goes_back_over_every_window_and_stops_when_told() {
        let file = std::env::temp_dir().join(format!(
            "ortak-sift-{}",
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let said = |n: usize, text: &str| {
            format!(
                r#"{{"type":"event_msg","payload":{{"type":"user_message","message":"{n} {text}"}}}}"#
            )
        };
        let noise = format!(r#"{{"type":"tool","payload":"{}"}}"#, "x".repeat(700_000));
        let mut log = Vec::new();
        for n in 0..6 {
            log.push(said(n, if n % 2 == 0 { "liman" } else { "gemi" }));
            log.push(noise.clone())
        }
        log.push(said(6, "liman"));
        std::fs::write(&file, log.join("\n")).unwrap();
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let find = |word: &str, most: usize, wanted: bool| {
            let (mut texts, looks) = (Vec::new(), std::cell::Cell::new(0));
            let last = |bytes: &[u8]| {
                looks.set(looks.get() + 1);
                let mut places = bytes.windows(word.len()).enumerate().rev();
                places.find(|(_, w)| *w == word.as_bytes()).map(|(i, _)| i)
            };
            Archive::sift(&file, &chat, &last, &|| wanted, &mut |m| {
                texts.push(m.text);
                texts.len() < most
            })
            .unwrap();
            (texts, looks.get())
        };
        let all = ["6 liman", "4 liman", "2 liman", "0 liman"];
        assert_eq!(find("liman", 9, true).0, all);
        assert_eq!(find("gemi", 9, true).0, ["5 gemi", "3 gemi", "1 gemi"]);
        assert_eq!(find("liman", 1, true), (vec!["6 liman".into()], 1));
        assert!(find("yok", 9, true).0.is_empty());
        assert_eq!(find("liman", 9, false), (vec![], 0));
        std::fs::remove_file(&file).unwrap();
        let gone = Archive::sift(&file, &chat, &|_| None, &|| true, &mut |_| true);
        assert!(gone.is_err());
    }

    #[test]
    fn split_long_answers_only_on_valid_boundaries() {
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let mut data = Archive::new(Path::new("Cargo.toml"), &chat, "").unwrap();
        let text = format!("A{}{}", "🌱".repeat(PAGE_LIMIT / 2), "Türkçe");
        data.push(false, &text, Some(1_798_000_000));
        assert_eq!(data.entries.len(), 3);
        assert!(data.entries.iter().all(|m| m.text.len() <= PAGE_LIMIT));
        assert_eq!(
            data.entries
                .iter()
                .map(|m| m.text.as_str())
                .collect::<String>(),
            text
        );
        // Every part of a split answer keeps the answer's time.
        assert!(data.entries.iter().all(|m| m.at == Some(1_798_000_000)));
    }

    #[test]
    fn page_reads_times_from_a_codex_log() {
        let file = std::env::temp_dir().join(format!(
            "ortak-times-{}",
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let log = [
            r#"{"timestamp":"2026-12-20T07:40:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Soru"}}"#,
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"Zamansız"}}"#,
            r#"{"timestamp":"2026-12-21T07:40:00Z","type":"event_msg","payload":{"type":"agent_message","message":"Yanıt"}}"#,
        ]
        .join("\n");
        std::fs::write(&file, log).unwrap();
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let (messages, older) = Archive::page(&file, &chat, "", None).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(older, None);
        let got: Vec<_> = messages
            .iter()
            .map(|m| (m.user, m.text.as_str(), m.at))
            .collect();
        assert_eq!(
            got,
            [
                (true, "Soru", crate::time::parse("2026-12-20T07:40:00Z")),
                (false, "Zamansız", None),
                (false, "Yanıt", crate::time::parse("2026-12-21T07:40:00Z")),
            ]
        );
    }
}
