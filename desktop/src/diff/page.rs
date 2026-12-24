//! What is drawn of a file: its lines as one text, the colours of their
//! language and the words that changed. All of it is made once.
use super::{
    halves::Halves,
    language::language,
    letters,
    patch::{File, Kind},
    torn::{Part, Side},
    words,
};
use crate::paint::{self, Role};
use std::{
    fmt,
    ops::Range,
    sync::{Arc, Mutex, OnceLock, PoisonError, Weak},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    /// Its numbers in the old and in the new file.
    pub old: u32,
    pub new: u32,
    /// Where it begins in the text.
    pub from: usize,
    /// It only keeps the place beside a line that the other version does not have.
    pub gap: bool,
}
/// Which line numbers a page has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbers {
    Both,
    Old,
    New,
}
/// What stands over the lines of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    /// How much is left out, and what can be done with the block.
    Plain,
    /// The name of one version of a conflict, and what can be done with it.
    Version,
    /// Only the end of a conflict.
    End,
}
impl Bar {
    fn of(part: Option<Part>) -> Self {
        let own = part.filter(|part| part.begins);
        match own.map(|part| part.side) {
            Some(Side::Here | Side::There) => Self::Version,
            Some(Side::After) => Self::End,
            Some(Side::Before) | None => Self::Plain,
        }
    }
}
pub struct Block {
    pub lines: Range<usize>,
    /// The line numbers are those of the files.
    pub numbered: bool,
    pub bar: Bar,
    /// The block with the other version of a conflict.
    other: Option<usize>,
    paint: OnceLock<Paint>,
}
impl Block {
    /// One like this over other lines.
    pub(super) fn over(&self, lines: Range<usize>) -> Self {
        Self {
            lines,
            numbered: self.numbered,
            bar: self.bar,
            other: self.other,
            paint: OnceLock::new(),
        }
    }
}
/// Parts of the text, in order.
#[derive(Default)]
pub struct Paint {
    roles: Vec<(Range<usize>, Role)>,
    changed: Vec<Range<usize>>,
}
pub struct Page {
    /// Every line, with a line break between two of them and nothing else.
    pub text: String,
    pub lines: Vec<Line>,
    pub blocks: Vec<Block>,
    pub numbers: Numbers,
    /// The page that this is one half of, and which of its lines stand here.
    pub(super) source: Option<(Arc<Page>, Vec<Option<usize>>)>,
    /// The other half.
    pub(super) mate: Option<Weak<Page>>,
    language: Option<&'static str>,
    widths: OnceLock<Vec<f32>>,
}
/// Two pages that show the same are the same, whichever is painted already.
impl PartialEq for Page {
    fn eq(&self, other: &Self) -> bool {
        let block = |b: &Block| (b.lines.clone(), b.numbered, b.bar, b.other);
        self.language == other.language
            && self.numbers == other.numbers
            && match (&self.mate, &other.mate) {
                (None, None) => true,
                // Its lines need as much room as those beside them.
                _ => match (self.mate(), other.mate()) {
                    (Some(one), Some(two)) => one.text == two.text,
                    _ => false,
                },
            }
            && self.lines == other.lines
            && self
                .blocks
                .iter()
                .map(block)
                .eq(other.blocks.iter().map(block))
            && self.text == other.text
    }
}

impl Page {
    pub(super) fn bare(numbers: Numbers) -> Self {
        Self {
            text: String::new(),
            lines: Vec::new(),
            blocks: Vec::new(),
            numbers,
            source: None,
            mate: None,
            language: None,
            widths: OnceLock::new(),
        }
    }
    fn new(file: &File, language: Option<&'static str>) -> Self {
        let numbers = if file.still {
            Numbers::New
        } else {
            Numbers::Both
        };
        let mut page = Self {
            lines: Vec::with_capacity(file.lines() as usize),
            blocks: Vec::with_capacity(file.hunks.len()),
            language,
            ..Self::bare(numbers)
        };
        for (i, hunk) in file.hunks.iter().enumerate() {
            let from = page.lines.len();
            for run in &hunk.runs {
                for (i, line) in run.text.split('\n').enumerate() {
                    page.push(run.kind, (run.old, run.new), i as u32, line)
                }
            }
            page.blocks.push(Block {
                lines: from..page.lines.len(),
                numbered: hunk.numbered,
                bar: Bar::of(hunk.part),
                other: file.other(i),
                paint: OnceLock::new(),
            })
        }
        page
    }
    fn push(&mut self, kind: Kind, (old, new): (u32, u32), i: u32, line: &str) {
        if !self.lines.is_empty() {
            self.text.push('\n')
        }
        let on = |first: u32, other: Kind| first.saturating_add(if kind == other { 0 } else { i });
        self.lines.push(Line {
            kind,
            old: on(old, Kind::Added),
            new: on(new, Kind::Removed),
            from: self.text.len(),
            gap: false,
        });
        self.text.push_str(line)
    }
    /// Adds a line as another page has it.
    pub(super) fn put(&mut self, line: Line, code: &str) {
        if !self.lines.is_empty() {
            self.text.push('\n')
        }
        let from = self.text.len();
        self.lines.push(Line { from, ..line });
        self.text.push_str(code)
    }
    pub(super) fn mate(&self) -> Option<Arc<Page>> {
        self.mate.as_ref()?.upgrade()
    }
    /// A part of the text without the lines that only keep a place.
    pub fn taken(&self, part: Range<usize>) -> String {
        if !self.lines.iter().any(|line| line.gap) {
            return self.text[part].to_owned();
        }
        let lines = self.line_at(part.start)..=self.line_at(part.end);
        let code = lines.filter(|&i| !self.lines[i].gap).map(|i| {
            let line = self.line(i);
            &self.text[line.start.max(part.start)..line.end.min(part.end)]
        });
        code.collect::<Vec<_>>().join("\n")
    }
    /// The place of a line in the text, without its line break.
    pub fn line(&self, i: usize) -> Range<usize> {
        let next = self.lines.get(i + 1);
        self.lines[i].from..next.map_or(self.text.len(), |next| next.from - 1)
    }
    pub fn code(&self, i: usize) -> &str {
        &self.text[self.line(i)]
    }
    /// The line around a place of the text.
    pub fn line_at(&self, at: usize) -> usize {
        let after = self.lines.partition_point(|line| line.from <= at);
        after.saturating_sub(1)
    }
    pub fn block_at(&self, line: usize) -> usize {
        self.blocks.partition_point(|b| b.lines.end <= line)
    }
    pub fn numbered(&self) -> bool {
        self.blocks.iter().any(|b| b.numbered)
    }
    /// Some lines were in the old file, and some are in the new one. A file that
    /// came or went as a whole has only one side.
    pub fn both(&self) -> bool {
        let old = |line: &Line| matches!(line.kind, Kind::Same | Kind::Removed);
        self.numbers == Numbers::Both
            && self.lines.iter().any(old)
            && self.lines.iter().any(|line| line.kind != Kind::Removed)
    }
    /// Digits of the highest line number.
    pub fn digits(&self) -> u32 {
        // Both halves have columns of one width.
        if let Some((page, _)) = &self.source {
            return page.digits();
        }
        let last = self.blocks.iter().filter(|b| b.numbered);
        let last = last.filter_map(|b| self.lines.get(b.lines.end.checked_sub(1)?));
        let most = last.map(|line| line.old.max(line.new)).max();
        most.and_then(u32::checked_ilog10).unwrap_or(0) + 1
    }
    /// How wide a line is when it is drawn.
    pub fn width(&self, i: usize) -> f32 {
        let all = || (0..self.lines.len()).map(|i| letters::span(self.code(i)));
        self.widths.get_or_init(|| all().collect())[i]
    }

    fn paint(&self, at: usize) -> &Paint {
        let block = &self.blocks[at];
        block.paint.get_or_init(|| match &self.source {
            Some((page, lines)) => Paint::half(self, (page, lines), at),
            None => Paint::new(self, block),
        })
    }
    /// Does the work for the first lines now.
    pub fn prepare(&self, lines: usize) {
        for i in 0..self.blocks.len() {
            if self.blocks[i].lines.start < lines {
                self.paint(i);
            }
        }
        if !self.lines.is_empty() {
            self.width(0);
        }
    }
    /// The coloured parts that reach into a part of a block.
    pub fn roles(&self, block: usize, part: &Range<usize>) -> &[(Range<usize>, Role)] {
        reaching(&self.paint(block).roles, part, |(at, _)| at)
    }
    /// The changed words that reach into a part of a block.
    pub fn changed(&self, block: usize, part: &Range<usize>) -> &[Range<usize>] {
        reaching(&self.paint(block).changed, part, |at| at)
    }
}
fn reaching<'a, T>(all: &'a [T], part: &Range<usize>, at: impl Fn(&T) -> &Range<usize>) -> &'a [T] {
    let from = all.partition_point(|x| at(x).end <= part.start);
    let to = all.partition_point(|x| at(x).start < part.end);
    &all[from..to.max(from)]
}

impl Paint {
    /// A half has the colours of the whole page: alone it does not know what changed.
    fn half(page: &Page, (whole, lines): (&Page, &[Option<usize>]), block: usize) -> Self {
        let mut paint = Self::default();
        for i in page.blocks[block].lines.clone() {
            let Some(from) = lines[i] else {
                continue;
            };
            let (own, there) = (page.lines[i].from, whole.line(from));
            let here = |at: &Range<usize>| {
                let (start, end) = (at.start.max(there.start), at.end.min(there.end));
                own + start - there.start..own + end - there.start
            };
            let roles = whole.roles(block, &there).iter();
            paint
                .roles
                .extend(roles.map(|(at, role)| (here(at), *role)));
            let changed = whole.changed(block, &there).iter();
            paint.changed.extend(changed.map(here))
        }
        paint
    }
    fn new(page: &Page, block: &Block) -> Self {
        let mut paint = Self::default();
        for side in [Kind::Removed, Kind::Added] {
            paint.side(page, block.lines.clone(), side)
        }
        paint.roles.sort_by_key(|(at, _)| at.start);
        match block.other {
            Some(other) => paint.versions(page, &block.lines, &page.blocks[other].lines),
            None => paint.words(page, block.lines.clone()),
        }
        paint.changed.sort_by_key(|at| at.start);
        paint
    }
    /// Colours the old or the new lines as a text of their own: together they
    /// would open comments and texts that the file never had. Unchanged lines
    /// are part of both and take the colours of the new one.
    fn side(&mut self, page: &Page, lines: Range<usize>, side: Kind) {
        // A version of a conflict is what the file has now.
        let kind = |i: usize| match page.lines[i].kind {
            Kind::Either => Kind::Added,
            kind => kind,
        };
        let own = |kind: Kind| kind == side || side == Kind::Added && kind == Kind::Same;
        if !lines.clone().any(|i| own(kind(i))) {
            return;
        }
        let mut text = String::new();
        let mut parts = Vec::new();
        for i in lines.filter(|&i| kind(i) == side || kind(i) == Kind::Same) {
            let from = text.len();
            text.push_str(page.code(i));
            parts.push((i, from..text.len()));
            text.push('\n')
        }
        let (head, role) = paint::begun(&text, page.language).unwrap_or((0, Role::Plain));
        let Some(rest) = paint::scan(&text[head..], page.language) else {
            return;
        };
        let rest = rest.into_iter();
        let rest = rest.map(|(at, role)| (at.start + head..at.end + head, role));
        for (at, role) in std::iter::once((0..head, role)).chain(rest) {
            if role == Role::Plain {
                continue;
            }
            for (i, line) in reaching(&parts, &at, |(_, line)| line) {
                let (from, to) = (at.start.max(line.start), at.end.min(line.end));
                if from < to && own(kind(*i)) {
                    let start = page.lines[*i].from;
                    let here = start + from - line.start..start + to - line.start;
                    self.roles.push((here, role))
                }
            }
        }
    }
    /// Compares the two versions of a conflict, and keeps what this one has
    /// of its own.
    fn versions(&mut self, page: &Page, own: &Range<usize>, other: &Range<usize>) {
        let mut work = words::WORK;
        let code = |lines: &Range<usize>| -> Vec<&str> {
            let lines = lines.clone();
            lines.map(|i| page.code(i)).collect()
        };
        let parts = words::changed(&code(own), &code(other), &mut work).0;
        for (i, parts) in own.clone().zip(parts) {
            let from = page.lines[i].from;
            let parts = parts.into_iter();
            self.changed
                .extend(parts.map(|part| from + part.start..from + part.end))
        }
    }
    /// Compares old and new lines that no unchanged one keeps apart.
    fn words(&mut self, page: &Page, lines: Range<usize>) {
        let mut work = words::WORK;
        let all: Vec<usize> = lines.collect();
        for change in all.split(|&i| page.lines[i].kind == Kind::Same) {
            let side = |side: Kind| -> Vec<usize> {
                let own = change.iter().filter(|&&i| page.lines[i].kind == side);
                own.copied().collect()
            };
            let (gone, come) = (side(Kind::Removed), side(Kind::Added));
            let code =
                |lines: &[usize]| -> Vec<&str> { lines.iter().map(|&i| page.code(i)).collect() };
            let (a, b) = words::changed(&code(&gone), &code(&come), &mut work);
            for (i, parts) in gone.iter().zip(a).chain(come.iter().zip(b)) {
                let from = page.lines[*i].from;
                let parts = parts.into_iter();
                self.changed
                    .extend(parts.map(|part| from + part.start..from + part.end))
            }
        }
    }
}

/// The page of a file. It is made when somebody draws it, because the path
/// can change until then, and copies of the file share it.
#[derive(Clone, Default)]
pub struct Kept(
    Arc<Mutex<Option<Arc<Page>>>>,
    Arc<Mutex<Option<Arc<Halves>>>>,
);
impl Kept {
    /// The same in two columns.
    pub fn halves(&self, page: &Arc<Page>) -> Arc<Halves> {
        let mut kept = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(halves) = kept.as_ref().filter(|halves| halves.of(page)) {
            return halves.clone();
        }
        kept.insert(Arc::new(Halves::new(page))).clone()
    }
    pub fn page(&self, file: &File) -> Arc<Page> {
        let language = language(&file.path);
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let fits = |page: &&Arc<Page>| {
            page.language == language
                && page.blocks.len() == file.hunks.len()
                && page.lines.len() == file.lines() as usize
        };
        if let Some(page) = kept.as_ref().filter(fits) {
            return page.clone();
        }
        kept.insert(Arc::new(Page::new(file, language))).clone()
    }
}
/// It says nothing about a file that its lines do not say.
impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Kept")
    }
}

#[cfg(test)]
mod tests {
    use super::super::patch::read;
    use super::*;

    fn page(patch: &str) -> Arc<Page> {
        read(patch).0[0].page()
    }
    /// The coloured parts of a line with their roles.
    fn colours(page: &Page, i: usize) -> Vec<(&str, Role)> {
        let line = page.line(i);
        let roles = page.roles(page.block_at(i), &line);
        let part = |at: &Range<usize>| at.start.max(line.start)..at.end.min(line.end);
        roles
            .iter()
            .map(|(at, role)| (&page.text[part(at)], *role))
            .collect()
    }
    fn changed(page: &Page, i: usize) -> Vec<&str> {
        let parts = page.changed(page.block_at(i), &page.line(i));
        parts.iter().map(|at| &page.text[at.clone()]).collect()
    }

    #[test]
    fn the_lines_of_all_blocks_are_one_text() {
        let page = page(
            "--- a/a.md\n+++ b/a.md\n@@ -9,2 +9,3 @@\n bir\n-iki\n+iki buçuk\n+\n@@ -4000 +4001 @@\n-x\n+\ty\n",
        );
        assert_eq!(page.text, "bir\niki\niki buçuk\n\nx\n\ty");
        let numbers: Vec<_> = page.lines.iter().map(|l| (l.old, l.new)).collect();
        assert_eq!(
            numbers,
            [
                (9, 9),
                (10, 10),
                (11, 10),
                (11, 11),
                (4000, 4001),
                (4001, 4001)
            ]
        );
        assert_eq!((page.blocks.len(), page.digits()), (2, 4));
        assert_eq!((page.code(3), page.code(5)), ("", "\ty"));
        assert_eq!((page.block_at(3), page.block_at(4)), (0, 1));
        for (i, line) in page.lines.iter().enumerate() {
            assert_eq!(page.line_at(line.from), i);
        }
    }

    #[test]
    fn each_side_is_coloured_as_a_text_of_its_own() {
        // The old comment is closed on a line that the new file does not have.
        let page = page(
            "--- a/a.rs\n+++ b/a.rs\n@@ -1,4 +1,4 @@\n-/* eski\n-   if */\n+/* yeni */\n+let a = 1;\n if b {}\n-\"iki\n-satır\"\n+c()\n",
        );
        assert_eq!(colours(&page, 0), [("/* eski", Role::Comment)]);
        assert_eq!(colours(&page, 1), [("   if */", Role::Comment)]);
        assert_eq!(colours(&page, 2), [("/* yeni */", Role::Comment)]);
        assert_eq!(
            colours(&page, 3),
            [("let", Role::Word), ("1", Role::Number)]
        );
        assert_eq!(colours(&page, 4), [("if", Role::Word)]);
        assert_eq!(colours(&page, 7), [("c", Role::Name)]);
    }

    #[test]
    fn a_comment_that_was_taken_away_ends_with_the_old_lines() {
        // Read as one text, the code would still be a comment.
        let page = page("--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,2 @@\n-/*\n if b {}\n-*/\n+c()\n");
        assert_eq!(colours(&page, 0), [("/*", Role::Comment)]);
        assert_eq!(colours(&page, 1), [("if", Role::Word)]);
        assert_eq!(colours(&page, 2), [("*/", Role::Comment)]);
        assert_eq!(colours(&page, 3), [("c", Role::Name)]);
    }

    #[test]
    fn a_text_over_several_lines_keeps_its_colour_on_both_sides() {
        let page = page(
            "--- a/a.py\n+++ b/a.py\n@@ -1,4 +1,4 @@\n not = \"\"\"\n-if eski\n+if yeni\n for a\n \"\"\"\n",
        );
        for i in 1..5 {
            assert_eq!(colours(&page, i), [(page.code(i), Role::Text)], "{i}");
        }
        // A block that begins inside such a text.
        let page = super::tests::page(
            "--- a/a.py\n+++ b/a.py\n@@ -8,4 +8,4 @@\n     if yoksa.\n     \"\"\"\n-    return a\n+    return b\n",
        );
        assert_eq!(colours(&page, 0), [("    if yoksa.", Role::Text)]);
        assert_eq!(colours(&page, 3), [("return", Role::Word)]);
    }

    #[test]
    fn an_unknown_language_stays_plain_and_still_shows_changed_words() {
        let page = page("--- a/a.md\n+++ b/a.md\n@@ -1 +1 @@\n-if eski ad\n+if yeni ad\n");
        assert!(colours(&page, 0).is_empty() && colours(&page, 1).is_empty());
        assert_eq!(
            (changed(&page, 0), changed(&page, 1)),
            (vec!["eski"], vec!["yeni"])
        );
    }

    #[test]
    fn unchanged_lines_keep_two_changes_apart() {
        let page = page(
            "--- a/a.md\n+++ b/a.md\n@@ -1,3 +1,3 @@\n-bir eski ad\n ara\n+bir yeni ad\n-son eski ad\n+son yeni ad\n",
        );
        assert!(changed(&page, 0).is_empty() && changed(&page, 2).is_empty());
        assert_eq!(
            (changed(&page, 3), changed(&page, 4)),
            (vec!["eski"], vec!["yeni"])
        );
    }

    #[test]
    fn a_page_is_made_once_and_follows_the_path() {
        let mut file = read("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-if a\n+if b\n")
            .0
            .remove(0);
        let plain = file.page();
        assert!(Arc::ptr_eq(&plain, &file.page()));
        assert!(Arc::ptr_eq(&plain, &file.clone().page()));
        assert!(colours(&plain, 0).is_empty());
        // The name can come after the lines.
        file.path = "src/x.rs".into();
        let painted = file.page();
        assert_eq!(colours(&painted, 0), [("if", Role::Word)]);
        // Nothing of the lines stays when the file lets go of them.
        let weak = Arc::downgrade(&painted);
        drop((plain, painted));
        file.forget("Eski satırlar tutulmuyor.");
        assert!(weak.upgrade().is_none() && file.hunks.is_empty());
    }

    #[test]
    fn a_patch_that_was_cut_is_drawn_up_to_its_end() {
        let whole = "diff --git a/a.py b/a.py\nindex 1..2 100644\n--- a/a.py\n+++ b/a.py\n@@ -4,4 +4,5 @@ class Depo:\n def getir(no):\n-    b = \"\"\"bağlan\n--- eski\n+    with havuz() as ağ:\n+        return ağ\n     return None\n@@ -20 +22 @@\n-x\n+ş\n";
        for end in (0..=whole.len()).filter(|&i| whole.is_char_boundary(i)) {
            for file in read(&whole[..end]).0 {
                let page = file.page();
                page.prepare(9);
                assert_eq!(page.lines.len(), file.lines() as usize);
                for i in 0..page.lines.len() {
                    let _ = (colours(&page, i), changed(&page, i), page.width(i));
                }
            }
        }
    }
}
