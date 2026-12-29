//! The list of files on its way to a window over SSH. Names that follow each other share their
//! first folders, so each one says only how much of the one before it keeps. A window that has
//! an earlier list gets what came and went since then.
use super::Files;
use crate::cache::hash;
use std::cmp::Ordering;

/// Bytes of a list as they go over the connection. Its frame takes 4 MB with all signs.
pub const ROOM: usize = 3 * 1024 * 1024;
/// More names than this are no list of the program over there.
const MOST: usize = 200_000;
const LONGEST: usize = 4096;
/// Bytes of all names together. A line of a packed list can stand for a long one.
const WHOLE: usize = 64 * 1024 * 1024;

/// What a window has to know about the list that it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// All of it.
    Whole(String),
    /// What is new and what is gone since the list with this stamp.
    Since(String, String, String),
}

/// Tells one list from another one.
pub fn stamp(files: &Files) -> String {
    format!("{:016x}-{}", hash(files), files.paths.len())
}
/// One line for each name: how many bytes of the last one it begins with, and the rest.
pub fn pack<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    let (mut text, mut last) = (String::new(), "");
    for path in paths {
        let pairs = last.bytes().zip(path.bytes());
        let mut same = pairs.take_while(|(a, b)| a == b).count();
        while !path.is_char_boundary(same) {
            same -= 1
        }
        if !text.is_empty() {
            text.push('\n')
        }
        text.push_str(&format!("{same} {}", &path[same..]));
        last = path
    }
    text
}
/// The names of a packed list. None when it is none: it comes from another computer.
pub fn unpack(text: &str) -> Option<Vec<String>> {
    let mut paths: Vec<String> = Vec::new();
    let mut bytes = 0;
    if text.is_empty() {
        return Some(paths);
    }
    for line in text.split('\n') {
        let (same, rest) = line.split_once(' ')?;
        let last = paths.last().map_or("", String::as_str);
        let path = format!("{}{rest}", last.get(..same.parse().ok()?)?);
        // In order, so that the things in a folder stand behind it.
        let next = paths.is_empty() || last < path.as_str();
        bytes += path.len();
        if !next || !plain(&path) || paths.len() >= MOST || bytes > WHOLE {
            return None;
        }
        paths.push(path)
    }
    Some(paths)
}
/// A name that stays in the project and fits into a line.
fn plain(path: &str) -> bool {
    let whole = path.strip_suffix('/').unwrap_or(path);
    let part = |part: &str| !part.is_empty() && part != "." && part != "..";
    path.len() <= LONGEST && !path.contains(char::is_control) && whole.split('/').all(part)
}
/// As many names as the connection takes at once. The deepest ones stay behind.
pub fn fitting(mut files: Files) -> (Files, String) {
    loop {
        let text = pack(files.paths.iter().map(String::as_str));
        if text.len() <= ROOM {
            return (files, text);
        }
        let most = files.paths.len() * 9 / 10 * ROOM / text.len();
        super::shorten(&mut files.paths, most);
        files.truncated = true
    }
}
/// What a window gets that has the list `old`, or none.
pub fn told(old: Option<&Files>, new: &Files, whole: String) -> Told {
    let Some(old) = old.filter(|old| old.truncated == new.truncated) else {
        return Told::Whole(whole);
    };
    let (mut came, mut went) = (Vec::new(), Vec::new());
    let (mut a, mut b) = (old.paths.iter().peekable(), new.paths.iter().peekable());
    loop {
        match (a.peek(), b.peek()) {
            (None, None) => break,
            (Some(_), None) => went.extend(a.next()),
            (None, Some(_)) => came.extend(b.next()),
            (Some(x), Some(y)) => match x.cmp(y) {
                Ordering::Less => went.extend(a.next()),
                Ordering::Greater => came.extend(b.next()),
                Ordering::Equal => {
                    a.next();
                    b.next();
                }
            },
        }
    }
    let packed = |all: Vec<&String>| pack(all.into_iter().map(String::as_str));
    let (came, went) = (packed(came), packed(went));
    match came.len() + went.len() < whole.len() / 2 {
        true => Told::Since(stamp(old), came, went),
        false => Told::Whole(whole),
    }
}
/// The list `old` with what came and went. None when that does not belong to it.
pub fn since(old: &Files, came: &str, went: &str) -> Option<Vec<String>> {
    let (came, went) = (unpack(came)?, unpack(went)?);
    let known = |path: &String| old.paths.binary_search(path).is_ok();
    if !went.iter().all(known) || came.iter().any(known) {
        return None;
    }
    let stays = |path: &&String| went.binary_search(path).is_err();
    let mut paths: Vec<_> = old.paths.iter().filter(stays).cloned().collect();
    paths.extend(came);
    let bytes: usize = paths.iter().map(String::len).sum();
    paths.sort_unstable();
    (paths.len() <= MOST && bytes <= WHOLE).then_some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Files {
        Files {
            paths: paths.iter().map(|p| (*p).to_owned()).collect(),
            truncated: false,
        }
    }
    fn packed(files: &Files) -> String {
        pack(files.paths.iter().map(String::as_str))
    }

    #[test]
    fn a_short_text_cannot_stand_for_a_list_without_end() {
        let long = "a".repeat(4000);
        let lines = (0..20_000).map(|n| format!("4000 {n:05}"));
        let text: Vec<_> = [format!("0 {long}")].into_iter().chain(lines).collect();
        assert_eq!(unpack(&text[..100].join("\n")).unwrap().len(), 100);
        assert!(unpack(&text.join("\n")).is_none());
    }
    #[test]
    fn a_list_comes_back_as_it_was() {
        let all = files(&["a b.txt", "src/", "src/iç/", "src/iç/ödeme.rs", "src/iğ.rs"]);
        let text = packed(&all);
        assert!(text.contains("\n8 ödeme.rs"), "{text}");
        assert_eq!(unpack(&text), Some(all.paths));
        assert_eq!(unpack(""), Some(Vec::new()));
    }
    #[test]
    fn a_strange_list_is_none() {
        let odd = [
            "0 ../a",
            "0 /etc/passwd",
            "0 a//b",
            "0 b\n0 a",
            "0 a\n0 a",
            "5 a",
            "0 ı\n1 b",
            "0 a\tb",
            "x a",
            "0",
        ];
        for text in odd {
            assert_eq!(unpack(text), None, "{text}")
        }
    }
    #[test]
    fn only_what_changed_is_told_when_that_is_less() {
        let names: Vec<_> = (100..200).map(|n| format!("src/dosya-{n}.rs")).collect();
        let mut old: Vec<_> = names.iter().map(String::as_str).collect();
        old.insert(0, "src/");
        let mut new = old.clone();
        new.remove(5);
        new.push("yeni.txt");
        let (old, new) = (files(&old), files(&new));
        let Told::Since(base, came, went) = told(Some(&old), &new, packed(&new)) else {
            panic!("all of it")
        };
        assert_eq!((base, &*came), (stamp(&old), "0 yeni.txt"));
        assert_eq!(since(&old, &came, &went), Some(new.paths.clone()));
        // It belongs to another list.
        assert_eq!(since(&new, &came, &went), None);
        let other = files(&["başka.txt"]);
        let whole = || Told::Whole(packed(&new));
        assert_eq!(told(Some(&other), &new, packed(&new)), whole());
        assert_eq!(told(None, &new, packed(&new)), whole());
    }
    #[test]
    fn a_list_that_is_too_long_loses_its_deepest_names() {
        let long = "x".repeat(200);
        let mut paths: Vec<_> = (0..20_000).map(|n| format!("d/{n:05}{long}")).collect();
        paths.insert(0, "d/".into());
        paths.push("e.txt".into());
        let all = Files {
            paths,
            truncated: false,
        };
        let (some, text) = fitting(all);
        assert!(some.truncated && text.len() <= ROOM && some.paths.len() > 10_000);
        assert_eq!(some.paths.last().unwrap(), "e.txt");
    }
}
