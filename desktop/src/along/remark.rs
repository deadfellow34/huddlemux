//! What somebody wrote about lines of a diff. The lines are kept with it: a
//! file goes on changing, and the assistant has to know which ones were meant.
use crate::{
    diff::{Kind, Page},
    git::sheet::fenced,
};
use huddlemux_core::{
    json::{Value, quote},
    model::clean,
};
use std::{fmt::Write as _, ops::Range};

/// So many lines are quoted: the first ones and the last ones of a long part.
const HEAD: usize = 40;
const TAIL: usize = 20;
/// Longest quoted line, in letters.
const WIDE: usize = 400;
/// Longest path, in letters.
const PATH: usize = 1024;

/// A line of a diff as it was then. Without numbers where the diff has none.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Quoted {
    sign: char,
    old: u32,
    new: u32,
    text: String,
}
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Remark {
    pub key: u64,
    pub path: String,
    pub(super) lines: Vec<Quoted>,
    /// Lines that are left out behind the first ones.
    pub(super) skipped: usize,
    pub text: String,
}

/// A line as it is quoted. A very long one says less than its beginning.
fn short(line: &str) -> String {
    match line.char_indices().nth(WIDE) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}
/// Whether a line of a page is the one that was quoted.
fn same(quoted: &Quoted, page: &Page, i: usize) -> bool {
    let removed = page.lines[i].kind == Kind::Removed;
    let code = page.code(i);
    removed == (quoted.sign == '-')
        && (code == quoted.text || code.len() > WIDE && short(code) == quoted.text)
}
impl Quoted {
    fn new(page: &Page, i: usize) -> Self {
        let (line, block) = (page.lines[i], &page.blocks[page.block_at(i)]);
        let number = |n: u32| if block.numbered { n } else { 0 };
        Self {
            sign: match line.kind {
                Kind::Added => '+',
                Kind::Removed => '-',
                Kind::Same | Kind::Either => ' ',
            },
            old: number(line.old),
            new: number(line.new),
            text: short(page.code(i)),
        }
    }
    /// Its number in the file that has it.
    fn number(&self) -> u32 {
        if self.sign == '-' { self.old } else { self.new }
    }
    fn encode(&self) -> String {
        let (sign, text) = (quote(&self.sign.to_string()), quote(&self.text));
        let (old, new) = (self.old, self.new);
        format!(r#"{{"sign":{sign},"old":{old},"new":{new},"text":{text}}}"#)
    }
    fn decode(v: &Value<'_>) -> Option<Self> {
        let number = |key: &str| v[key].number::<u32>();
        Some(Self {
            sign: match v["sign"].text() {
                "+" => '+',
                "-" => '-',
                _ => ' ',
            },
            old: number("old")?,
            new: number("new")?,
            text: short(&line(v["text"].text())),
        })
    }
}
/// One line of a file, whatever a kept text says.
fn line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}
impl Remark {
    /// About some lines of a page, with nothing written yet.
    pub fn new(path: &str, page: &Page, lines: Range<usize>) -> Self {
        let lines = lines.start..lines.end.min(page.lines.len());
        let skipped = lines.len().saturating_sub(HEAD + TAIL);
        let head = if skipped > 0 { HEAD } else { lines.len() };
        let first = lines.start..lines.start + head;
        let rest = first.end + skipped..lines.end;
        Self {
            key: 0,
            // It stands between two marks in the message.
            path: clean(path).replace('`', "'").chars().take(PATH).collect(),
            lines: first.chain(rest).map(|i| Quoted::new(page, i)).collect(),
            skipped,
            text: String::new(),
        }
    }
    /// What somebody says about one line of a file that reads like this.
    pub fn said(path: &str, line: u32, code: &str, text: String) -> Self {
        let quoted = Quoted {
            sign: ' ',
            old: 0,
            new: line,
            text: short(code),
        };
        Self {
            key: 0,
            path: clean(path).replace('`', "'").chars().take(PATH).collect(),
            lines: vec![quoted],
            skipped: 0,
            text,
        }
    }
    /// The number of its first line.
    pub fn line(&self) -> u32 {
        self.lines.first().map_or(0, Quoted::number)
    }
    /// The page has a line with this number, whatever it says.
    pub(super) fn beside(&self, page: &Page) -> bool {
        let line = self.line();
        let mut lines = page.lines.iter();
        lines.any(|own| own.kind != Kind::Removed && own.new == line)
    }
    /// Both are about the same lines.
    pub fn about_same(&self, other: &Self) -> bool {
        self.path == other.path && self.lines == other.lines && self.skipped == other.skipped
    }
    /// It is about no line at all.
    pub fn is_void(&self) -> bool {
        self.lines.is_empty()
    }
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// The lines stand there no more, only in the old file.
    fn gone(&self) -> bool {
        self.lines.iter().all(|line| line.sign == '-')
    }
    /// "12" or "12-14", in the file that has these lines.
    pub fn numbers(&self) -> Option<String> {
        let gone = self.gone();
        let own = self.lines.iter().filter(|line| gone || line.sign != '-');
        let numbers = own.map(Quoted::number).filter(|&n| n > 0);
        let (first, last) = (numbers.clone().min()?, numbers.max()?);
        Some(match first == last {
            true => first.to_string(),
            false => format!("{first}-{last}"),
        })
    }
    /// What it is about, in words for the window.
    pub fn about(&self) -> String {
        let gone = if self.gone() {
            "Silinen satır"
        } else {
            "Satır"
        };
        match self.numbers() {
            Some(numbers) => format!("{gone} {}", numbers.replace('-', "–")),
            None => format!("{} satır", self.count()),
        }
    }
    fn count(&self) -> usize {
        self.lines.len() + self.skipped
    }
    /// The first line that says something.
    pub fn code(&self) -> &str {
        let mut lines = self.lines.iter().map(|line| line.text.trim());
        lines.find(|line| !line.is_empty()).unwrap_or_default()
    }
    /// Where the lines stand in a page now. None if they are not there, or if
    /// nobody can tell which ones they are: a note at a wrong line misleads.
    pub fn place(&self, page: &Page) -> Option<Range<usize>> {
        let first = self.lines.first()?;
        let last = page.lines.len().checked_sub(self.count())?;
        let shift = |i: usize| if i < HEAD { 0 } else { self.skipped };
        let whole = |from: usize| {
            let mut lines = self.lines.iter().enumerate();
            lines.all(|(i, line)| same(line, page, from + i + shift(i)))
        };
        // Who does not know the old file knows the number in the new one.
        let known = |i: usize| {
            let own = page.lines[i];
            own.new == first.new && (own.old == first.old || first.old == 0)
        };
        let (mut places, mut other) = ((0..=last).filter(|&i| whole(i)), None);
        let first = places.next()?;
        if known(first) {
            return Some(first..first + self.count());
        }
        for place in places {
            if known(place) {
                return Some(place..place + self.count());
            }
            other = Some(place)
        }
        other.is_none().then(|| first..first + self.count())
    }
    /// As the assistant reads it: where, which lines, and what about them.
    pub fn spoken(&self) -> String {
        let mut lines = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            if i == HEAD && self.skipped > 0 {
                let _ = writeln!(lines, " … {} satır …", self.skipped);
            }
            let _ = writeln!(lines, "{}{}", line.sign, line.text);
        }
        let place = match self.numbers() {
            Some(numbers) => format!("`{}:{numbers}`", self.path),
            None => format!("`{}`", self.path),
        };
        let gone = if self.gone() { " (silinen satır)" } else { "" };
        let text = self.text.trim();
        format!("{place}{gone}\n{}\n{text}", fenced("diff", &lines))
    }
    pub fn encode(&self) -> String {
        let lines: Vec<_> = self.lines.iter().map(Quoted::encode).collect();
        format!(
            r#"{{"path":{},"lines":[{}],"skipped":{},"text":{}}}"#,
            quote(&self.path),
            lines.join(","),
            self.skipped,
            quote(&self.text)
        )
    }
    /// None when it says nothing about anything.
    pub fn decode(v: &Value<'_>) -> Option<Self> {
        let lines = v["lines"].items().iter().take(HEAD + TAIL);
        let lines: Vec<_> = lines.filter_map(Quoted::decode).collect();
        let whole = lines.len() == HEAD + TAIL;
        let skipped = v["skipped"]
            .number::<usize>()
            .filter(|_| whole)
            .unwrap_or(0);
        let path = clean(v["path"].text()).replace('`', "'");
        let remark = Self {
            key: 0,
            path: path.chars().take(PATH).collect(),
            lines,
            skipped: Some(skipped).filter(|&n| n < 1 << 24)?,
            text: v["text"].text().to_owned(),
        };
        let sound = !remark.path.is_empty() && !remark.lines.is_empty();
        let sound = sound && remark.text.len() <= crate::composer::MOST;
        (sound && !remark.is_blank()).then_some(remark)
    }
}
