//! What a chat has written above its input box. A terminal keeps finished lines
//! the way they were broken, so in a window that was made wider they stay in the
//! old narrow column. The page holds their source, and writes them once more
//! when the window has kept its new width for a moment.
use super::{Lines, Renderer, answer_line, depth::Aside, speaker};
use crate::{paint::*, terminal};
use std::{
    cell::RefCell,
    io::{self, Write},
    time::{Duration, Instant},
};

/// As many lines as Windows Terminal itself keeps.
const ROWS: usize = 9_000;
const SETTLED: Duration = Duration::from_millis(200);

pub(super) enum Part {
    User(String),
    /// The line that names the assistant.
    Label(String),
    /// An answer, line by line as the assistant wrote it.
    Answer(Vec<String>),
    /// A thought or a step between the words of an answer.
    Aside(Aside),
    /// Finished lines, each cut at the edge.
    Rows(Vec<String>),
    /// Plain text, which the terminal breaks by itself.
    Text(String),
}

#[derive(Default)]
struct Page {
    parts: Vec<Part>,
    /// The width at which the parts stand on the screen.
    width: usize,
    /// Their beginning has left the screen, or it is not known where it stands.
    lost: bool,
    seen: (usize, usize),
    since: Option<Instant>,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// The rows of one part, with the room above it. `open` is an answer that goes on. One with
/// more than `most` rows may end there.
fn rows(part: &Part, w: usize, open: bool, most: usize) -> (Vec<String>, Renderer) {
    let mut md = Renderer::default();
    let mut out = Vec::new();
    match part {
        Part::User(text) => {
            out.extend([String::new(), String::new(), speaker(" SEN ", SEN, "", w)]);
            out.push(String::new());
            let w = w.saturating_sub(3);
            for paragraph in safe(text).replace('\t', "    ").split('\n') {
                let mut lines = Lines::new(w);
                lines.add(BODY, paragraph);
                out.extend(lines.finish().iter().map(|line| {
                    let text = style(USER, format!(" {} ", pad(line, w)));
                    format!("{}{text}", style(MINT, "┃"))
                }))
            }
        }
        Part::Label(name) => {
            out.extend([
                String::new(),
                String::new(),
                speaker(" HUDDLEMUX ", BOT, name, w),
            ]);
            out.push(String::new())
        }
        Part::Answer(lines) => {
            for line in lines {
                if out.len() > most {
                    break;
                }
                out.extend(md.line(line, w).iter().map(|s| answer_line(s)))
            }
            if !open {
                out.extend(md.end(w).iter().map(|s| answer_line(s)))
            }
        }
        Part::Aside(aside) => out.extend(aside.rows(w).iter().map(|s| answer_line(s))),
        Part::Rows(lines) => out.extend(lines.iter().cloned()),
        Part::Text(text) => return (text.split('\n').map(String::from).collect(), md),
    }
    (out.iter().map(|line| clip(line, w)).collect(), md)
}

/// A part that nothing follows.
#[cfg(test)]
pub(super) fn shown(part: &Part, w: usize) -> Vec<String> {
    rows(part, w, false, usize::MAX).0
}

impl Page {
    /// The last lines of the conversation at a width, and where its answer stands.
    fn lines(&self, w: usize, most: usize) -> (Vec<String>, Renderer) {
        let mut blocks = Vec::new();
        let mut count = 0;
        let mut open = Renderer::default();
        for (i, part) in self.parts.iter().enumerate().rev() {
            if count >= most {
                break;
            }
            let last = i + 1 == self.parts.len() && matches!(part, Part::Answer(_));
            let (lines, md) = rows(part, w, last, usize::MAX);
            if last {
                open = md
            }
            count += lines.len();
            blocks.push(lines)
        }
        let mut out: Vec<_> = blocks.into_iter().rev().flatten().collect();
        out.drain(..out.len().saturating_sub(most));
        (out, open)
    }
    /// How many rows of the window the parts take, counted only until it is full. A narrower
    /// one has broken the lines once more.
    fn above(&self, (cols, most): (usize, usize)) -> usize {
        let mut count = 0;
        for (i, part) in self.parts.iter().enumerate() {
            let old = rows(part, self.width, i + 1 == self.parts.len(), most).0;
            let old = old.iter().map(|l| width(l).max(1).div_ceil(cols));
            count += old.sum::<usize>();
            if count > most {
                break;
            }
        }
        count
    }
}

/// From here on what is written is kept, for the time of a chat.
pub fn open() {
    PAGE.set(Some(Page {
        width: cols(),
        ..Page::default()
    }))
}
pub(super) fn write(part: Part) {
    crate::paint::write(&rows(&part, cols(), false, usize::MAX).0);
    keep(part)
}
fn keep(part: Part) {
    match &part {
        // The terminal breaks it at every width.
        Part::Text(_) => {}
        Part::Rows(lines) if lines.is_empty() => {}
        _ => laid(cols()),
    }
    PAGE.with_borrow_mut(|page| {
        if let Some(page) = page {
            page.parts.push(part)
        }
    })
}
/// Something was written at this width. While the window is being dragged it is another one
/// than that of the text above, and the rows cannot be counted any more.
pub(super) fn laid(w: usize) {
    PAGE.with_borrow_mut(|page| {
        if let Some(page) = page {
            page.lost |= page.width != w
        }
    })
}
/// So many rows have stood below the text. What did not fit has left the screen, and a
/// smaller box does not bring it back.
pub fn below(rows: usize, size: (usize, usize)) {
    PAGE.with_borrow_mut(|page| {
        if let Some(page) = page
            && !page.lost
        {
            page.lost = page.above(size) + rows.max(1) > size.1
        }
    })
}
pub fn keep_rows(lines: &[String]) {
    keep(Part::Rows(lines.to_vec()))
}
pub fn keep_text(text: &str) {
    keep(Part::Text(text.into()))
}
/// One more line of the answer that is being written.
pub(super) fn answer(line: &str) {
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page else { return };
        match page.parts.last_mut() {
            Some(Part::Answer(lines)) => lines.push(line.into()),
            _ => page.parts.push(Part::Answer(vec![line.into()])),
        }
    })
}

/// It has been written already, and what follows is a new answer.
pub(super) fn aside(aside: Aside) {
    PAGE.with_borrow_mut(|page| {
        if let Some(page) = page {
            page.parts.push(Part::Aside(aside))
        }
    })
}

/// Nobody goes on with the last answer, so what it ends with is complete, such as a table.
pub(super) fn complete() {
    keep_rows(&[])
}

/// Whether the window has another width than the text, and has kept it.
pub fn stale() -> bool {
    let size = terminal::size();
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page else { return false };
        if page.seen != size {
            page.seen = size;
            page.since = Some(Instant::now());
        }
        page.width != cols() && page.since.is_none_or(|t| t.elapsed() >= SETTLED)
    })
}

/// Writes the conversation at the width of the window. `block` is the region
/// below it, which has been drawn at this size. The renderer goes on with the
/// answer that is still being written.
pub(super) fn again(block: &mut Block) -> Option<Renderer> {
    let (w, size) = (cols(), terminal::size());
    let (above, lost, (lines, md)) = PAGE.with_borrow_mut(|page| {
        let page = page.as_mut()?;
        let above = page.above(size);
        page.width = w;
        Some((above, std::mem::take(&mut page.lost), page.lines(w, ROWS)))
    })?;
    if above == 0 {
        return Some(md);
    }
    let up = above + block.top();
    // The box goes on below the cursor, and all of it has to fit.
    let fits = !lost && above + block.end() < size.1;
    let here = fits && terminal::row().is_none_or(|row| up <= row);
    let mut out = String::from("\x1b[?2026h\x1b[?25l\r");
    if here {
        // All of it is on the screen. What stands above it is not ours.
        if up > 0 {
            out.push_str(&format!("\x1b[{up}A"))
        }
        // A plain line can take several rows, and all of them have to be empty. From the
        // first cell of the window tmux would keep what is cleared, so this starts behind it.
        out.push_str(" \x1b[J\r")
    } else {
        // A part has left the screen, and only the whole can be taken back.
        out.push_str("\x1b[H\x1b[2J\x1b[3J")
    }
    for line in &lines {
        out.push_str(line);
        out.push_str("\r\n")
    }
    out.push_str("\x1b[?2026l");
    block.forget();
    let mut stdout = io::stdout().lock();
    let _ = stdout
        .write_all(out.as_bytes())
        .and_then(|_| stdout.flush());
    Some(md)
}
/// The same between two messages.
pub fn fit(block: &mut Block) {
    complete();
    again(block);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(page: &Page, w: usize) -> Vec<String> {
        page.lines(w, ROWS).0
    }
    fn talk() -> Page {
        let words = "uzun bir cümle ".repeat(12);
        Page {
            parts: vec![
                Part::User(words.clone()),
                Part::Label("Claude".into()),
                Part::Answer(vec![words, String::new(), "- madde".into()]),
                Part::Rows(vec!["  ╰  1 araç".into()]),
                Part::Text("düz\nmetin".into()),
            ],
            ..Page::default()
        }
    }
    #[test]
    fn a_wider_window_gets_the_same_words_in_longer_lines() {
        let page = talk();
        let (narrow, wide) = (plain(&page, 40), plain(&page, 120));
        assert!(narrow.len() > wide.len());
        assert!(narrow.iter().all(|l| width(l) <= 40));
        assert!(wide.iter().any(|l| width(l) > 100));
        let words = |rows: &[String]| {
            let text = rows.join(" ").replace(['┃', '│', '─'], " ");
            text.split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(words(&narrow), words(&wide));
    }
    #[test]
    fn a_label_has_room_above_and_below() {
        let rows = plain(&talk(), 60);
        for name in ["SEN", "HUDDLEMUX"] {
            let at = rows.iter().position(|l| l.contains(name)).unwrap();
            assert!(rows[at + 1].is_empty(), "{rows:#?}");
            assert!(rows[at - 1].is_empty() && rows[at - 2].is_empty());
        }
    }
    #[test]
    fn an_answer_that_goes_on_keeps_its_open_table() {
        let mut page = talk();
        page.parts.push(Part::Answer(
            ["| a | b |", "|---|---|", "| 1 | 2 |"]
                .map(String::from)
                .into(),
        ));
        let (rows, mut md) = page.lines(60, ROWS);
        assert!(!rows.join("").contains('┬'));
        assert!(md.end(60).join("").contains('┬'));
        // Nothing follows it any more, and its rows count from now on.
        page.width = 60;
        let before = page.above((61, 100));
        PAGE.set(Some(page));
        complete();
        let page = PAGE.take().unwrap();
        assert!(plain(&page, 60).join("").contains('┬'));
        assert_eq!(page.above((61, 100)), before + 5);
    }
    #[test]
    fn a_place_that_is_not_known_is_remembered() {
        let start = || {
            let page = Page {
                width: 60,
                ..talk()
            };
            let rows = page.above((61, 100));
            PAGE.set(Some(page));
            rows
        };
        let lost = || PAGE.with_borrow(|page| page.as_ref().unwrap().lost);
        let rows = start();
        // The box just fits. A smaller one after a taller one does not bring anything back.
        below(10, (61, rows + 10));
        assert!(!lost());
        below(11, (61, rows + 10));
        below(3, (61, rows + 10));
        assert!(lost());
        // The lines are broken once more in a narrow window.
        start();
        below(1, (31, rows + 1));
        assert!(lost());
        start();
        laid(60);
        keep_text("her genişlikte aynı");
        assert!(!lost());
        laid(70);
        assert!(lost())
    }
    #[test]
    fn only_the_last_lines_are_written_again() {
        let page = talk();
        let all = plain(&page, 60);
        let (last, _) = page.lines(60, 4);
        assert_eq!(last, all[all.len() - 4..]);
    }
}
