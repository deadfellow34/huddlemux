//! A file with a conflict. Git writes both versions into it, between marks.
//! Here each of them gets a block of its own, and the marks are its bar.
use super::patch::{File, Hunk, Kind, Run};
use huddlemux_core::git::tear::mark;

/// What a block of such a file shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The version of HEAD.
    Here,
    /// The one that both come from. Git writes it only when asked to.
    Before,
    There,
    /// What follows when the conflict is over.
    After,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub side: Side,
    /// The line with the first mark of the conflict. No other one begins there.
    pub line: u32,
    /// The block is its first one and not what follows a gap in it.
    pub begins: bool,
}

/// The blocks that were cut so far.
struct Cut<'a> {
    blocks: Vec<Hunk>,
    /// The version that is being read.
    open: Option<Part>,
    /// Where conflicts begin, if that is known.
    known: Option<&'a [u32]>,
}
impl Cut<'_> {
    fn turn(&mut self, side: Side, line: u32, name: &str) {
        let part = Part {
            side,
            line: self.open.map_or(line, |part| part.line),
            begins: true,
        };
        self.open = (side != Side::After).then_some(part);
        // The last mark has the name of the version before it.
        let theirs = |h: &&mut Hunk| {
            let there = |p: Part| p.begins && p.side == Side::There;
            side == Side::After && h.part.is_some_and(there)
        };
        let name = match self.blocks.iter_mut().rfind(theirs) {
            Some(block) => {
                block.place = name.to_owned();
                ""
            }
            None => name,
        };
        // Nothing stood before the mark. A version that is empty stays.
        let empty = |h: &Hunk| {
            let keeps = h.part.is_some_and(|p| p.begins && p.side != Side::After);
            h.runs.is_empty() && !keeps
        };
        if self.blocks.last().is_some_and(empty) {
            self.blocks.pop();
        }
        let numbered = self.blocks.last().is_none_or(|h| h.numbered);
        self.blocks.push(Hunk {
            place: name.to_owned(),
            numbered,
            part: Some(part),
            ..Hunk::default()
        })
    }
    /// The version that a mark begins, when it stands where it belongs.
    fn next(&self, sign: u8, line: u32) -> Option<Side> {
        let now = self.open.map(|part| part.side);
        match (sign, now) {
            (b'<', None) => {
                let real = self.known.is_none_or(|known| known.contains(&line));
                real.then_some(Side::Here)
            }
            (b'|', Some(Side::Here)) => Some(Side::Before),
            (b'=', Some(Side::Here | Side::Before)) => Some(Side::There),
            (b'>', Some(Side::There)) => Some(Side::After),
            _ => None,
        }
    }
    fn line(&mut self, run: &Run, i: u32, text: &str) {
        let on = |first: u32, other| first.saturating_add(if run.kind == other { 0 } else { i });
        let line = on(run.new, Kind::Removed);
        let sign = mark(text.as_bytes()).filter(|_| run.kind != Kind::Removed);
        if let Some(side) = sign.and_then(|sign| self.next(sign, line)) {
            let name = text.get(7..).unwrap_or_default().trim();
            return self.turn(side, line, name);
        }
        let kind = match (self.open, run.kind) {
            (Some(_), Kind::Same | Kind::Added) => Kind::Either,
            (_, kind) => kind,
        };
        let runs = &mut self.blocks.last_mut().expect("a block").runs;
        match runs.last_mut() {
            Some(last) if last.kind == kind => {
                last.text.push('\n');
                last.text.push_str(text);
                last.lines += 1
            }
            _ => runs.push(Run {
                kind,
                old: on(run.old, Kind::Added),
                new: line,
                text: text.to_owned(),
                lines: 1,
            }),
        }
    }
}
impl File {
    /// Cuts the blocks at the marks of its conflicts. What stands between the
    /// marks is neither added nor unchanged: nobody has chosen yet. `known`
    /// has the lines of their first marks, for whoever has read the whole
    /// file. A text about Git can hold marks that are no conflict.
    pub fn tear(&mut self, known: Option<&[u32]>) {
        let marks = |h: &Hunk| {
            let mut lines = h.runs.iter().flat_map(|r| r.text.split('\n'));
            lines.any(|line| mark(line.as_bytes()) == Some(b'<'))
        };
        if !self.hunks.iter().any(marks) {
            return;
        }
        let mut cut = Cut {
            blocks: Vec::new(),
            open: None,
            known,
        };
        for mut hunk in std::mem::take(&mut self.hunks) {
            let runs = std::mem::take(&mut hunk.runs);
            hunk.part = cut.open.map(|part| Part {
                begins: false,
                ..part
            });
            cut.blocks.push(hunk);
            for run in &runs {
                for (i, line) in run.text.split('\n').enumerate() {
                    cut.line(run, i as u32, line)
                }
            }
        }
        let over = |h: &Hunk| {
            let after = h.part.is_some_and(|p| p.side == Side::After);
            after && h.runs.is_empty()
        };
        if cut.blocks.last().is_some_and(over) {
            cut.blocks.pop();
        }
        self.hunks = cut.blocks
    }
    /// The part of a conflict that a block shows.
    pub fn part(&self, block: usize) -> Option<Part> {
        self.hunks.get(block)?.part
    }
    /// The block with the version that this one is held against.
    pub(super) fn other(&self, block: usize) -> Option<usize> {
        let own = self.part(block).filter(|part| part.begins)?;
        let side = match own.side {
            Side::Here => Side::There,
            Side::There => Side::Here,
            _ => return None,
        };
        let other = |h: &Hunk| {
            let part = h.part.filter(|part| part.begins);
            part.is_some_and(|part| part.side == side && part.line == own.line)
        };
        self.hunks.iter().position(other)
    }
    /// The line that stands for this one. A mark is no line any more, but the
    /// one that follows it is.
    pub fn near(&self, line: u32) -> u32 {
        if self.find(line).is_some() || self.hunks.iter().all(|h| h.part.is_none()) {
            return line;
        }
        let runs = self.hunks.iter().flat_map(|h| &h.runs);
        let kept = runs.filter(|r| r.kind != Kind::Removed);
        kept.map(|r| r.new).find(|new| *new > line).unwrap_or(line)
    }
    /// Whether a block has a change of its own, outside of a conflict.
    pub fn changes(&self, block: usize) -> bool {
        let own = |r: &Run| matches!(r.kind, Kind::Added | Kind::Removed);
        self.hunks
            .get(block)
            .is_some_and(|h| h.runs.iter().any(own))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff;

    fn read(patch: &str) -> File {
        let head = "diff --git a/a.css b/a.css\n--- a/a.css\n+++ b/a.css\n";
        diff::read(&format!("{head}{patch}")).0.remove(0)
    }
    fn torn(patch: &str) -> File {
        let mut file = read(patch);
        file.tear(None);
        file
    }
    /// Side, first line and whether it begins there, for every block.
    fn parts(file: &File) -> Vec<Option<(Side, u32, bool)>> {
        let part = |h: &Hunk| h.part.map(|p| (p.side, p.line, p.begins));
        file.hunks.iter().map(part).collect()
    }
    /// The runs of a block: their kinds, first numbers and texts.
    fn runs(file: &File, block: usize) -> Vec<(Kind, u32, &str)> {
        let runs = &file.hunks[block].runs;
        runs.iter().map(|r| (r.kind, r.new, &*r.text)).collect()
    }

    #[test]
    fn both_versions_get_a_block_and_keep_their_numbers() {
        let file = torn(
            "@@ -1,4 +1,8 @@ kart\n .form {\n+<<<<<<< HEAD\n   gap: 20px;\n+=======\n+  gap: 16px;\n+>>>>>>> odeme-ekrani\n }\n-son\n+SON\n",
        );
        let real = |side| Some((side, 2, true));
        let want = [None, real(Side::Here), real(Side::There), real(Side::After)];
        assert_eq!(parts(&file), want);
        let names: Vec<_> = file.hunks.iter().map(|h| &*h.place).collect();
        assert_eq!(names, ["kart", "HEAD", "odeme-ekrani", ""]);
        assert_eq!(runs(&file, 0), [(Kind::Same, 1, ".form {")]);
        assert_eq!(runs(&file, 1), [(Kind::Either, 3, "  gap: 20px;")]);
        assert_eq!(runs(&file, 2), [(Kind::Either, 5, "  gap: 16px;")]);
        let rest = [
            (Kind::Same, 7, "}"),
            (Kind::Removed, 8, "son"),
            (Kind::Added, 8, "SON"),
        ];
        assert_eq!(runs(&file, 3), rest);
        assert_eq!((file.changes(1), file.changes(3)), (false, true));
        // Somebody looks for the marks: the line behind them is there.
        let near = [2, 3, 4, 6, 8].map(|line| file.near(line));
        assert_eq!(near, [3, 3, 5, 7, 8]);
        assert!(file.find(2).is_none() && file.find(3).is_some());
    }

    #[test]
    fn a_long_version_goes_on_behind_a_gap_and_an_empty_one_is_shown() {
        let file = torn(
            "@@ -8,3 +8,4 @@\n+<<<<<<< HEAD\n a\n b\n c\n@@ -30,3 +31,9 @@\n x\n y\n z\n+=======\n+>>>>>>> yan\n+<<<<<<< HEAD\n+=======\n+q\n+>>>>>>> yan\n",
        );
        let want = [
            Some((Side::Here, 8, true)),
            Some((Side::Here, 8, false)),
            Some((Side::There, 8, true)),
            Some((Side::Here, 36, true)),
            Some((Side::There, 36, true)),
        ];
        assert_eq!(parts(&file), want);
        assert_eq!(file.hidden(1), Some(19));
        assert!(file.hunks[2].runs.is_empty() && file.hunks[3].runs.is_empty());
        assert_eq!(runs(&file, 4), [(Kind::Either, 38, "q")]);
    }

    #[test]
    fn what_is_no_conflict_stays_as_it_is() {
        let file = torn("@@ -1 +1,3 @@\n Başlık\n+=======\n+>>>>>>> alıntı\n");
        assert_eq!((parts(&file), file.near(2)), (vec![None], 2));
        // Whoever has read the file knows that the first one is an example.
        let mut file = read(
            "@@ -0,0 +1,10 @@\n+<<<<<<< x\n+a\n+=======\n+b\n+>>>>>>> y\n+<<<<<<< HEAD\n+c\n+=======\n+d\n+>>>>>>> z\n",
        );
        file.tear(Some(&[6]));
        let real = |side| Some((side, 6, true));
        assert_eq!(parts(&file), [None, real(Side::Here), real(Side::There)]);
        assert_eq!((runs(&file, 0).len(), file.changes(0)), (1, true));
    }

    #[test]
    fn the_version_that_both_come_from_has_its_own_name() {
        let file = torn(
            "@@ -0,0 +1,7 @@\n+<<<<<<< bir\n+a\n+||||||| eski\n+e\n+=======\n+b\n+>>>>>>> iki\n",
        );
        let sides: Vec<_> = parts(&file).iter().map(|p| p.unwrap().0).collect();
        assert_eq!(sides, [Side::Here, Side::Before, Side::There]);
        // It is no choice, so the others are held against each other.
        assert_eq!([0, 1, 2].map(|i| file.other(i)), [Some(2), None, Some(0)]);
    }
}
