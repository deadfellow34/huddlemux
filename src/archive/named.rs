//! Files that a chat has named with their whole path, as its logs tell. An answer often says
//! only the end of a path that the chat knows in full.
use super::{deeds::crew, lines};
use crate::{
    json::{self, Value, quote},
    model::home,
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The longest path that is looked for, and the longest record that is read.
const LONGEST: usize = 1024;
const RECORD: usize = 8 * 1024 * 1024;
/// So many places of one name are looked at, the last ones.
const PLACES: usize = 64;
/// In one text a name is looked at this often, with so many beginnings of its path.
const TIMES: usize = 500;
const STARTS: usize = 8;
/// The host answers nobody else meanwhile.
const PATIENCE: Duration = Duration::from_secs(5);

/// The file whose path ends like this: the one that the chat named last, of those that
/// are there.
pub fn find(log: &Path, end: &str) -> Option<PathBuf> {
    let end = format!("/{}", slashes(end).trim_start_matches("./"));
    let mut places: Vec<String> = Vec::new();
    each(log, &end, &mut |path| {
        if slashes(path).ends_with(&end) {
            places.retain(|known| known != path);
            if places.len() == PLACES {
                places.remove(0);
            }
            places.push(path.to_owned())
        }
    });
    let mut files = places.iter().rev().filter_map(|path| whole(path));
    files.find(|path| path.is_file())
}
/// Whether this is what is said of a name that more than one file has, here or by a host.
pub fn many(why: &str) -> bool {
    why.contains(" adında birden çok dosya var: ")
}
/// Whether the chat has named the file with this whole path.
pub fn knows(log: &Path, path: &str) -> bool {
    let wanted = whole(path);
    let mut found = false;
    each(log, &slashes(path), &mut |named| {
        found |= wanted.is_some() && whole(named) == wanted
    });
    found
}
/// A whole path of this computer, also one from the folder of the user. None on a share of
/// the network: on Windows only looking there can sign in to a stranger's server.
pub fn whole(path: &str) -> Option<PathBuf> {
    let slash = |c: char| c == '/' || c == '\\';
    if path.starts_with(slash) && path[1..].starts_with(slash) {
        return None;
    }
    let path = match path.strip_prefix("~/").or(path.strip_prefix("~\\")) {
        Some(rest) => PathBuf::from(home()?).join(rest.trim_start_matches(slash)),
        None => PathBuf::from(path),
    };
    path.is_absolute().then_some(path)
}
/// A stroke is part of a name where it parts no folders.
fn slashes(path: &str) -> String {
    match cfg!(windows) {
        true => path.replace('\\', "/"),
        false => path.to_owned(),
    }
}

/// Tells every whole path in the logs that could end with the name of `path`, the last one
/// at the end. The chat itself has the last word after its sub-agents.
fn each(log: &Path, path: &str, tell: &mut dyn FnMut(&str)) {
    let name = path.rsplit('/').next().unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let mut logs = crew(&log.with_extension("").join("subagents"));
    logs.sort_by_cached_key(|log| fs::metadata(log).and_then(|about| about.modified()).ok());
    logs.push(log.to_owned());
    let written = quote(name);
    let written = &written[1..written.len() - 1];
    let over = Instant::now() + PATIENCE;
    let mut line = Vec::new();
    for log in logs {
        let Ok(file) = File::open(log) else { continue };
        let mut file = BufReader::with_capacity(1024 * 1024, file);
        while let Ok(Some(_)) = lines::next(&mut file, &mut line, RECORD, over) {
            let text = std::str::from_utf8(&line).ok();
            let text = text.filter(|text| text.contains(written));
            if let Some(record) = text.and_then(|text| json::parse(text.trim_end().as_bytes())) {
                within(&record, name, 0, tell)
            }
        }
    }
}
fn within(value: &Value<'_>, name: &str, depth: usize, tell: &mut dyn FnMut(&str)) {
    match value {
        Value::Array(items) => items.iter().for_each(|v| within(v, name, depth, tell)),
        Value::Object(fields) => fields
            .iter()
            .for_each(|(_, v)| within(v, name, depth, tell)),
        Value::String(text) if text.contains(name) => {
            // Codex writes down what a tool was given as JSON in a text.
            let inner = text.starts_with(['{', '[']) && depth < 3;
            match inner.then(|| json::parse(text.as_bytes())).flatten() {
                Some(inner) => within(&inner, name, depth + 1, tell),
                None => paths(text, name, tell),
            }
        }
        _ => {}
    }
}
/// The whole paths in a text that end with this name. Where one begins is not certain when
/// its folders have blanks in their names, so each beginning is told, the longest one first.
fn paths(text: &str, name: &str, tell: &mut dyn FnMut(&str)) {
    for (at, _) in text.match_indices(name).take(TIMES) {
        let end = at + name.len();
        let mut rest = text[end..].chars();
        let more = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let longer = match rest.next() {
            Some('.' | '-') => more(rest.next()),
            Some('/' | '~') => true,
            next => more(next),
        };
        if longer || !text[..at].ends_with(['/', '\\']) {
            continue;
        }
        let mut from = at.saturating_sub(LONGEST);
        while !text.is_char_boundary(from) {
            from += 1
        }
        let from = text[from..at].rfind('\n').map_or(from, |n| from + n + 1);
        // Behind these a path goes on, or it is one of another computer.
        let on = |c: char| c.is_alphanumeric() || "/\\._-~@%#&?+:)]}".contains(c);
        let start = |(i, _)| {
            let before = text[..from + i].chars().next_back();
            let start = &text[from + i..end];
            (before.is_none_or(|c| !on(c)) && begins(start)).then_some(start)
        };
        let starts = text[from..at].char_indices().rev().filter_map(start);
        let starts: Vec<_> = starts.take(STARTS).collect();
        starts.into_iter().rev().for_each(&mut *tell)
    }
}
/// "/", "~/" or a drive at the start, and no share.
fn begins(text: &str) -> bool {
    let b = text.as_bytes();
    let slash = |b: Option<&u8>| matches!(b, Some(b'/' | b'\\'));
    match b[0] {
        b'/' => !slash(b.get(1)),
        b'~' => slash(b.get(1)),
        first => first.is_ascii_alphabetic() && b.get(1) == Some(&b':') && slash(b.get(2)),
    }
}

#[cfg(all(test, unix))]
mod tests;
