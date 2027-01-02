//! Whether a command names the folder in which a run was begun. Many folders have the same
//! name, so a path has to be that of the run, and a bare word has to be more than an
//! argument of `npm` or `git`. In doubt the run is shown: one too many does less harm than
//! one that is missing.
use super::{part, real, word};
use std::path::Path;

/// They get names of folders all day long and start no run.
const EVERYDAY: &str = "\
    [ apt artisan awk black brew cargo cat cd chdir chmod chown cmake composer copy copy-item cp \
    ctest curl cut del diff dir docker dotnet du echo egrep eslint export fd fgrep file find \
    findstr gc gci get-childitem get-content get-item gh git go gradle gradlew grep head \
    http.server jest jq less ln ls make md mkdir mocha more move move-item mv mvn mypy new-item \
    ni ninja npm phpunit pip pip3 playwright pnpm popd prettier printf ps push-location pushd \
    pytest remove-item ren rg ri rm rmdir rsync ruff rustc scp sed select-string set-location sl \
    sleep sls sort ssh stat tail tar tee test test-path touch tree tsc type uniq unittest unzip \
    venv vite vitest wc wget where which write-host write-output yarn zip";
/// What comes after one of them goes on in that folder.
const ENTERS: &str = "\
    cd chdir pushd push-location set-location sl";
/// They only run what comes after them.
const AROUND: &str = "\
    ! % . bash bun bunx bypass call cmd command deno do else env exec if nohup node npx php \
    poetry powershell pwsh py python python3 run sh source start start-process sudo then time \
    timeout until uv uvx while zsh";
fn one_of(all: &str, name: &str) -> bool {
    all.split_whitespace().any(|one| one == name)
}
/// A name does not go on with them.
const ENDS: &str = "\"'`=,;|&(){}<>[]";

/// `words`: in small letters. `near`: the folder lies beside that of the chat or below it.
pub(super) fn names(words: &str, cwd: &Path, near: bool) -> bool {
    let cwd = cwd.to_string_lossy().to_lowercase();
    let cwd = cwd.strip_prefix(r"\\?\").unwrap_or(&cwd);
    let dir = plain(cwd);
    let dir = Folder {
        path: dir.trim_end_matches('/'),
        disk: cwd.get(1..2) == Some(":"),
        near,
    };
    // `cd my\ app`. On Windows the same can be the end of one path before the next word.
    let bare = words.replace("\\ ", " ");
    dir.named(words) || bare != words && dir.named(&bare)
}
/// One way to write a path: `E:\x`, `e:/x` and `/e/x` are the same folder.
fn plain(text: &str) -> String {
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut text = text.replace('\\', "/");
    while text.contains("//") {
        text = text.replace("//", "/")
    }
    let (mut all, mut rest) = (String::with_capacity(text.len()), text.as_str());
    while let Some(at) = rest.find(":/") {
        let mut before = rest[..at].chars().rev();
        let letter = before.next().is_some_and(|c| c.is_ascii_alphabetic());
        if letter && !before.next().is_some_and(char::is_alphanumeric) {
            all.extend([&rest[..at - 1], "/", &rest[at - 1..at]])
        } else {
            all.push_str(&rest[..=at])
        }
        rest = &rest[at + 1..]
    }
    all + rest
}
fn stops(c: char) -> bool {
    c.is_whitespace() || ENDS.contains(c)
}
/// A name ends before this. `harita.md` is the name of something else.
fn ends(rest: &str) -> bool {
    let rest = rest.strip_prefix('.').unwrap_or(rest);
    !rest.starts_with(part)
}

struct Folder<'a> {
    path: &'a str,
    /// The first part is the letter of a disk.
    disk: bool,
    near: bool,
}
impl Folder<'_> {
    fn named(&self, words: &str) -> bool {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        if word(words, name).is_none() {
            return false;
        }
        let mut text = plain(words);
        if text.contains("~/")
            && let Some(home) = crate::model::home()
        {
            let home = plain(&home.to_string_lossy().to_lowercase());
            text = text.replace("~/", &format!("{}/", home.trim_end_matches('/')))
        }
        if whole(&text, self.path).next().is_some() {
            return true;
        }
        let codex = word(&text, "codex");
        let sure = self.near
            || codex.is_some_and(|at| word(&text[at..], "exec").is_some())
            || self.below(&text);
        text.match_indices(name).any(|(at, _)| {
            let (before, rest) = (&text[..at], &text[at + name.len()..]);
            if before.ends_with(part) || rest.starts_with(part) {
                return false;
            }
            let path = before.ends_with('/') && ends(rest);
            let fits = path.then(|| self.fits(before, name)).flatten();
            fits.unwrap_or_else(|| sure || starts(&text, at, name))
        })
    }
    /// Whether the path that leads to the name here can be this folder. None: it has only
    /// the name.
    fn fits(&self, before: &str, name: &str) -> Option<bool> {
        let last = before.char_indices().rev().find(|(_, c)| stops(*c));
        let (outer, path) = before.split_at(last.map_or(0, |(at, c)| at + c.len_utf8()));
        // `"$DIR"/name`: nobody knows what comes before that.
        let mut open = goes_on(outer);
        let absolute = path.starts_with('/') && !open;
        let mut parts = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => _ = parts.pop(),
                _ if part.contains(['$', '%', '*', '?']) => {
                    parts.clear();
                    open = true
                }
                _ => parts.push(part),
            }
        }
        parts.push(name);
        let path = format!("/{}", parts.join("/"));
        if absolute && !open {
            let same = || real(Path::new(&path)) == real(Path::new(self.path));
            return Some(path == self.path || same());
        }
        // A space can belong to the name of a folder too.
        let tail = self.path.ends_with(&path) || self.path.ends_with(&path.replacen('/', " ", 1));
        (open || parts.len() > 1).then_some(tail)
    }
    /// The command names a folder above this one, or a file there.
    fn below(&self, text: &str) -> bool {
        let above = self.path.match_indices('/').map(|(at, _)| &self.path[..at]);
        above.skip(1 + usize::from(self.disk)).any(|above| {
            whole(text, above).any(|rest| {
                let Some(file) = rest.strip_prefix('/') else {
                    return true;
                };
                let file = &file[..file.find(stops).unwrap_or(file.len())];
                file.is_empty() || !file.contains('/') && file.contains(['.', '$', '%', '*'])
            })
        })
    }
}
/// What follows wherever this whole path stands.
fn whole<'a>(text: &'a str, path: &'a str) -> impl Iterator<Item = &'a str> {
    text.match_indices(path).filter_map(|(at, _)| {
        let inner = |c: char| c.is_alphanumeric() || "_-./~$%)}".contains(c);
        let rest = &text[at + path.len()..];
        (!text[..at].ends_with(inner) && ends(rest)).then_some(rest)
    })
}
/// The text ends within a word: behind `$(pwd)`, `${DIR}` or a closing quotation mark.
fn goes_on(text: &str) -> bool {
    let mut back = text.chars().rev();
    match back.next() {
        Some(')' | '}' | ']') => true,
        Some('"' | '\'') => back.next().is_some_and(|c| !stops(c) && c != ':'),
        _ => false,
    }
}

/// A script or a program of the user gets the word that stands here.
fn starts(text: &str, at: usize, name: &str) -> bool {
    let mut parts = parts(text);
    let Some((start, _)) = parts.by_ref().find(|(start, part)| start + part.len() > at) else {
        return true;
    };
    let program = program(&text[start..at + name.len()]).unwrap_or(name);
    !one_of(EVERYDAY, program)
        || one_of(ENTERS, program)
            && parts.any(|(_, part)| self::program(part).is_some_and(|p| !one_of(EVERYDAY, p)))
}
/// The single commands, and where each of them begins.
fn parts(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let cut = move |&(at, c): &(usize, char)| {
        let (before, rest) = (&text[..at], &text[at + c.len_utf8()..]);
        let space = |c: char| c.is_whitespace() || c == '|';
        match c {
            '\n' | ';' | '&' | ')' | '}' | '`' => true,
            // `rg 'a|b'`, `feat(a)` and `{a,b}` are single words.
            '|' => before.ends_with(space) || rest.starts_with(space),
            '(' => !before.ends_with(char::is_alphanumeric),
            '{' => rest.starts_with(char::is_whitespace),
            _ => false,
        }
    };
    let ends = text.char_indices().filter(cut).map(|(at, _)| at);
    let mut start = 0;
    ends.chain([text.len()]).map(move |end| {
        let part = (start, &text[start..end]);
        // Each of these marks is one byte long.
        start = end + 1;
        part
    })
}
/// The program of a command, without the shell or whatever else runs it.
fn program(command: &str) -> Option<&str> {
    let words = command.split(|c: char| c.is_whitespace() || "\"',".contains(c));
    words.filter(|word| !word.is_empty()).find_map(|word| {
        let name = word.rsplit('/').next().unwrap_or_default();
        let ends = [".exe", ".cmd", ".bat"];
        let name = ends
            .iter()
            .find_map(|end| name.strip_suffix(end))
            .unwrap_or(name);
        let passes = word.contains('=')
            || word.starts_with(|c: char| matches!(c, '-' | '$' | '<' | '>') || c.is_ascii_digit())
            // `cmd /c`
            || word.starts_with('/') && word.len() == 2
            || one_of(AROUND, name);
        (!passes).then_some(name)
    })
}
