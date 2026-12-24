//! Only some blocks of a file go into the next commit. The rest stays where it
//! is and is the next change of the file.
use super::{Call, Repo, Side, repo::Part as Share};
use crate::{
    diff::{BAR, File},
    kit::{tick, tip},
    layer::focusable,
    theme::Ink,
    toast::Toast,
    view::El,
};
use huddlemux_core::{
    git::{
        status::{Change, Kind},
        write::{Part, stamp},
    },
    model::clean,
};
use iced::widget::{button, container, tooltip};
use std::collections::{BTreeSet, HashMap};

/// Why ticked files cannot go back to the last commit together.
pub(super) const HALF: &str = "Bazı dosyaların yalnızca birkaç bloğu seçili";

/// The files of which only some blocks go in, by their name. None of them is
/// left out.
pub(super) type Splits = HashMap<String, Split>;
pub struct Split {
    pub part: Part,
    /// How many blocks the file has.
    pub count: usize,
}
/// Tells these lines of a file from later ones, when its blocks can go into a
/// commit one by one.
pub(super) fn mark(change: &Change, files: &[File], patch: &str) -> Option<u64> {
    let [file] = files else {
        return None;
    };
    // With a single block the box of the file is enough.
    let some = file.hunks.len() > 1 && file.note.is_empty();
    (some && change.kind == Kind::Modified).then(|| stamp(patch))
}

impl Repo {
    /// Name, blocks and mark of the open file, when its blocks have boxes.
    fn parted(&self) -> Option<(&str, usize, u64)> {
        let Side::File(path) = &self.side else {
            return None;
        };
        let sheet = self.sheet.as_ref()?.as_ref().ok()?;
        let mark = sheet.mark.filter(|_| !self.far && !self.halted())?;
        self.change(path)?;
        Some((path, sheet.files.first()?.hunks.len(), mark))
    }
    fn takes_block(&self, path: &str, block: usize) -> bool {
        let split = self.splits.get(path);
        split.map_or_else(|| self.takes(path), |s| s.part.blocks.contains(&block))
    }
    pub(super) fn tick_block(&mut self, block: usize) {
        let Some((path, count, stamp)) = self.parted() else {
            return;
        };
        let path = path.to_owned();
        let own = |n: &usize| self.takes_block(&path, *n) != (*n == block);
        let blocks: BTreeSet<_> = (0..count).filter(own).collect();
        self.splits.remove(&path);
        self.left_out.remove(&path);
        if blocks.is_empty() {
            self.left_out.insert(path);
        } else if blocks.len() < count {
            let part = Part {
                path: path.clone(),
                blocks,
                stamp,
            };
            self.splits.insert(path, Split { part, count });
        }
    }
    /// What a commit has to know about them.
    pub(super) fn parts(&self) -> Vec<Part> {
        let splits = self.chosen().filter_map(|c| self.splits.get(&c.path));
        splits.map(|s| s.part.clone()).collect()
    }
    /// A file that is not what it was cannot go in by its blocks any more. It
    /// stays out as a whole: nobody chose what is in it now.
    pub(super) fn split_look(&mut self) {
        let whole = |path: &String| {
            let change = self.change(path);
            change.is_none_or(|c| c.kind != Kind::Modified)
        };
        let gone: Vec<_> = self.splits.keys().filter(|p| whole(p)).cloned().collect();
        for path in gone {
            self.leave(&path)
        }
    }
    fn leave(&mut self, path: &str) {
        self.splits.remove(path);
        if self.change(path).is_some() {
            self.left_out.insert(path.to_owned());
        }
    }
    /// The same after a commit took the chosen blocks.
    pub(super) fn split_done(&mut self) {
        for path in self.splits.keys().cloned().collect::<Vec<_>>() {
            self.leave(&path)
        }
    }
    /// The lines of the open file were read. Says when a choice in it is over.
    pub(super) fn split_check(&mut self) -> Option<Toast> {
        let Side::File(path) = &self.side else {
            return None;
        };
        let path = path.clone();
        let sheet = self.sheet.as_ref()?.as_ref().ok()?;
        let old = self.splits.get(&path)?.part.stamp;
        if sheet.mark == Some(old) {
            return None;
        }
        self.leave(&path);
        let words = format!(
            "{} değişti. Commit’e girecek bloklarını yeniden seç.",
            clean(&path)
        );
        Some(Toast::new(words))
    }
    /// How much of the file goes in, and how the list says that.
    pub(super) fn share(&self, path: &str) -> (Share, Option<String>) {
        match self.splits.get(path) {
            Some(split) => {
                let words = format!("{}/{} blok", split.part.blocks.len(), split.count);
                (Share::Some, Some(words))
            }
            None if self.takes(path) => (Share::All, None),
            None => (Share::None, None),
        }
    }
    /// The box of a block.
    pub(super) fn block_box<'a>(&self, block: usize, c: Ink) -> Option<El<'a>> {
        let (path, ..) = self.parted()?;
        let on = self.takes_block(path, block);
        let msg = crate::app::Msg::from(Call::TickBlock(block));
        let square = container(tick(on.then_some("check"), true, c)).center(BAR);
        let face = button(square)
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(msg.clone());
        let hint = if on {
            "Bu bloğu commit’e alma"
        } else {
            "Bu bloğu commit’e al"
        };
        let face = focusable(face.into(), msg);
        Some(tip(face, hint, tooltip::Position::Top))
    }
}
