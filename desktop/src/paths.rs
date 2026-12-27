//! Whole paths in an answer, such as `E:\iş notları\rapor.md`. An assistant
//! names them in a sentence, so they are looked for in the text; where one
//! ends has to be guessed when its folders have blanks in their names.
use std::{borrow::Cow, ops::Range};

/// No path that a person can read is longer.
const LONGEST: usize = 400;
/// What stands behind the last dot of a file name, for certain.
const ENDINGS: &[&str] = &[
    "avi", "avif", "bat", "bmp", "c", "cc", "cfg", "cmd", "conf", "cpp", "cs", "css", "csv",
    "dart", "db", "dll", "doc", "docx", "env", "exe", "gif", "go", "gz", "h", "heic", "hpp", "htm",
    "html", "ico", "ini", "ipynb", "java", "jpeg", "jpg", "js", "json", "jsonl", "jsx", "kt",
    "lnk", "lock", "log", "lua", "m", "md", "mjs", "mkv", "mov", "mp3", "mp4", "msi", "odt", "pdf",
    "php", "png", "ppt", "pptx", "ps1", "py", "rar", "rb", "rs", "rtf", "scss", "sh", "sln", "sql",
    "sqlite", "svelte", "svg", "swift", "tar", "toml", "ts", "tsv", "tsx", "txt", "vue", "wav",
    "webp", "xls", "xlsx", "xml", "yaml", "yml", "zig", "zip",
];
/// These cannot be in the name of a file on Windows.
fn forbidden(c: char) -> bool {
    c.is_control() || "<>\"|?*`".contains(c)
}
/// "C:\" or "C:/" at the start of `text`.
pub fn drive(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')
}
/// Two slashes at the start, in any mix: Windows takes that for a computer of the network.
pub fn share(path: &str) -> bool {
    let mut first = path.chars().take(2);
    let slash = |c| matches!(c, Some('/' | '\\'));
    slash(first.next()) && slash(first.next())
}
/// What may stand behind a name in a sentence.
fn over(rest: &str) -> bool {
    let mut next = rest.chars();
    match next.next() {
        None => true,
        Some('.') => next.next().is_none_or(char::is_whitespace),
        Some(c) => c.is_whitespace() || ",;:!?)]}'’”»*_\"`|<>".contains(c),
    }
}
/// Where the name of a file ends that begins with a drive.
fn end_of(path: &str) -> usize {
    let most = path.char_indices().find(|(i, c)| {
        *i >= LONGEST
            || forbidden(*c)
            || *c == ':' && *i != 1
            || *c == '/' && path[*i..].starts_with("//")
    });
    let path = &path[..most.map_or(path.len(), |(i, _)| i)];
    let mut unsure = None;
    for (dot, _) in path.match_indices('.') {
        let ending = path[dot + 1..]
            .find(|c: char| !c.is_alphanumeric())
            .map_or(&path[dot + 1..], |n| &path[dot + 1..dot + 1 + n]);
        let end = dot + 1 + ending.len();
        let named = !path[..dot].ends_with(['\\', '/']);
        if !named || !(1..=10).contains(&ending.chars().count()) || !over(&path[end..]) {
            continue;
        }
        if ENDINGS.contains(&&*ending.to_ascii_lowercase()) {
            return end;
        }
        if ending.contains(char::is_alphabetic) && unsure.is_none() {
            unsure = Some(end)
        }
    }
    // A folder: only what is followed by a folder can have a blank in its name.
    unsure.unwrap_or_else(|| {
        let last = path.rfind(['\\', '/']).map_or(0, |i| i + 1);
        let word = path[last..].find(char::is_whitespace);
        let end = word.map_or(path.len(), |n| last + n);
        path[..end]
            .trim_end_matches(['.', ',', ';', '!', ')', ']', '\'', '’', '”', ' '])
            .len()
    })
}
/// Where a path like "/home/ali/a.rs" or "~/a.rs" ends. It has no blanks, and
/// it is only taken for one with a folder and with an ending.
fn end_of_unix(path: &str) -> Option<usize> {
    let stop = |c: char| c.is_whitespace() || forbidden(c) || ",;:)]}'’”»".contains(c);
    let word = &path[..path.find(stop).unwrap_or(path.len())];
    let word = word.trim_end_matches(['.', '!']);
    let (folder, name) = word.rsplit_once('/')?;
    let (stem, ending) = name.rsplit_once('.')?;
    let folder = folder.trim_start_matches('~').len() > 1 || word.starts_with("~/");
    let ending = ENDINGS.contains(&&*ending.to_ascii_lowercase());
    let real = folder && ending && !stem.is_empty() && !word.contains("//");
    (real && word.len() <= LONGEST).then_some(word.len())
}
/// ":12" and ":12:5" behind a name.
fn line_mark(rest: &str) -> usize {
    let mut len = 0;
    for _ in 0..2 {
        let Some(number) = rest[len..].strip_prefix(':') else {
            break;
        };
        let digits = number.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=7).contains(&digits) {
            break;
        }
        len += 1 + digits
    }
    len
}
/// The whole paths in a line of an answer, with the lines they name.
pub fn within(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    if memchr::memchr2(b'/', b'\\', bytes).is_none() {
        return found;
    }
    // Jump to a Unix path or a drive separator. The letter preceding
    // a colon must be ASCII before we can take a slice starting there.
    let mut consumed = 0;
    for i in memchr::memchr3_iter(b'/', b'~', b':', bytes) {
        let at = if bytes[i] == b':' {
            if i == 0 || !bytes[i - 1].is_ascii_alphabetic() {
                continue;
            }
            i - 1
        } else {
            i
        };
        if at < consumed {
            continue;
        }
        let before = text[..at].chars().next_back().unwrap_or(' ');
        if before.is_alphanumeric() || "/\\:._-~@%#=&?".contains(before) {
            continue;
        }
        let rest = &text[at..];
        let len = if bytes[i] == b':' {
            if !drive(rest) || rest[2..].starts_with("//") {
                continue;
            }
            Some(end_of(rest)).filter(|n| *n > 3)
        } else {
            end_of_unix(rest)
        };
        if let Some(len) = len {
            consumed = at + len + line_mark(&rest[len..]);
            found.push(at..consumed);
        }
    }
    found
}
/// Whether code in a sentence is one whole path. A folder can be one too.
pub fn is_one(code: &str) -> bool {
    if code.len() > LONGEST || code.contains(forbidden) {
        return false;
    }
    if !drive(code) {
        return within(code).first() == Some(&(0..code.len()));
    }
    let end = end_of(code);
    let end = end + line_mark(&code[end..]);
    // "C:\araç\python.exe a.py" is a command. Without an ending it is a folder.
    let whole = &code[3..];
    end > 3 && (end == code.len() || !whole.contains([':', '.']) && !whole.contains(" -"))
}

/// Markdown reads "\." as an escaped dot, and `E:\proje\.scratch` would lose a
/// stroke. `before` is what stands in front of `more` already. Gives `more`
/// with every stroke of such a path doubled where Markdown would take it.
pub fn kept<'a>(before: &str, more: &'a str) -> Cow<'a, str> {
    let line = before.rfind('\n').map_or(0, |i| i + 1);
    let near = |text: &str| text.contains(":\\");
    // "E:" can have been the last word so far.
    if !near(more) && !near(&before[line..]) && !(before.ends_with(':') && more.starts_with('\\')) {
        return Cow::Borrowed(more);
    }
    State::after(before).push(more)
}
/// What has been read of a page so far, as far as paths need it.
#[derive(Default)]
pub(crate) struct State {
    /// Inside of a block of code, and of code in a sentence.
    block: bool,
    code: bool,
    /// Ticks in a row, and whether the line has something else already.
    ticks: usize,
    full: bool,
    /// The last two letters, to see a drive, and what stood before them.
    last: [char; 3],
    path: bool,
    /// The last letter is a stroke that nothing has escaped.
    stroke: bool,
}
impl State {
    pub(crate) fn after(text: &str) -> Self {
        let mut state = Self::default();
        for c in text.chars() {
            state.next(c);
        }
        state
    }

    /// Carry fence and escape state across network chunks. A new string
    /// is needed only when a backslash actually needs doubling.
    pub(crate) fn push<'a>(&mut self, more: &'a str) -> Cow<'a, str> {
        let mut output = String::new();
        let mut start = 0;
        for (at, c) in more.char_indices() {
            if self.next(c) {
                output.push_str(&more[start..at]);
                output.push('\\');
                start = at;
            }
        }
        if output.is_empty() {
            return Cow::Borrowed(more);
        }
        output.push_str(&more[start..]);
        Cow::Owned(output)
    }
    /// Whether Markdown would take the stroke in front of `c` away.
    fn next(&mut self, c: char) -> bool {
        if c == '`' {
            self.ticks += 1
        } else {
            let fence = self.ticks >= 3 && !self.full;
            if fence {
                self.block = !self.block
            } else if self.ticks > 0 && !self.block {
                self.code = !self.code
            }
            self.ticks = 0;
            self.full = c != '\n' && (self.full || c != ' ')
        }
        if c == '\n' {
            (self.path, self.stroke, self.code) = (false, false, false);
        } else if forbidden(c) {
            self.path = false
        }
        let [first, letter, colon] = self.last;
        let starts = c == '\\' && colon == ':' && letter.is_ascii_alphabetic();
        let takes = self.path && self.stroke && c.is_ascii_punctuation() && c != '\\';
        self.path |= starts && !first.is_alphanumeric() && !self.block && !self.code;
        self.stroke = c == '\\' && !self.stroke;
        self.last = [letter, colon, c];
        takes && !self.block && !self.code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<&str> {
        within(text).into_iter().map(|r| &text[r]).collect()
    }
    #[test]
    fn a_path_in_a_sentence_is_found_with_its_blanks() {
        let long = r"E:\11 EKIM C BACKUP\ZENSTATION\.scratch\hydra-2026-12-22\rapor-h3.md";
        for (text, paths) in [
            (format!("Rapor: {long}"), vec![long]),
            (format!("Rapor {long}. Bitti."), vec![long]),
            (
                format!("({long}) ve {long}:12"),
                vec![long, &format!("{long}:12")],
            ),
            (
                r"C:\a.b c\d.md dosyası, D:\e\f.png".into(),
                vec![r"C:\a.b c\d.md", r"D:\e\f.png"],
            ),
            (
                "Klasör: C:/iş/yeni proje/çıktı klasöründe".into(),
                vec!["C:/iş/yeni proje/çıktı"],
            ),
            (
                r"C:\proje\belgeler, sonra".into(),
                vec![r"C:\proje\belgeler"],
            ),
            (
                "Yol /Users/ali/iş/a.rs:4 ve ~/not.md.".into(),
                vec!["/Users/ali/iş/a.rs:4", "~/not.md"],
            ),
        ] {
            assert_eq!(all(&text), paths, "{text}");
        }
        for text in [
            "https://ornek.dev/a/b.html",
            "src/a.rs ve ve/veya",
            r"\\sunucu\pay\a.md",
            "//sunucu/pay/a.md",
            "Saat 10:30/11:30",
            "1/2.5 oranı",
            "/etc klasörü",
            "file:///C:/a.md",
            "C: sürücüsü",
            "/x.md",
        ] {
            assert_eq!(all(text), Vec::<&str>::new(), "{text}");
        }
    }
    #[test]
    fn path_candidates_preserve_unicode_boundaries_and_never_overlap() {
        let text =
            r":🙂: Ş:\a Ö:C:\no.rs C:\test\one.rs:4:2 ~/a.rs 🙂/tmp/ş.rs https://example.com/a.rs";
        assert_eq!(all(text), [r"C:\test\one.rs:4:2", "~/a.rs", "/tmp/ş.rs"]);
    }

    #[test]
    fn code_is_a_path_only_as_a_whole() {
        for code in [
            r"E:\11 EKIM C BACKUP",
            r"E:\11 EKIM C BACKUP\rapor.md:3",
            r"C:\Users\ali",
            "/home/ali/a.py",
            "~/a.md",
        ] {
            assert!(is_one(code), "{code}");
        }
        for code in [
            r"C:\araç\python.exe a.py",
            r"C:\araç\git -v",
            "/usr/bin/python3 /a/b.py",
            "C:",
            r"C:\",
            "a.py",
            "a: b",
        ] {
            assert!(!is_one(code), "{code}");
        }
    }
    /// The words of a page that came in these pieces.
    fn read(parts: &[&str]) -> String {
        use iced::widget::markdown::{Content, Item};
        let (mut page, mut raw) = (Content::new(), String::new());
        for part in parts {
            page.push_str(&kept(&raw, part));
            raw.push_str(part)
        }
        let mut words = String::new();
        for item in page.items() {
            match item {
                Item::Paragraph(text) => {
                    let spans = text.spans(iced::widget::markdown::Style::from(iced::Theme::Dark));
                    words.extend(spans.iter().map(|s| &*s.text))
                }
                Item::CodeBlock { code, .. } => words.push_str(code),
                _ => {}
            }
        }
        words
    }
    #[test]
    fn chunks_match_a_single_pass_at_every_utf8_boundary() {
        let input =
            "Dosya C:\\iş\\.foo\\_bar ve `D:\\test\\_x`\n```\nD:\\test\\.x\n```\nE:\\src\\(a)\\*x";
        let expected = kept("", input);
        let mut state = State::default();
        let mut out = String::new();
        for (i, c) in input.char_indices() {
            let chunk = &input[i..i + c.len_utf8()];
            out.push_str(&state.push(chunk));
            let mut resumed = State::after(&input[..i]);
            assert_eq!(resumed.push(&input[i..]), kept(&input[..i], &input[i..]));
        }
        assert_eq!(out, expected);
    }
    #[test]
    fn markdown_takes_no_stroke_of_a_path_away() {
        let path = r"E:\a b\.scratch\_x\(1)\c.md";
        assert_eq!(read(&[&format!("Rapor: {path}")]), format!("Rapor: {path}"));
        // However the answer comes in.
        for cut in 1..path.len() {
            let (a, b) = path.split_at(cut);
            assert_eq!(
                read(&["Rapor: ", a, b, " bitti"]),
                format!("Rapor: {path} bitti"),
                "{cut}"
            );
        }
        // Already escaped, in code, and where there is no path.
        assert_eq!(read(&[r"D:\\a\\.b"]), r"D:\a\.b");
        assert_eq!(read(&[&format!("`{path}` \\*x")]), format!("{path} *x"));
        assert_eq!(read(&[&format!("```\n{path}\n```\n")]).trim_end(), path);
        assert_eq!(read(&[r"\*yıldız\* \_"]), "*yıldız* _");
        assert_eq!(
            read(&[&format!("```\nkod\n```\n{path}")]),
            format!("kod\n{path}")
        );
    }
}
