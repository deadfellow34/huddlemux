//! Opens the unchanged lines that a patch leaves out before a block. They come from the
//! file as it is now, and only if it still says what the patch does.
use super::{
    page::Kept,
    patch::{File, Hunk, Kind, Run, code},
};
use crate::{
    app::Msg,
    layer::focusable,
    theme::{Ink, control},
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{button, container},
};

/// So many lines come at once.
const STEP: u32 = 40;
/// A few more than that come together.
const REST: u32 = 20;

/// How many of the hidden lines the next press opens.
pub fn step(hidden: u32) -> u32 {
    if hidden <= STEP + REST { hidden } else { STEP }
}
impl Hunk {
    /// The lines of it that the new file has are those of `all`.
    fn fits(&self, all: &[&str]) -> bool {
        self.runs
            .iter()
            .filter(|r| r.kind != Kind::Removed)
            .all(|run| {
                let first = run.new.saturating_sub(1) as usize;
                let there = all.get(first..first.saturating_add(run.lines as usize));
                there.is_some_and(|there| {
                    run.text.split('\n').eq(there.iter().map(|line| code(line)))
                })
            })
    }
}
impl File {
    /// Names a block for as long as its first change stands where it is.
    pub fn anchor(&self, block: usize) -> Option<u32> {
        let hunk = self.hunks.get(block)?;
        let run = hunk.runs.iter().find(|r| r.kind != Kind::Same)?;
        Some(run.new)
    }
    /// Shows this many of the lines that are left out before the blocks with these
    /// anchors. `text` is the new file. False when it is not the one of the patch.
    pub fn widen(&mut self, wider: &[(u32, u32)], text: &str) -> bool {
        let all: Vec<_> = text.lines().collect();
        if !self
            .hunks
            .iter()
            .all(|hunk| hunk.numbered && hunk.fits(&all))
        {
            return false;
        }
        for block in 0..self.hunks.len() {
            let own = self.anchor(block);
            let wanted = wider.iter().find(|(anchor, _)| Some(*anchor) == own);
            let lines = wanted.map_or(0, |(_, lines)| *lines);
            let lines = lines.min(self.hidden(block).unwrap_or(0));
            let hunk = &mut self.hunks[block];
            let Some([old, new]) = hunk.reach().filter(|_| lines > 0) else {
                continue;
            };
            let (old, new) = (old.start - lines, new.start - lines);
            let there = &all[new as usize - 1..(new + lines) as usize - 1];
            let text: Vec<_> = there.iter().map(|line| code(line)).collect();
            hunk.runs.insert(
                0,
                Run {
                    kind: Kind::Same,
                    old,
                    new,
                    text: text.join("\n"),
                    lines,
                },
            );
            // The function that it names may begin in these lines.
            hunk.place.clear()
        }
        self.page = Kept::default();
        true
    }
}
/// The button for them, in the bar over the block.
pub(super) fn button_for<'a>(hidden: u32, msg: Msg, c: Ink) -> El<'a> {
    let words = match step(hidden) {
        all if all == hidden => format!("{hidden} satır göster"),
        _ => format!("{hidden} satırın {STEP}’ını göster"),
    };
    let face = button(container(small(words, c.muted)).center_y(Fill))
        .height(Fill)
        .padding([0, 7])
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    container(focusable(face.into(), msg))
        .align_y(Center)
        .into()
}

#[cfg(test)]
mod tests {
    use super::super::patch::read;
    use super::*;

    /// A file of a hundred lines in which two were changed, and its patch.
    fn sample() -> (File, String) {
        let line = |i: u32| match i {
            10 => "yeni on\r\n".to_owned(),
            90 => "yeni doksan\nbir fazla\n".to_owned(),
            i => format!("\tsatır {i}\n"),
        };
        let text: String = (1..=100).map(line).collect();
        let around = |from: u32, to: u32| -> String {
            (from..to).map(|i| format!(" \tsatır {i}\n")).collect()
        };
        let patch = format!(
            "--- a/a.rs\n+++ b/a.rs\n@@ -7,7 +7,7 @@ fn a()\n{}-on\n+yeni on\n{}@@ -87,7 +87,8 @@ fn b()\n{}-doksan\n+yeni doksan\n+bir fazla\n{}",
            around(7, 10),
            around(11, 14),
            around(87, 90),
            around(91, 94),
        );
        (read(&patch).0.remove(0), text)
    }

    #[test]
    fn the_lines_before_a_block_come_in_steps() {
        let (mut file, text) = sample();
        assert_eq!([file.hidden(0), file.hidden(1)], [Some(6), Some(73)]);
        let anchor = file.anchor(1).unwrap();
        assert!(file.widen(&[(anchor, step(73))], &text));
        assert_eq!([file.hidden(0), file.hidden(1)], [Some(6), Some(33)]);
        let run = &file.hunks[1].runs[0];
        assert_eq!((run.old, run.new, run.lines), (47, 47, 40));
        assert!(run.text.starts_with("\tsatır 47\n") && run.text.ends_with("\tsatır 86"));
        assert_eq!(
            (&*file.hunks[1].place, &*file.hunks[0].place),
            ("", "fn a()")
        );
        // The name of the block is the same, so the rest follows.
        assert_eq!(file.anchor(1), Some(anchor));
        let (mut file, _) = sample();
        assert!(file.widen(
            &[(anchor, 40 + step(33)), (file.anchor(0).unwrap(), 6)],
            &text
        ));
        assert_eq!([file.hidden(0), file.hidden(1)], [Some(0), Some(0)]);
        assert_eq!(
            file.hunks.len(),
            2,
            "blocks keep their numbers for taking one back"
        );
        assert_eq!(file.hunks[0].runs[0].new, 1);
    }
    #[test]
    fn another_file_than_that_of_the_patch_opens_nothing() {
        let (mut file, text) = sample();
        let before = file.clone();
        for other in [
            text.replace("bir fazla\n", ""),
            text.replace("satır 88", "x"),
            String::new(),
        ] {
            assert!(!file.widen(&[(90, 40)], &other));
            assert_eq!(file, before)
        }
        // What nobody asked for stays closed.
        assert!(file.widen(&[(55, 40)], &text) && file == before);
    }
}
