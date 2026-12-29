//! How the lines of a file stand at the right side: old and new ones in one column or in
//! two, and how much is shown of what a patch leaves out.
use super::{Repo, Side, sheet::Sheet};
use crate::{
    app::{App, Msg, Page},
    diff::{self, File},
    kit::segmented,
    panel, reader,
    theme::Ink,
    view::El,
};
use huddlemux_core::git::status::Change;
use iced::Task;
use std::path::Path;

/// The file was written to since Git compared it.
const OLD: &str = "Satırlar açılamadı: dosya bu sırada değişmiş olabilir.";

/// From this width on two columns are the better view, as long as nobody has chosen.
const BROAD: f32 = 1300.;

impl App {
    /// Old and new lines stand beside each other.
    pub(crate) fn splits(&self, files: &[File], room: f32) -> bool {
        self.prefs.split.unwrap_or(room >= BROAD) && offers(files, room)
    }
    /// The same for the shortcut, which does not know the file.
    pub(crate) fn splits_now(&self) -> bool {
        let page = match self.page {
            Page::Git if self.git_wide() => self.width - self.left_width() - self.git_list_width(),
            _ => self.width - self.left_width(),
        };
        self.prefs.split.unwrap_or(page >= BROAD)
    }
    /// The choice between the two, where there is room for both.
    pub(super) fn split_choice(&self, files: &[File], room: f32, c: Ink) -> Option<El<'_>> {
        let on = self.prefs.split.unwrap_or(room >= BROAD);
        let say = |on| Msg::from(panel::Act::Split(on));
        let all = [("Alt alta", !on, say(false)), ("Yan yana", on, say(true))];
        offers(files, room).then(|| segmented(all, c))
    }
}
fn offers(files: &[File], room: f32) -> bool {
    room >= diff::SPLITS && files.iter().any(File::pairs)
}

impl Repo {
    /// The lines that a patch leaves out can be read: they are in a file of this computer.
    pub(super) fn widens(&self) -> bool {
        !self.far && matches!(self.side, Side::File(_))
    }
    /// Notes that somebody wants to see more before this block.
    pub(super) fn widen(&mut self, block: usize) -> bool {
        let Some(Ok(sheet)) = self.sheet.as_ref().filter(|_| self.widens()) else {
            return false;
        };
        let Some(file) = sheet.files.first() else {
            return false;
        };
        let (Some(anchor), Some(hidden)) = (file.anchor(block), file.hidden(block)) else {
            return false;
        };
        let lines = diff::step(hidden);
        match self.wider.iter_mut().find(|(at, _)| *at == anchor) {
            Some((_, known)) => *known += lines,
            None => self.wider.push((anchor, lines)),
        }
        // They do not count against what is drawn at first.
        self.shown = self.shown.saturating_add(lines);
        true
    }
}
impl Sheet {
    /// A file with more of its lines, which are read together with its patch.
    pub(super) fn wide(
        root: &Path,
        dir: &Path,
        change: &Change,
        wider: &[(u32, u32)],
    ) -> Result<Self, String> {
        let mut sheet = Self::file(dir, change)?;
        if wider.is_empty() {
            return Ok(sheet);
        }
        let text = reader::text(root, &change.path);
        if let [file] = &mut sheet.files[..] {
            sheet.tight = match text {
                Ok(text) => (!file.widen(wider, &text)).then_some(OLD),
                Err(why) => Some(why),
            };
            file.prepare(super::sheet::LINES)
        }
        Ok(sheet)
    }
}
impl App {
    pub(super) fn widen_block(&mut self, block: usize) -> Task<Msg> {
        let dir = self.git_folder();
        let more = self.shown_mut().is_some_and(|repo| repo.widen(block));
        dir.filter(|_| more)
            .map_or_else(Task::none, |dir| self.read_sheet(dir))
    }
}
