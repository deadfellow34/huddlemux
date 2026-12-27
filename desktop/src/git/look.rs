//! Reading: what changed, one file or commit of it, and what the past holds.
//! Git does that on threads; here is when it is asked and what comes of it.
use super::{Call, Pane, Repo, Side, repo::Seen, reveal, sheet, sheet::Sheet};
use crate::{
    app::{App, Msg, blocking},
    toast::Toast,
};
use huddlemux_core::git::{self, log::Entry};
use iced::Task;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Commits that are read at once.
const PAST: u32 = 60;
/// Files change all the time while an assistant works.
const LIVE: Duration = Duration::from_secs(3);
/// A repository that takes long to look at is asked less often: it rests this
/// many times as long as a look takes.
const REST: u32 = 8;
pub(super) fn rests((at, took): (Instant, Duration)) -> bool {
    at.elapsed() < took * REST
}

impl App {
    /// How often the page, or the panel, has to look by itself.
    pub(crate) fn git_pulse(&self) -> Option<Duration> {
        let dir = self
            .git_folder()
            .filter(|_| self.git_seen() && !self.away())?;
        self.at_work(&dir).then_some(LIVE)
    }
    /// Asks Git what changed in the folder of the open chat.
    pub(crate) fn look_here(&mut self) -> Task<Msg> {
        self.git_folder()
            .map_or_else(Task::none, |dir| self.look_at(dir, true))
    }
    /// The same, when something outside may have changed it. A folder in which
    /// nobody has worked yet is left alone: settings in it can make Git run a
    /// program.
    pub(crate) fn glance(&mut self) -> Task<Msg> {
        let known = self.git_folder().filter(|dir| self.repos.contains_key(dir));
        known.map_or_else(Task::none, |dir| self.look_at(dir, false))
    }
    /// `now` says that something did change or that somebody waits. A look that
    /// is under way may have missed it, so another one follows.
    pub(crate) fn look_at(&mut self, dir: PathBuf, now: bool) -> Task<Msg> {
        let here = self.git_folder().as_ref() == Some(&dir);
        let outer = here.then(|| self.outer());
        let repo = self.repos.entry(dir.clone()).or_default();
        repo.outer = outer.unwrap_or_else(|| std::mem::take(&mut repo.outer));
        if repo.looking {
            repo.again |= now;
            return Task::none();
        }
        if !now && repo.looked.is_some_and(rests) {
            return self.seek_unknown(&dir);
        }
        repo.looking = true;
        repo.eager = now;
        let at = dir.clone();
        blocking(
            move || {
                let start = Instant::now();
                let result = Seen::read(&dir);
                (start.elapsed(), result)
            },
            move |(took, result)| Call::Looked(at.clone(), took, result).into(),
        )
    }
    /// Does this once it is known what changed. When Git cannot tell, the page says why.
    pub(super) fn wish(&mut self, dir: PathBuf, call: Call) -> Task<Msg> {
        self.repos.entry(dir.clone()).or_default().wish = Some(call);
        self.look_at(dir, true)
    }
    pub(super) fn looked(
        &mut self,
        dir: &Path,
        took: Duration,
        result: Result<Seen, String>,
    ) -> Task<Msg> {
        let open = self.git_seen() && self.git_folder().as_deref() == Some(dir);
        let (wide, chat) = (self.git_wide(), self.current().id);
        let (nested, known) = (self.current().nested().is_some(), self.knows_below());
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        let eager = repo.eager;
        if open {
            repo.only(chat)
        }
        repo.looking = false;
        repo.looked = Some((Instant::now(), took));
        repo.see(result);
        if std::mem::take(&mut repo.again) {
            return self.look_at(dir.to_owned(), true);
        }
        let none = repo.trouble == git::status::NONE;
        let failed = !repo.trouble.is_empty();
        let wish = repo.wish.take().filter(|_| repo.status.is_some());
        let wish = wish.map_or_else(Task::none, |call| self.git_click(dir.to_owned(), call));
        if !open {
            return wish;
        }
        if nested && (none || failed && !dir.is_dir()) {
            return self.nested_lost();
        }
        if none && !nested && (eager || !known) {
            return self.seek_below(true);
        }
        // The panel has no list of what the branch brings, nor one of the chat.
        let whole = match self.git_there() {
            true => Task::batch([self.read_whole(dir), self.read_mine(dir, eager)]),
            false => Task::none(),
        };
        Task::batch([wish, whole, self.open_first(dir, wide)])
    }
    /// What the page shows after a look.
    pub(super) fn open_first(&mut self, dir: &Path, wide: bool) -> Task<Msg> {
        let page = self.git_there();
        match self.wanted() {
            Some(Ok(side)) => return self.show(side),
            Some(Err(told)) => return Task::batch([told, self.open_first(dir, wide)]),
            None => {}
        }
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        if std::mem::take(&mut repo.solve.seek)
            && let Some(next) = repo.unsolved()
        {
            repo.pane = Pane::Changes;
            return self.show(next);
        }
        if let Some(side) = repo
            .first()
            .filter(|side| wide && (page || !side.committed()))
        {
            // The words of a commit come with the list of them.
            let past = match (&side, repo.pane) {
                (Side::Commit(_), Pane::Changes) => self.read_past(dir.to_owned(), 0),
                _ => Task::none(),
            };
            return Task::batch([past, self.show(side)]);
        }
        match repo.side {
            Side::All | Side::File(_) => self.read_sheet(dir.to_owned()),
            _ => Task::none(),
        }
    }

    pub(super) fn close_side(&mut self) -> Task<Msg> {
        let wide = self.git_wide();
        let Some(dir) = self.git_folder() else {
            return Task::none();
        };
        let Some(repo) = self.repos.get_mut(&dir) else {
            return Task::none();
        };
        if let Some(y) = repo.returns() {
            // Maybe it was put right in the meantime.
            return Task::batch([sheet::to(y), self.check(dir, false)]);
        }
        let next = repo.close().filter(|_| wide);
        next.map_or_else(Task::none, |side| self.show(side))
    }
    /// Room for a file beside the list.
    pub(super) fn git_wide(&self) -> bool {
        // Beside the chat the list stands over the file.
        self.beside() || self.width - self.left_width() >= super::view::WIDE
    }
    pub(super) fn show(&mut self, side: Side) -> Task<Msg> {
        let Some(dir) = self.git_folder() else {
            return Task::none();
        };
        let repo = self.repos.entry(dir.clone()).or_default();
        let other = repo.turn(side);
        if let Side::Part(path) = &repo.side {
            let file = repo.brought.file(path).cloned();
            repo.sheet = file.map(|file| Ok(Arc::new(Sheet::of(file))))
        }
        let top = if other { sheet::to(0.) } else { Task::none() };
        Task::batch([self.read_sheet(dir), top, self.reveal_row()])
    }
    /// Scrolls the open file to the line that somebody looks for, as soon as
    /// the file was read.
    pub(super) fn reveal_line(&mut self) -> Task<Msg> {
        let Some(repo) = self.shown_mut() else {
            return Task::none();
        };
        let (Some(line), Some(Ok(sheet))) = (repo.target, &repo.sheet) else {
            return Task::none();
        };
        let file = sheet.files.first();
        let line = file.map_or(line, |file| file.near(line));
        let Some(before) = file.and_then(|file| file.find(line)) else {
            return Task::none();
        };
        repo.target = Some(line);
        repo.shown = repo.shown.max(before + sheet::LINES / 4);
        reveal::to_mark()
    }
    /// Reads what stands at the right. The old lines stay until then.
    pub(super) fn read_sheet(&self, dir: PathBuf) -> Task<Msg> {
        let Some(repo) = self.repos.get(&dir) else {
            return Task::none();
        };
        let side = repo.side.clone();
        let change = match &side {
            Side::File(path) => match repo.change(path) {
                Some(change) => Some(change.clone()),
                None => return Task::none(),
            },
            Side::All | Side::Commit(_) => None,
            _ => return Task::none(),
        };
        let root = repo
            .status
            .as_ref()
            .map(|s| s.root.clone())
            .unwrap_or_default();
        let wider = repo.wider.clone();
        let status = repo.status.clone().filter(|_| side == Side::All);
        let (at, what) = (dir.clone(), side.clone());
        blocking(
            move || {
                let sheet = match (&side, change) {
                    (Side::Commit(id), _) => Sheet::commit(&dir, id),
                    (Side::All, _) => status.map_or(Err(String::new()), |s| Sheet::all(&s)),
                    (_, Some(change)) => Sheet::wide(&root, &dir, &change, &wider),
                    _ => Err(String::new()),
                };
                sheet.map(Arc::new)
            },
            move |r| Call::Read(at.clone(), what.clone(), r).into(),
        )
    }
    pub(super) fn sheet_came(
        &mut self,
        dir: &Path,
        side: Side,
        result: Result<Arc<Sheet>, String>,
    ) -> Task<Msg> {
        let Some(repo) = self.repos.get_mut(dir).filter(|r| r.side == side) else {
            return Task::none();
        };
        let first = repo.sheet.is_none();
        let tight = result.as_ref().ok().and_then(|sheet| sheet.tight);
        repo.sheet = Some(result);
        let over = repo.split_check();
        if let Some(why) = tight {
            repo.wider.clear();
            return self.toast(over.unwrap_or_else(|| Toast::new(why)));
        }
        // Later the lines stay where the reader has them.
        if first && self.git_folder().as_deref() == Some(dir) {
            return self.reveal_line();
        }
        over.map_or_else(Task::none, |toast| self.toast(toast))
    }

    pub(super) fn turn_to(&mut self, pane: Pane) -> Task<Msg> {
        let Some(dir) = self.git_folder() else {
            return Task::none();
        };
        let repo = self.repos.entry(dir.clone()).or_default();
        let mut top = Task::none();
        if repo.pane != pane {
            repo.pane = pane;
            repo.turn(Side::Nothing);
            repo.offset = 0.;
            top = self.list_top()
        }
        let read = match pane {
            Pane::Changes | Pane::Chat => self.look_here(),
            Pane::Past => self.read_past(dir, 0),
            Pane::Whole => self.read_since(dir),
        };
        Task::batch([top, read])
    }
    pub(super) fn read_past(&self, dir: PathBuf, skip: u32) -> Task<Msg> {
        let at = dir.clone();
        let filters = self
            .repos
            .get(&dir)
            .map(|r| r.applied_filters.clone())
            .unwrap_or_default();
        let sent = filters.clone();
        blocking(
            move || git::log::filtered(&dir, skip, PAST, &filters),
            move |r| Call::Past(at.clone(), skip, sent.clone(), r).into(),
        )
    }
    pub(super) fn past_came(
        &mut self,
        dir: &Path,
        skip: u32,
        result: Result<Vec<Entry>, String>,
    ) -> Task<Msg> {
        let wide = self.git_wide() && self.git_folder().as_deref() == Some(dir);
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        let list = match result {
            Ok(list) => list,
            Err(e) => return self.toast(Toast::error(e)),
        };
        let ends = list.len() < PAST as usize;
        keep_past(repo, skip as usize, list, ends);
        let first = repo.first().filter(|_| wide && repo.pane == Pane::Past);
        first.map_or_else(Task::none, |side| self.show(side))
    }
    /// The turn of a chat has ended: its folder looks different now.
    pub(crate) fn git_after(&mut self, id: u64) -> Task<Msg> {
        let near = |t: &&crate::app::Tab| t.id == id && t.ssh.is_none();
        let tab = self.tabs.iter().find(near);
        let Some(dir) = tab.and_then(|t| t.git_dir()) else {
            return Task::none();
        };
        let look = self.look_at(dir.clone(), true);
        if !self.repos.get(&dir).is_some_and(|r| r.auto) {
            return look;
        }
        Task::batch([look, self.check(dir, false)])
    }
    /// Work in the background has ended, in whatever folder it was.
    pub(crate) fn check_all(&mut self) -> Task<Msg> {
        let wanted = self.repos.iter().filter(|(_, r)| r.auto);
        let dirs: Vec<_> = wanted.map(|(dir, _)| dir.clone()).collect();
        let mut tasks = vec![self.glance()];
        for dir in dirs {
            tasks.push(self.check(dir, false))
        }
        Task::batch(tasks)
    }
}
/// Commits after the ones that are known, or all of them anew. `ends` says that
/// there are no older ones.
pub(super) fn keep_past(repo: &mut Repo, skip: usize, list: Vec<Entry>, ends: bool) {
    let known = list
        .iter()
        .zip(&repo.past)
        .all(|(new, old)| new.id == old.id);
    if skip == 0 && known && !ends && list.len() < repo.past.len() {
        // Those that were read behind them stay, but may be marked otherwise now.
        repo.past.splice(..list.len(), list);
        return;
    }
    // A new commit in between would shift those that follow.
    if skip != 0 && skip != repo.past.len() {
        return;
    }
    repo.past_ends = ends;
    repo.past.truncate(skip);
    repo.past.extend(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: std::ops::Range<u32>) -> Vec<Entry> {
        let entry = |n| Entry {
            id: format!("{n:040}"),
            subject: format!("İş {n}"),
            author: "Deneme".into(),
            at: 1_800_000_000,
            merge: false,
            unsent: false,
        };
        names.map(entry).collect()
    }

    #[test]
    fn older_commits_follow_the_ones_that_are_known() {
        let came = |r: &mut Repo, skip, list: Vec<Entry>| {
            let ends = list.len() < PAST as usize;
            keep_past(r, skip, list, ends)
        };
        let mut r = Repo::default();
        came(&mut r, 0, entries(0..PAST));
        assert!(!r.past_ends && r.past.len() == 60);
        came(&mut r, 60, entries(60..90));
        assert!(r.past_ends && r.past.len() == 90);
        // An answer that was asked for before the list grew.
        came(&mut r, 60, entries(60..90));
        assert_eq!(r.past.len(), 90);
        // The same commits once more, for example after a push.
        r.past[7].unsent = true;
        came(&mut r, 0, entries(0..PAST));
        assert!(r.past_ends && r.past.len() == 90 && !r.past[7].unsent);
        // The past was written anew.
        came(&mut r, 0, entries(1..PAST + 1));
        assert!(!r.past_ends && r.past.len() == 60);
        came(&mut r, 60, entries(61..90));
        came(&mut r, 0, entries(1..20));
        assert!(r.past_ends && r.past.len() == 19);
    }
}
