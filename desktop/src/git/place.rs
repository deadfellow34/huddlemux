//! The panel beside the chat shows only what is not committed, and shares what is known about
//! the folder with the page. So the page notes where it stood, and stands there again later.
use super::{
    Pane, Repo, Side,
    list::LIST,
    sheet::{self, Sheet},
};
use crate::app::{App, Msg, Page};
use iced::{
    Task,
    widget::{operation, scrollable},
};
use std::sync::Arc;

/// Where the page stood: in the history, or in what the branch brings.
pub(super) struct Place {
    pane: Pane,
    side: Side,
    sheet: Option<Result<Arc<Sheet>, String>>,
    shown: u32,
    offset: f32,
}
impl Repo {
    /// The panel takes over. It has no other list than that of the changes.
    pub(super) fn lend(&mut self) {
        let away = self.pane != Pane::Changes;
        if !away && !self.side.committed() {
            return;
        }
        // Without changes the page finds the last commit by itself.
        self.place = away.then(|| Place {
            pane: self.pane,
            side: self.side.clone(),
            sheet: self.sheet.clone(),
            shown: self.shown,
            offset: self.offset,
        });
        self.pane = Pane::Changes;
        self.offset = 0.;
        self.turn(Side::Nothing);
    }
    /// This is shown nowhere any more, also not when the page is back.
    pub(super) fn forget(&mut self, side: &Side) {
        self.place.take_if(|place| place.side == *side);
        if self.side == *side {
            self.turn(Side::Nothing);
        }
    }
    /// The page is back. An answer that came meanwhile is what it is opened for.
    fn give_back(&mut self) -> bool {
        let lent = matches!(self.side, Side::Nothing | Side::All | Side::File(_));
        let Some(place) = self.place.take().filter(|_| lent) else {
            return false;
        };
        self.pane = place.pane;
        self.turn(place.side);
        (self.sheet, self.shown, self.offset) = (place.sheet, place.shown, place.offset);
        true
    }
}
impl App {
    /// The page was opened, and shows what it did before.
    pub(super) fn page_returns(&mut self) -> Task<Msg> {
        let Some(repo) = self.shown_mut() else {
            return Task::none();
        };
        if !repo.give_back() {
            return Task::none();
        }
        let (y, unread) = (repo.offset, repo.sheet.is_none());
        let list = operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y });
        // Its lines were still on their way. Another computer is asked for them with the list.
        let read = match self.git_folder().filter(|_| unread) {
            Some(dir) => self.read_sheet(dir),
            None => Task::none(),
        };
        Task::batch([list, sheet::to(0.), read])
    }
    /// Whoever does something on the page no longer wants its old place.
    pub(super) fn page_goes_on(&mut self) -> Task<Msg> {
        let there = self.page == Page::Git;
        if let Some(repo) = self.shown_mut().filter(|_| there) {
            repo.place = None
        }
        Task::none()
    }
}
