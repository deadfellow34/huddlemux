//! What the open chat has done itself: the files that it left open, and its commits. Many
//! chats share a folder, and what one of them has committed is in no list of changes.
use super::{
    Call, Pane, Repo, Side,
    list::{ROW, git_rows},
    look::rests,
    past::commit,
    sheet::hollow,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    kit::{Look, empty, press},
    theme::{Ink, weight},
    view::El,
};
use huddlemux_core::{
    git::{log::Entry, mine::Mine},
    time,
};
use iced::{
    Alignment::End,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{column, container, space},
};
use std::{
    path::Path,
    sync::PoisonError,
    time::{Duration, Instant},
};

/// What is known about one chat of the folder.
#[derive(Clone, Debug)]
pub(super) struct Told {
    /// The id of its tab.
    chat: u64,
    mine: Result<Mine, String>,
}
/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line<'a> {
    Head(String),
    /// A file, by its path.
    File(&'a str),
    Commit(&'a Entry),
}
impl Line<'_> {
    fn side(&self) -> Option<Side> {
        match self {
            Self::Head(_) => None,
            Self::File(path) => Some(Side::File((*path).to_owned())),
            Self::Commit(entry) => Some(Side::Commit(entry.id.clone())),
        }
    }
}

impl Repo {
    fn mine(&self) -> Option<&Mine> {
        self.told.as_ref()?.mine.as_ref().ok()
    }
    /// The files that it left open come first: they still need somebody.
    fn lines(&self) -> Vec<Line<'_>> {
        let Some(mine) = self.mine() else {
            return Vec::new();
        };
        let open = mine.files.iter().map(String::as_str);
        let open: Vec<_> = open.filter(|path| self.change(path).is_some()).collect();
        let mut lines = Vec::with_capacity(open.len() + mine.commits.len() + 2);
        if !open.is_empty() {
            lines.push(Line::Head(format!("{} dosya commit’lenmedi", open.len())));
            lines.extend(open.into_iter().map(Line::File))
        }
        if !mine.commits.is_empty() {
            lines.push(Line::Head(format!("{} commit", mine.commits.len())));
            lines.extend(mine.commits.iter().map(Line::Commit))
        }
        lines
    }
    /// What can be opened in the list of the chat, from the top.
    pub(super) fn own_sides(&self) -> Vec<Side> {
        self.lines().iter().filter_map(Line::side).collect()
    }
    /// The list of the chat is open and has this.
    pub(super) fn owns(&self, side: &Side) -> bool {
        self.pane == Pane::Chat && self.own_sides().contains(side)
    }
    /// The row of the list in which it stands.
    pub(super) fn own_row(&self, side: &Side) -> Option<usize> {
        let lines = self.lines();
        lines.iter().position(|l| l.side().as_ref() == Some(side))
    }
    /// A commit of any list, with its words.
    pub(super) fn entry(&self, id: &str) -> Option<&Entry> {
        let own = self.mine().map_or(&[][..], |mine| &mine.commits);
        self.past.iter().chain(own).find(|e| e.id == id)
    }
    /// Takes what a chat has done. Another chat has another list.
    pub(super) fn tell(&mut self, chat: u64, mine: Result<Mine, String>) {
        let other = self.told.as_ref().is_none_or(|told| told.chat != chat);
        self.told = Some(Told { chat, mine });
        if self.pane == Pane::Chat && (other || !self.own_sides().contains(&self.side)) {
            self.shut_row()
        }
        if other && self.pane == Pane::Chat {
            self.offset = 0.
        }
    }
    /// Forgets the list of another chat.
    pub(super) fn only(&mut self, chat: u64) {
        if self.told.take_if(|told| told.chat != chat).is_some() && self.pane == Pane::Chat {
            self.offset = 0.;
            self.shut_row()
        }
    }
    /// A row of the list may be open. An answer, a check or an output is none.
    fn shut_row(&mut self) {
        let row = |side: &Side| {
            matches!(
                side,
                Side::All | Side::File(_) | Side::Commit(_) | Side::Part(_)
            )
        };
        if row(&self.side) {
            self.turn(Side::Nothing);
        }
    }
}

impl App {
    /// There can be a log of the open chat that says what it did.
    pub(super) fn has_deeds(&self) -> bool {
        let t = self.current();
        let begun = match &t.ssh {
            Some(far) => far.key != 0,
            None => t.chat.id.is_some(),
        };
        begun && t.chat.connection.subscription()
    }
    /// How much the open chat has done, as far as it is known.
    pub(super) fn own_count(&self, repo: &Repo) -> usize {
        let told = repo.told.as_ref().filter(|t| t.chat == self.current().id);
        told.map_or(0, |_| repo.own_sides().len())
    }
    /// Asks what the open chat has done, after a look at the folder. `now` says that somebody
    /// waits, or that something did change.
    pub(super) fn read_mine(&mut self, dir: &Path, now: bool) -> Task<Msg> {
        if !self.has_deeds() {
            return Task::none();
        }
        let (chat, id) = (self.current().chat.clone(), self.current().id);
        let deeds = self.deeds.clone();
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        if repo.telling {
            repo.tell_again |= now;
            return Task::none();
        }
        let known = repo.told.as_ref().is_some_and(|told| told.chat == id);
        if known && !now && repo.tells.is_some_and(rests) {
            return Task::none();
        }
        let Some(status) = repo.status.clone() else {
            return Task::none();
        };
        repo.telling = true;
        let at = dir.to_owned();
        blocking(
            move || {
                let start = Instant::now();
                let mut deeds = deeds.lock().unwrap_or_else(PoisonError::into_inner);
                (deeds.mine(&chat, &status), start.elapsed())
            },
            move |(mine, took)| Call::Mine(at.clone(), id, took, mine).into(),
        )
    }
    pub(super) fn mine_came(
        &mut self,
        dir: &Path,
        chat: u64,
        took: Duration,
        mine: Result<Mine, String>,
    ) -> Task<Msg> {
        let here = self.git_folder().as_deref() == Some(dir) && self.git_there();
        let (wide, open) = (self.git_wide(), self.current().id);
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        repo.telling = false;
        repo.tells = Some((Instant::now(), took));
        // Something changed meanwhile, or another chat of the folder was opened.
        let again = std::mem::take(&mut repo.tell_again) || chat != open;
        if chat == open {
            repo.tell(chat, mine)
        }
        let first = repo
            .first()
            .filter(|_| here && wide && chat == open && repo.pane == Pane::Chat);
        let first = first.map_or_else(Task::none, |side| self.show(side));
        match again && here {
            true => Task::batch([first, self.read_mine(dir, true)]),
            false => first,
        }
    }

    /// The list of the open chat.
    pub(super) fn own<'a>(&'a self, repo: &'a Repo, c: Ink) -> El<'a> {
        let told = repo.told.as_ref().filter(|t| t.chat == self.current().id);
        let lines = match told.map(|told| &told.mine) {
            None if self.has_deeds() => return hollow("clock", "Okunuyor…", "", c),
            None => Vec::new(),
            Some(Err(why)) => return hollow("info", why, "", c),
            Some(Ok(_)) => repo.lines(),
        };
        if lines.is_empty() {
            let more = "Asistanın bu sohbette yaptığı commit’ler ve commit’lenmemiş dosyalar burada görünür.";
            return hollow(
                "chat",
                "Bu sohbetin commit’i ya da açık dosyası yok.",
                more,
                c,
            );
        }
        let now = time::now();
        let list = git_rows(lines.len(), repo.offset, self.height, |i| match &lines[i] {
            Line::Head(words) => head(words.clone(), c),
            Line::Commit(entry) => commit(repo, entry, now, false, c),
            Line::File(path) => match repo.change(path) {
                Some(change) => self.change_row(repo, change, true, c),
                None => space().height(ROW).into(),
            },
        });
        column![space().height(2), list].into()
    }
    /// Nothing that is open can be read, but the chat has a list of its own.
    pub(super) fn own_instead<'a>(&'a self, repo: &'a Repo, c: Ink) -> Option<El<'a>> {
        let count = self.own_count(repo);
        let apart = self.git_there() && repo.pane != Pane::Chat && count > 0;
        apart.then(|| {
            let press = press(
                "Bu sohbetin yaptıklarını göster",
                Look::Outline,
                Some(Call::Pane(Pane::Chat).into()),
            );
            let more = "PDF ve ikili dosyaların içeriği burada gösterilmez.";
            empty("info", "Okunacak bir fark yok.", more, Some(press), c)
        })
    }
}
/// The name of a part of the list. It stands near the rows that it is about.
fn head<'a>(words: String, c: Ink) -> El<'a> {
    let words = text(words)
        .size(12)
        .font(weight(Weight::Medium))
        .color(c.muted);
    container(words)
        .width(Fill)
        .height(ROW)
        .align_y(End)
        .padding(Padding::ZERO.left(10).bottom(6))
        .into()
}
