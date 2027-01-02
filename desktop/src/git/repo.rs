//! What is known about the repository of a folder, and what goes on in it.
use super::{
    Call, Pane, Side,
    amend::Amend,
    away::Away,
    card::Plan,
    mine::Told,
    order::{self, Order},
    past::Hunt,
    place::Place,
    request::Hub,
    run::{Last, Run, What},
    scribe::Desk,
    sheet::{self, Sheet},
    solve::Solve,
    split::Splits,
    throw::Bin,
    tie::Tie,
    whole::Brought,
};
use huddlemux_core::git::{
    Checked,
    focus::Focus,
    log::Entry,
    status::{Change, Kind, Status},
    wire::below,
    write::{Aside, Done, Failure},
};
use iced::widget::text_editor::Content;
use std::{
    collections::HashSet,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// What a look at a repository found.
#[derive(Clone, Debug)]
pub struct Seen {
    pub status: Arc<Status>,
    /// Where the project is inside of it.
    pub below: String,
    /// Changes that lie aside.
    pub aside: Option<Box<Aside>>,
}
impl Seen {
    pub fn read(dir: &Path) -> Result<Self, String> {
        let status = huddlemux_core::git::status::status(dir)?;
        let below = below(&status.root, dir).unwrap_or_default();
        // Without it the page only lacks a line.
        let aside = Aside::find(dir).ok().flatten().map(Box::new);
        Ok(Self {
            aside,
            ..Self::new(status, below)
        })
    }
    /// The files get the order of the list.
    pub fn new(mut status: Status, below: String) -> Self {
        order::sort(&mut status.changes);
        Self {
            status: Arc::new(status),
            below,
            aside: None,
        }
    }
}

#[derive(Default)]
pub struct Repo {
    pub status: Option<Arc<Status>>,
    /// It is on another computer, where commits are made as well.
    pub(super) far: bool,
    /// That computer told only names: no kinds, no counts and no commits.
    pub(super) bare: bool,
    /// See `Seen`.
    pub(super) below: String,
    /// The folders between the project and the repository, when that lies below it.
    pub(super) outer: String,
    /// Why there is no status.
    pub(super) trouble: String,
    pub(super) looking: bool,
    /// Something changed while Git was looking.
    pub(super) again: bool,
    /// Waits for the first look: what it is about is not known before.
    pub(super) wish: Option<Call>,
    /// When Git looked last, and how long that took.
    pub(super) looked: Option<(Instant, Duration)>,
    pub(super) pane: Pane,
    /// Where the page stood before the panel took over.
    pub(super) place: Option<Place>,
    /// The rows of the list of changes.
    pub(super) order: Order,
    /// All differences at once, as another computer sent them with its list.
    pub(super) all: Option<Arc<Sheet>>,
    /// A file was fetched separately after that list. Read the whole patch again on demand.
    pub(super) refresh_all: bool,
    /// The lines that the last look or check brought, for a file that is opened.
    pub(super) lines: Option<Arc<Sheet>>,
    pub(super) side: Side,
    /// The file or commit that was open before `side`.
    pub(super) back: Side,
    /// What `side` names. None until it was read.
    pub(super) sheet: Option<Result<Arc<Sheet>, String>>,
    /// Lines of it that are drawn.
    pub(super) shown: u32,
    /// How many of the lines that the patch leaves out are shown before some blocks.
    pub(super) wider: Vec<(u32, u32)>,
    /// A line of it that somebody looks for.
    pub(super) target: Option<u32>,
    /// The finding of the check that it shows, by its place among them.
    pub(super) trail: Option<usize>,
    /// Files that the next commit leaves out.
    pub(super) left_out: HashSet<String>,
    /// Files of which it takes only some blocks.
    pub(super) splits: Splits,
    /// New folders of which nothing goes into the commit.
    shut: HashSet<String>,
    pub(super) message: Content,
    /// A message by an assistant.
    pub(super) desk: Desk,
    /// The new branch for the commit. None commits to the current one.
    pub(super) branch: Option<String>,
    /// The next commit takes the place of the last one.
    pub(super) amend: Option<Amend>,
    /// Sending comes after the next commit.
    pub(super) send: bool,
    pub(super) run: Option<Run>,
    /// Tells the runs of a folder apart.
    pub(super) runs: u64,
    pub(super) last: Option<Last>,
    /// Waits for a yes.
    pub(super) plan: Option<Plan>,
    /// What was thrown away and can come again.
    pub(super) bin: Bin,
    /// The same on another computer: what would come next.
    pub(super) thrown: String,
    pub(super) aside: Option<Away>,
    /// The file whose menu is open.
    pub(super) aimed: String,
    /// The address of a remote repository.
    pub(super) tie: Tie,
    pub(super) solve: Solve,
    /// The pull request of the branch.
    pub(super) hub: Hub,
    pub(super) past: Vec<Entry>,
    /// What is looked for among them.
    pub(super) hunt: Hunt,
    /// There are no older commits.
    pub(super) past_ends: bool,
    /// How many commits were not sent when the list was last wanted below a clean tree.
    past_ahead: u32,
    pub(super) brought: Brought,
    /// What a chat of the folder did itself, and whether that is being read.
    pub(super) told: Option<Told>,
    pub(super) telling: bool,
    /// It has to be read once more after that.
    pub(super) tell_again: bool,
    /// When it was read last, and how long that took.
    pub(super) tells: Option<(Instant, Duration)>,
    /// The look that is under way was asked for by somebody, or by a change.
    pub(super) eager: bool,
    /// When the remote was asked last, in this window.
    pub(super) asked: Option<i64>,
    pub(super) check: Option<Arc<Checked>>,
    /// The list that it is about: what is not committed, or the whole branch.
    pub(super) checked: Pane,
    pub(super) checking: bool,
    /// The check runs after every turn.
    pub(super) auto: bool,
    /// A review looks at the open file only.
    pub(super) narrowed: bool,
    pub(super) focus: Focus,
    /// How far the list is scrolled, and its height once that is known.
    pub(super) offset: f32,
    pub(super) view: f32,
}

/// All of a list, some of it or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    All,
    Some,
    None,
}

impl Repo {
    pub fn changes(&self) -> &[Change] {
        self.status.as_ref().map_or(&[], |s| &s.changes)
    }
    pub(super) fn change(&self, path: &str) -> Option<&Change> {
        self.changes().iter().find(|c| c.path == path)
    }
    pub(super) fn takes(&self, path: &str) -> bool {
        !self.left_out.contains(path)
    }
    /// The files of the next commit.
    pub(super) fn chosen(&self) -> impl Iterator<Item = &Change> {
        self.changes().iter().filter(|c| self.takes(&c.path))
    }
    pub(super) fn part(&self) -> Part {
        match self.chosen().count() {
            0 => Part::None,
            n if n == self.changes().len() && self.splits.is_empty() => Part::All,
            _ => Part::Some,
        }
    }
    /// How many of the files that share a row go into the commit.
    pub(super) fn part_of(&self, fold: &order::Fold) -> Part {
        let files = &self.changes()[fold.files.clone()];
        match files.iter().filter(|c| self.takes(&c.path)).count() {
            0 => Part::None,
            n if n == files.len() => Part::All,
            _ => Part::Some,
        }
    }
    pub(super) fn tick_fold(&mut self, folder: &str) {
        let Some(fold) = self.order.fold(folder) else {
            return;
        };
        let all = self.part_of(fold) == Part::All;
        let files = self.changes()[fold.files.clone()].iter();
        for path in files.map(|c| c.path.clone()).collect::<Vec<_>>() {
            if all {
                self.left_out.insert(path);
            } else {
                self.left_out.remove(&path);
            }
        }
    }
    pub(super) fn fold(&mut self, folder: &str) {
        self.order.turn(folder);
        self.lay()
    }
    fn lay(&mut self) {
        let status = self.status.as_deref();
        let (changes, cut) = status.map_or((&[][..], false), |s| (&s.changes, s.truncated));
        self.order.lay(changes, cut)
    }
    pub(super) fn tick(&mut self, path: String) {
        // With some of its blocks ticked, all of it goes in.
        if self.splits.remove(&path).is_none() && !self.left_out.remove(&path) {
            self.left_out.insert(path);
        }
    }
    pub(super) fn tick_all(&mut self) {
        self.left_out = match self.part() {
            Part::All => self.changes().iter().map(|c| c.path.clone()).collect(),
            _ => HashSet::new(),
        };
        self.splits.clear()
    }
    /// The name of a file for commands that run in the folder of the project.
    /// None for a file outside of it.
    pub(super) fn own<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(self.below.as_str())
    }
    /// The same from the folder of the project on, also when the repository lies below it.
    pub(super) fn inside(&self, path: &str) -> Option<String> {
        self.own(path).map(|own| format!("{}{own}", self.outer))
    }
    /// The file as it is called from there, wherever it is.
    pub(super) fn called(&self, path: &str) -> String {
        match self.inside(path) {
            Some(own) => own,
            None => "../".repeat(self.below.matches('/').count()) + path,
        }
    }
    /// What was thrown away last and can come again.
    pub(super) fn returns_next(&self) -> Option<String> {
        match self.far {
            true => Some(self.thrown.clone()).filter(|name| !name.is_empty()),
            false => self.bin.title(),
        }
    }
    /// The latest commits belong below the word that nothing changed, and are missing or old.
    pub(super) fn past_due(&mut self) -> bool {
        let oid = self.status.as_ref().map(|s| s.oid.clone());
        let clean = self.pane == Pane::Changes && self.changes().is_empty();
        let Some(oid) = oid.filter(|oid| clean && !oid.is_empty()) else {
            return false;
        };
        // They are not those that somebody looked for in the history.
        if !self.hunt.asked.empty() {
            self.hunt = Hunt::default();
            self.past.clear();
            self.past_ends = false
        }
        // A push changes nothing but the marks of what was not sent.
        let ahead = self.status.as_ref().map_or(0, |s| s.ahead);
        let same = std::mem::replace(&mut self.past_ahead, ahead) == ahead;
        !same || self.past.first().is_none_or(|top| top.id != oid)
    }
    /// The file or commit after the open one, or before it.
    pub(super) fn neighbour(&self, down: bool) -> Option<Side> {
        if self.pane == Pane::Chat {
            let rows = self.own_sides();
            let next = match rows.iter().position(|side| *side == self.side) {
                None => 0,
                Some(i) if down => i + 1,
                Some(i) => i.checked_sub(1)?,
            };
            return rows.into_iter().nth(next);
        }
        let rows: Vec<&str> = match self.pane {
            Pane::Changes if !self.lists_past() => {
                let rows = self.order.files();
                rows.map(|i| self.changes()[i].path.as_str()).collect()
            }
            Pane::Changes | Pane::Past => self.past.iter().map(|e| e.id.as_str()).collect(),
            Pane::Whole => {
                let files = self.brought.files().iter();
                files.map(|f| f.path.as_str()).collect()
            }
            Pane::Chat => Vec::new(),
        };
        let open = match &self.side {
            Side::File(name) | Side::Commit(name) | Side::Part(name) => {
                rows.iter().position(|r| r == name)
            }
            _ => None,
        };
        let next = match open {
            None => 0,
            Some(i) if down => i + 1,
            Some(i) => i.checked_sub(1)?,
        };
        let name = (*rows.get(next)?).to_owned();
        Some(match self.pane {
            Pane::Changes if !self.lists_past() => Side::File(name),
            Pane::Changes | Pane::Past | Pane::Chat => Side::Commit(name),
            Pane::Whole => Side::Part(name),
        })
    }
    /// What a wide page shows by itself: everything that somebody would read, or
    /// the file when it is only one. A file with a conflict comes before all
    /// others. Without changes it is the last commit.
    pub(super) fn first(&self) -> Option<Side> {
        if self.pane != Pane::Changes {
            return self.neighbour(true).filter(|_| self.side == Side::Nothing);
        }
        if !matches!(self.side, Side::Nothing | Side::Commit(_)) {
            return None;
        }
        if let Some(change) = self.changes().first() {
            let alone = self.changes().iter().filter(|c| order::reads(c)).count() == 1;
            // Another computer has not sent them.
            let apart = self.far && self.all.is_none();
            let file = change.kind == Kind::Conflict || alone || apart;
            return Some(if file {
                Side::File(change.path.clone())
            } else {
                Side::All
            });
        }
        let id = &self.status.as_ref()?.oid;
        // Somebody reads an older one. It stays until there is a new one.
        let known = self.past.first().is_some_and(|top| top.id == *id);
        let reads = |id: &String| known && self.past.iter().any(|e| e.id == *id);
        let last = Side::Commit(id.clone());
        let stays = matches!(&self.side, Side::Commit(id) if reads(id));
        (!id.is_empty() && !stays && self.side != last).then_some(last)
    }
    /// Closes an answer or an output. Gives what a wide page shows instead:
    /// what was open before it, if that is still in the list.
    pub(super) fn close(&mut self) -> Option<Side> {
        let back = self.back.clone();
        self.turn(Side::Nothing);
        let there = match (&back, self.pane) {
            (Side::All, Pane::Changes) => !self.changes().is_empty(),
            (Side::File(path), Pane::Changes) => self.change(path).is_some(),
            (Side::Commit(id), Pane::Changes | Pane::Past) => {
                self.lists_past() && self.past.iter().any(|e| e.id == *id)
            }
            (Side::Part(path), Pane::Whole) => self.brought.file(path).is_some(),
            (side, Pane::Chat) => self.owns(side),
            _ => false,
        };
        if there { Some(back) } else { self.first() }
    }
    /// Turns to something else. True when it was not open before.
    pub(super) fn turn(&mut self, side: Side) -> bool {
        self.target = None;
        // What a finding led to is no place to come back to.
        let led = self.trail.take().is_some();
        let other = self.side != side;
        if other {
            let old = std::mem::replace(&mut self.side, side);
            if matches!(
                old,
                Side::All | Side::File(_) | Side::Commit(_) | Side::Part(_)
            ) && !led
            {
                self.back = old
            }
            self.sheet = None;
            self.shown = sheet::LINES;
            self.wider.clear()
        }
        // A finding can be in a file that shares a closed row with others.
        if let Side::File(path) = &self.side
            && let Some(at) = self.changes().iter().position(|c| c.path == *path)
            && let Some(folder) = self.order.hides(at).map(|fold| fold.folder.clone())
        {
            self.fold(&folder)
        }
        other
    }
    /// The branch that stands on the button for the commit, which goes there or nowhere.
    /// Empty: none is open. A host that tells only names does not tell it for sure.
    pub(super) fn on(&self) -> Option<String> {
        let status = self.status.as_ref().filter(|_| !self.bare)?;
        Some(status.branch().unwrap_or_default().to_owned())
    }
    /// Why nothing can be committed now.
    pub(super) fn hindrance(&self) -> Option<&'static str> {
        let same = |old: &str| self.message.text().trim() == old.trim();
        let form = if self.message.text().trim().is_empty() {
            Some("Önce bir mesaj yaz")
        } else if self.branch.as_ref().is_some_and(|b| b.trim().is_empty()) {
            Some("Yeni dalın adını yaz")
        } else if self.part() == Part::None && self.amend.as_ref().is_some_and(|a| same(&a.old)) {
            Some("Mesajı değiştir ya da dosya seç")
        } else {
            None
        };
        self.blocked().or(form)
    }
    /// The same, whatever stands in the form.
    pub(super) fn blocked(&self) -> Option<&'static str> {
        Some(if self.run.is_some() {
            "Önce süren Git işlemi bitmeli"
        } else if self.changes().iter().any(|c| c.kind == Kind::Conflict) {
            "Önce çakışmaları çöz"
        } else if self.status.as_ref().is_some_and(|s| s.operation.is_some()) {
            "Önce yarım kalan işlemi bitir"
        } else if self.part() == Part::None && self.amend.is_none() {
            "En az bir dosya seç"
        } else {
            return None;
        })
    }
    pub(super) fn say(&mut self, what: What, result: Result<Done, Failure>) {
        self.last = Some(Last::new(what, result))
    }
    /// Notes what Git saw. The open file closes when it no longer differs.
    pub(super) fn see(&mut self, result: Result<Seen, String>) {
        // Before a look that failed takes the list away.
        self.shut = self.shut_now();
        match result {
            Ok(Seen {
                status,
                below,
                aside,
            }) => {
                self.shut_no_more(&status);
                self.left_out
                    .retain(|path| status.changes.iter().any(|c| c.path == *path));
                // More files of such a folder come into the list when there is room for them,
                // or when a program writes them. They stay out with the others.
                let shut = |c: &&Change| self.shut.iter().any(|dir| lies_in(&c.path, dir));
                let more = status.changes.iter().filter(|c| c.is_new()).filter(shut);
                self.left_out.extend(more.map(|c| c.path.clone()));
                self.trouble.clear();
                self.status = Some(status);
                self.split_look();
                self.below = below;
                // Another computer tells of it apart from the list.
                if !self.far {
                    self.aside = aside.map(|aside| (*aside).into())
                }
                self.mend_check()
            }
            Err(e) => {
                self.status = None;
                self.trouble = e
            }
        }
        self.lay();
        let gone = match &self.side {
            Side::File(path) => self.change(path).is_none(),
            Side::All => self.changes().is_empty(),
            _ => false,
        };
        if gone {
            self.turn(Side::Nothing);
        }
    }
    /// One that is not in the list now may be built again, so only a tick ends it.
    fn shut_now(&self) -> HashSet<String> {
        let new = || self.changes().iter().filter(|c| c.is_new());
        let brought = new().filter(|c| !c.within.is_empty());
        let mut folders = self.shut.clone();
        folders.extend(brought.map(|c| c.within.clone()));
        folders.retain(|dir| !new().any(|c| lies_in(&c.path, dir) && self.takes(&c.path)));
        folders
    }
    /// A folder that somebody has committed elsewhere is one like any other: what was new in
    /// it is not new any more. One that was only emptied went away without a commit, and a
    /// list that is cut does not tell.
    fn shut_no_more(&mut self, now: &Status) {
        let known = self.status.as_ref();
        let Some(old) = known.filter(|old| old.oid != now.oid && !now.truncated) else {
            return;
        };
        let new = now.changes.iter().filter(|c| c.is_new());
        let new: HashSet<_> = new.map(|c| c.path.as_str()).collect();
        self.shut.retain(|dir| {
            let inside = |c: &&Change| c.is_new() && lies_in(&c.path, dir);
            let mut before = old.changes.iter().filter(inside).peekable();
            before.peek().is_none() || before.any(|c| new.contains(c.path.as_str()))
        })
    }
    /// A block of this file can be taken back. What is staged or new has no
    /// older version on disk to return to, and the numbers of the blocks are
    /// the same only while nothing is staged.
    pub(super) fn undoes(&self, change: &Change) -> bool {
        let plain = change.kind == Kind::Modified && change.unstaged && !change.staged;
        plain && !self.bare && self.own(&change.path).is_some()
    }
}

fn lies_in(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
impl Repo {
    /// A repository with these changed files.
    pub(crate) fn of(names: &[&str]) -> Self {
        tests::repo(names)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::git::status::{Head, Operation};

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            from: String::new(),
            kind,
            staged: false,
            unstaged: true,
            added: Some(1),
            removed: Some(0),
            bulk: None,
            within: String::new(),
        }
    }
    fn seen(below: &str, changes: Vec<Change>) -> Seen {
        let status = Status {
            root: "/depo".into(),
            head: Head::Branch("main".into()),
            oid: "a".repeat(40),
            upstream: None,
            gone: false,
            ahead: 0,
            behind: 0,
            remote: None,
            default: true,
            operation: None,
            changes,
            truncated: false,
        };
        Seen::new(status, below.into())
    }
    pub(super) fn repo(names: &[&str]) -> Repo {
        let mut repo = Repo::default();
        let changes = names.iter().map(|n| change(n, Kind::Modified)).collect();
        repo.see(Ok(seen("", changes)));
        repo
    }

    #[test]
    fn a_new_file_joins_the_commit_and_one_that_was_left_out_stays_out() {
        let mut r = repo(&["a", "b"]);
        assert_eq!(r.part(), Part::All);
        r.tick("b".into());
        assert_eq!(r.part(), Part::Some);
        let changes = ["a", "b", "c"].map(|n| change(n, Kind::Modified));
        r.see(Ok(seen("", changes.to_vec())));
        let chosen = |r: &Repo| -> Vec<String> { r.chosen().map(|c| c.path.clone()).collect() };
        assert_eq!(chosen(&r), ["a", "c"]);
        // A file that went away and came back is a new change.
        r.see(Ok(seen("", vec![change("a", Kind::Modified)])));
        r.see(Ok(seen("", changes.to_vec())));
        assert_eq!(r.part(), Part::All);
        r.tick_all();
        assert_eq!(r.part(), Part::None);
        r.tick("a".into());
        assert_eq!(chosen(&r), ["a"]);
        r.tick_all();
        assert_eq!(r.part(), Part::All);
    }

    #[test]
    fn a_new_folder_that_was_left_out_stays_out_with_all_that_comes() {
        let brought = |name: &str| Change {
            within: "node_modules".into(),
            ..change(&format!("node_modules/{name}"), Kind::Untracked)
        };
        let look = |names: &str| {
            let own = ["a.rs", "node_modules.txt"].map(|n| change(n, Kind::Untracked));
            let own = own.into_iter().take(1 + usize::from(names.len() > 7));
            Ok(seen("", names.split(' ').map(brought).chain(own).collect()))
        };
        let mut r = Repo::default();
        r.see(look("a b c d"));
        r.tick_fold("node_modules");
        let chosen = |r: &Repo| -> Vec<String> { r.chosen().map(|c| c.path.clone()).collect() };
        assert_eq!(chosen(&r), ["a.rs"]);
        r.see(look("a b c d e f"));
        assert_eq!(chosen(&r), ["a.rs", "node_modules.txt"]);
        // Also after a look that failed.
        r.see(Err("Git yanıt vermedi.".into()));
        r.see(look("a b g h i"));
        assert_eq!(chosen(&r), ["a.rs", "node_modules.txt"]);
        // A folder of which something is taken says nothing about what comes.
        r.tick("node_modules/a".into());
        r.see(look("a b g h i j"));
        assert_eq!(chosen(&r)[2..], ["node_modules/a", "node_modules/j"]);
    }

    /// A look at a changed file and these new ones of a folder, which may be told as a whole.
    fn built(names: &str, whole: bool) -> Result<Seen, String> {
        let brought = |name: &str| Change {
            within: if whole { "dist" } else { "" }.into(),
            ..change(&format!("dist/{name}"), Kind::Untracked)
        };
        let known = ["a.rs", "dist/eski"].map(|n| change(n, Kind::Modified));
        let new = names.split_whitespace().map(brought);
        Ok(seen("", new.chain(known).collect()))
    }

    #[test]
    fn a_folder_that_was_left_out_stays_out_when_it_is_built_again() {
        let mut r = Repo::default();
        r.see(built("a b c d", true));
        r.tick_fold("dist");
        // It is emptied first and fills again. Few files are not told as a folder.
        for (names, whole) in [("", false), ("", false), ("a", false), ("a b c d e", true)] {
            r.see(built(names, whole));
            assert_eq!(r.chosen().count(), 2, "{names}");
        }
    }

    #[test]
    fn a_choice_about_a_folder_outlives_a_look_that_fails() {
        let mut r = Repo::default();
        r.see(built("a b c d", true));
        r.tick_fold("dist");
        r.see(built("a b c d", true));
        for (names, count) in [("a b c d e", 7), ("a b c d e f", 2)] {
            r.tick_fold("dist");
            r.see(Err("Git yanıt vermedi.".into()));
            r.see(built(names, true));
            assert_eq!(r.chosen().count(), count, "{names}");
        }
    }

    #[test]
    fn a_folder_that_was_committed_elsewhere_is_one_like_any_other() {
        let commit = |id: &str, names: &str, cut: bool| {
            let mut seen = built(names, false).unwrap();
            let status = Arc::get_mut(&mut seen.status).unwrap();
            (status.oid, status.truncated) = (id.repeat(40), cut);
            Ok(seen)
        };
        let after = |looks: Vec<Result<Seen, String>>| {
            let mut r = Repo::default();
            r.see(built("a b c d", true));
            r.tick_fold("dist");
            looks.into_iter().for_each(|look| r.see(look));
            r.chosen().count()
        };
        // What is new in it since then may be there at the same look.
        assert_eq!(after(vec![commit("b", "e", false)]), 3);
        let known = vec![commit("b", "", false), commit("b", "e", false)];
        assert_eq!(after(known), 3);
        // The commit was about something else.
        assert_eq!(after(vec![commit("b", "d e", false)]), 2);
        let emptied = vec![built("", false), commit("b", "", false)];
        let filled = || std::iter::once(commit("b", "a b e", false));
        assert_eq!(after(emptied.into_iter().chain(filled()).collect()), 2);
        // Its files had no room in the list, or Git was too slow to name them.
        let cut = std::iter::once(commit("b", "", true));
        assert_eq!(after(cut.chain(filled()).collect()), 2);
    }

    #[test]
    fn a_file_is_called_the_way_the_project_sees_it() {
        let mut r = repo(&["a"]);
        assert_eq!(r.own("src/a.rs"), Some("src/a.rs"));
        r.see(Ok(seen(
            "web/ön yüz/",
            vec![change("web/a", Kind::Modified)],
        )));
        assert_eq!(r.own("web/ön yüz/a.ts"), Some("a.ts"));
        assert_eq!(r.called("web/ön yüz/a.ts"), "a.ts");
        assert_eq!(r.own("web/a"), None);
        assert_eq!(r.called("web/a"), "../../web/a");
        // Taking a block back is a command of the project folder.
        assert!(!r.undoes(&change("web/a", Kind::Modified)));
        assert!(r.undoes(&change("web/ön yüz/a.ts", Kind::Modified)));
        assert!(!r.undoes(&change("web/ön yüz/a.ts", Kind::Untracked)));
        let staged = Change {
            staged: true,
            ..change("web/ön yüz/a.ts", Kind::Modified)
        };
        assert!(!r.undoes(&staged));
    }

    #[test]
    fn the_button_says_what_is_missing_for_a_commit() {
        let mut r = repo(&["a", "b"]);
        assert_eq!(r.hindrance(), Some("Önce bir mesaj yaz"));
        r.message = Content::with_text("  \n ");
        assert_eq!(r.hindrance(), Some("Önce bir mesaj yaz"));
        r.message = Content::with_text("Düzelt");
        assert_eq!(r.hindrance(), None);
        r.branch = Some(" ".into());
        assert_eq!(r.hindrance(), Some("Yeni dalın adını yaz"));
        r.branch = None;
        r.tick_all();
        assert_eq!(r.hindrance(), Some("En az bir dosya seç"));
        r.tick_all();
        r.see(Ok(seen("", vec![change("a", Kind::Conflict)])));
        assert_eq!(r.hindrance(), Some("Önce çakışmaları çöz"));
        let mut half = seen("", vec![change("a", Kind::Modified)]);
        Arc::get_mut(&mut half.status).unwrap().operation = Some(Operation::Merge);
        r.see(Ok(half));
        assert_eq!(r.hindrance(), Some("Önce yarım kalan işlemi bitir"));
    }

    #[test]
    fn the_keys_walk_through_the_list_and_stop_at_its_ends() {
        let mut r = repo(&["a", "b"]);
        let file = |name: &str| Some(Side::File(name.into()));
        assert_eq!(r.neighbour(true), file("a"));
        assert!(r.turn(Side::File("a".into())));
        assert_eq!(r.neighbour(false), None);
        assert_eq!(r.neighbour(true), file("b"));
        r.turn(Side::File("b".into()));
        assert_eq!(r.neighbour(true), None);
        assert_eq!(r.neighbour(false), file("a"));
        // By itself the page opens a file that needs somebody.
        let mut torn = repo(&["a", "b"]);
        let changes = vec![change("a", Kind::Modified), change("b", Kind::Conflict)];
        torn.see(Ok(seen("", changes)));
        assert_eq!(torn.first(), file("b"));
        assert_eq!((torn.torn(), torn.halted()), (1, true));
        assert_eq!(torn.unsolved(), file("b"));
        torn.turn(Side::File("b".into()));
        assert_eq!(torn.unsolved(), None);
        torn.turn(Side::Output);
        assert_eq!(torn.first(), None);
        torn.turn(Side::Nothing);
        torn.see(Ok(seen("", Vec::new())));
        let commit = Side::Commit("a".repeat(40));
        assert_eq!(torn.first(), Some(commit.clone()));
        torn.turn(commit);
        assert_eq!(torn.first(), None);
        // A new change takes the place of the commit.
        torn.see(Ok(seen("", vec![change("c", Kind::Added)])));
        assert_eq!(torn.first(), file("c"));
        // The open file was committed elsewhere.
        r.see(Ok(seen("", vec![change("a", Kind::Modified)])));
        assert_eq!(r.side, Side::Nothing);
        assert_eq!(Repo::default().neighbour(true), None);
    }
}
