//! The page of a project on another computer. It is the same page, but that
//! computer is asked for everything on it. Commits are made and sent there.
use super::{
    Call, Pane, Repo, Side,
    look::keep_past,
    repo::Seen,
    sheet::{self, Sheet, hollow},
    split,
    state::{Mood, Way, plea, state},
    view::stripe,
    whole::Brings,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Tab},
    diff::{self, File},
    fit::fit,
    kit::{Look, empty, press, tip},
    navigation::tool,
    palette::{Level, Move},
    ssh::Target,
    theme::Ink,
    view::{El, glyph, small},
    work::Git,
};
use huddlemux_core::git::{
    Checked,
    status::{Bulk, Change, Head, Kind, Status},
    wire::View,
};
use huddlemux_core::remote::bridge::work::{COMMITS, MINE};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{container, row, tooltip},
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

pub(super) const THERE: &str = "Dosyalar ve commit’ler bu bilgisayarda.";
const LOOK: &str = "/git --all";
/// The same without the lines, for an Ortak there that gives up when there are too many.
const NAMES: &str = "/git status";
const APART: &str = "Farkların hepsi birden gelmedi. Dosyaları soldan tek tek aç.";
pub(super) const LOG: &str = "/git log";
const UNKNOWN: &str = "Bu sohbetin kaydı uzak bilgisayarda okunamadı.";

fn typed(line: String) -> Value {
    json!({"action":"command","line":line})
}

/// A click on a cached file does not go through ssh_work, but still replaces
/// earlier navigation. Only the local copy of the in-flight request is marked.
fn cached(tab: &mut Tab) {
    let Some(link) = tab.ssh.as_mut() else { return };
    let navigation = |v: &Value| {
        matches!(v["action"].as_str(), Some("file" | "show" | "jump"))
            || v["line"].as_str().and_then(|s| s.split_whitespace().next()) == Some("/diff")
    };
    if link.working && navigation(&link.sent) {
        link.sent["superseded"] = json!(true);
    }
    if link
        .next
        .as_ref()
        .is_some_and(|(command, git)| *git && navigation(command))
    {
        link.next = None;
    }
}
/// The side that a request was about, unless it was typed.
fn about(sent: &Value, repo: &Repo) -> Option<Side> {
    let word = |key: &str| sent[key].as_str().unwrap_or_default();
    match word("action") {
        "file" => Some(Side::File(word("path").into())),
        "show" => Some(Side::Commit(word("commit").into())),
        "jump" => Some(Side::File(word("file").into())),
        _ => {
            let name = word("line").strip_prefix("/diff --all ")?.trim();
            let own = format!("{}{name}", repo.below);
            let mut names = [name, &own].into_iter();
            let known = names.find(|name| repo.change(name).is_some());
            known.map(|name| Side::File(name.into()))
        }
    }
}
/// What is left to do there, as a message to an assistant.
fn wish(s: &Status) -> Option<String> {
    let words = match (s.changes.is_empty(), s.ahead, s.behind) {
        _ if plea(s).is_some() => return plea(s),
        (false, ..) if s.remote.is_some() => "Değişiklikleri commit et ve gönder.",
        (false, ..) => "Değişiklikleri commit et.",
        (true, 1.., 0) if s.remote.is_some() => "Commit’leri gönder.",
        (true, 0, 1..) => "Uzaktaki yeni commit’leri al.",
        _ => return None,
    };
    Some(words.into())
}
/// How the branch stands, and whether that needs attention.
fn standing(repo: &Repo, s: &Status) -> (Mood, String) {
    let tied = s.upstream.is_some();
    match &s.head {
        Head::Detached(_) if repo.bare => (Mood::Care, "Hiçbir dalda değil.".into()),
        // Whether there is a remote repository is not known.
        Head::Branch(_) if repo.bare && !tied => (Mood::Calm, THERE.into()),
        Head::Branch(_) if s.operation.is_none() && s.remote.is_none() && !tied => {
            (Mood::Note, "Uzak depo bağlı değil.".into())
        }
        _ => {
            let state = state(s);
            (state.mood, state.words)
        }
    }
}

impl Tab {
    /// The lines of this file, when the last look at the project brought them.
    fn held(&self, path: &str) -> Option<File> {
        // Only here the lines are the same that the other computer would send.
        let plain = |c: &Change| matches!(c.kind, Kind::Modified | Kind::Untracked);
        let plain = self.far.change(path).is_some_and(plain);
        let lines = self.far.lines.as_ref().filter(|_| plain)?;
        let file = lines.files.iter().find(|f| f.path == path);
        // One without lines may only have been too long to come along.
        file.filter(|f| !f.hunks.is_empty()).cloned()
    }
    /// An open answer is older than what the user has just changed there. It gives way to
    /// the next look.
    pub(crate) fn outdate(&mut self) {
        let changed = self.ssh.as_ref().is_some_and(Target::changed);
        let open = self.far.side == Side::Report(self.id) && self.git.selection.is_none();
        if changed && open {
            self.far.turn(Side::Nothing);
        }
    }
    /// An answer ends with the connection, or goes along to a chat with another assistant.
    /// Its place is free then.
    fn clear_away(&mut self) {
        // Each of them names the branch, or has lines to choose from.
        let gone = self.git.status.is_empty() && self.git.selection.is_none();
        if gone && self.far.side == Side::Report(self.id) {
            self.far.turn(Side::Nothing);
        }
    }
}
/// What a computer up to 0.9.3 does not tell: it sends names, and the lines of the files that
/// Git knows. A name without lines is a new file.
fn learn(view: &mut View, files: &[File]) {
    let files: HashMap<_, _> = files.iter().map(|f| (f.path.as_str(), f)).collect();
    for change in &mut view.status.changes {
        let Some(file) = files.get(change.path.as_str()) else {
            change.kind = Kind::Untracked;
            let pdf = change.path.to_ascii_lowercase().ends_with(".pdf");
            change.bulk = pdf.then_some((Bulk::Pdf, 0));
            continue;
        };
        change.kind = match file.change {
            diff::Change::Created => Kind::Added,
            diff::Change::Deleted => Kind::Deleted,
            diff::Change::Edited | diff::Change::Moved => Kind::Modified,
        };
        if !file.hunks.is_empty() {
            (change.added, change.removed) = (Some(file.added), Some(file.removed))
        }
    }
}
impl App {
    /// The repository on the page, wherever it is.
    pub(super) fn shown_repo(&self) -> Option<&Repo> {
        let t = self.current();
        if t.ssh.is_some() {
            Some(&t.far)
        } else {
            self.repo()
        }
    }
    /// The part of the Git page that is open.
    pub(crate) fn shown_pane(&self) -> Option<Pane> {
        self.shown_repo().map(|repo| repo.pane)
    }
    pub(super) fn shown_mut(&mut self) -> Option<&mut Repo> {
        if self.current().ssh.is_some() {
            return Some(&mut self.tab().far);
        }
        let dir = self.git_folder()?;
        self.repos.get_mut(&dir)
    }
    /// What the user does on the page of a chat that runs elsewhere.
    pub(super) fn far_click(&mut self, call: Call) -> Task<Msg> {
        if self.current().ssh.is_none() {
            return Task::none();
        }
        let wide = self.git_wide();
        let id = self.current().id;
        let repo = &mut self.tab().far;
        let command = match call {
            Call::Look | Call::Pulse => return self.far_look(),
            Call::Pane(pane) => {
                let mut top = Task::none();
                if repo.pane != pane {
                    repo.pane = pane;
                    repo.turn(Side::Nothing);
                    repo.offset = 0.;
                    top = self.list_top()
                }
                return Task::batch([top, self.far_look()]);
            }
            Call::Open(path) => return self.far_show(Side::File(path)),
            Call::All => return self.far_show(Side::All),
            Call::Commit(id) => return self.far_show(Side::Commit(id)),
            Call::Part(path) => return self.far_show(Side::Part(path)),
            Call::Next(down) => {
                let side = repo.neighbour(down);
                return side.map_or_else(Task::none, |side| self.far_show(side));
            }
            Call::Find(path, line) => return self.find_line(path, line),
            Call::Found(down) => return self.find_next(down),
            Call::Close => {
                if let Some(y) = repo.returns() {
                    return sheet::to(y);
                }
                let side = repo.close().filter(|_| wide);
                return side.map_or_else(Task::none, |side| self.far_show(side));
            }
            Call::Undo(block) => {
                let Side::File(path) = &repo.side else {
                    return Task::none();
                };
                let Some(own) = repo.own(path) else {
                    return Task::none();
                };
                typed(format!("/undo -h {} {own}", block + 1))
            }
            Call::Branches => {
                return self.palette_event(Move::Open(Level::Branches, String::new()));
            }
            Call::Merge => return self.palette_event(Move::Open(Level::Merge, String::new())),
            Call::Switch(name, new) => return self.road_to(&name, new),
            Call::Take(from) => return self.road_in(from),
            Call::CheckWhole => return repo.checks_whole(),
            Call::Check => {
                repo.leaves_whole();
                match &repo.side {
                    Side::File(path) if repo.narrowed => typed(format!("/review --all {path}")),
                    _ => typed("/review --all".into()),
                }
            }
            Call::Auto(on) => {
                let word = if on { "on" } else { "off" };
                typed(format!("/review auto {word}"))
            }
            // A failure has more to tell than how the branch stands.
            Call::Hand if repo.last.as_ref().is_some_and(|last| last.failed) => {
                return self.hand_over();
            }
            Call::Hand => {
                let words = repo.status.as_deref().and_then(wish);
                let words = words.map(|words| self.placed(&words));
                return words.map_or_else(Task::none, |words| self.add_to_message(&words));
            }
            Call::Report => {
                repo.turn(Side::Report(id));
                return Task::none();
            }
            Call::Dismiss => {
                let t = self.tab();
                t.git_error.clear();
                t.notice.clear();
                t.far.last = None;
                return match t.far.side == Side::Output {
                    true => self.far_click(Call::Close),
                    false => Task::none(),
                };
            }
            Call::Solve(act) => {
                let dir = self.git_place();
                return dir.map_or_else(Task::none, |dir| self.solve(dir, act));
            }
            _ => return Task::none(),
        };
        self.ssh_work(command, true)
    }
    /// Why no commit can be opened there.
    fn far_shut(&self) -> Option<String> {
        let link = self.ssh_link().filter(|l| !l.knows(COMMITS))?;
        Some(link.behind("commit’lerin içini gösteremiyor"))
    }
    /// Asks what the open list shows.
    pub(crate) fn far_look(&mut self) -> Task<Msg> {
        self.tab().clear_away();
        let shut = self.far_shut();
        let deeds = self.has_deeds();
        let link = self.ssh_link().filter(|_| deeds);
        let tells = link.is_some_and(|l| l.knows(MINE));
        let old = link.filter(|_| !tells);
        let old = old.map(|l| l.behind("bir sohbetin neyi değiştirdiğini söyleyemiyor"));
        let id = self.current().id;
        let outer = self.outer();
        let repo = &mut self.tab().far;
        repo.outer = outer;
        if let Some(why) = old {
            repo.tell(id, Err(why))
        }
        if let Some(why) = shut.as_ref().filter(|_| repo.pane == Pane::Whole) {
            repo.takes_whole(Err(why.clone()))
        }
        let pane = repo.pane;
        let since = repo.whole().map(|whole| whole.base.clone());
        // A host from before tells how the branch stands along with the commits.
        let able = self.far_able();
        let past = match pane == Pane::Past {
            true if !able => return self.far_past(0),
            true => self.far_past(0),
            false => Task::none(),
        };
        let lies = match able && self.git_there() {
            true => self.far_lies(),
            false => Task::none(),
        };
        let command = match since {
            Some(base) if pane == Pane::Whole && shut.is_none() => {
                json!({"action":"since","commit":base})
            }
            // What the chat did itself comes with the list.
            _ if tells => json!({"action":"command","line":LOOK,"mine":true}),
            _ => typed(LOOK.into()),
        };
        Task::batch([self.ssh_work(command, true), past, lies])
    }
    /// Looks by itself after a turn there. Nobody has pressed anything, so it comes after all
    /// that was asked for, and nothing is said when it cannot be done now.
    pub(crate) fn far_again(&mut self) -> Task<Msg> {
        let reached = self.ssh_link().is_some_and(crate::ssh::Link::reads_git);
        let t = self.tab();
        t.far.again = t.ssh.as_ref().is_some_and(Target::asks);
        // The commits of an older Ortak there are an answer that would cover another one.
        let covers = t.far.bare && t.far.pane == Pane::Past;
        if reached && !t.far.again && !t.busy && t.approval.is_none() && !covers {
            self.far_look()
        } else {
            Task::none()
        }
    }
    /// The same once an answer is here, if a turn has ended while it was on its way.
    pub(crate) fn far_due(&mut self, id: u64) -> Task<Msg> {
        let t = self.tabs.iter_mut().find(|t| t.id == id);
        let due = t.is_some_and(|t| std::mem::take(&mut t.far.again));
        if due && self.current().id == id && self.git_seen() {
            self.far_again()
        } else {
            Task::none()
        }
    }
    /// Turns to a file or a commit. The other computer is asked for its lines
    /// unless they came with the list.
    pub(super) fn far_show(&mut self, side: Side) -> Task<Msg> {
        let t = self.tab();
        if side == Side::All {
            let other = t.far.turn(side);
            if t.far.refresh_all {
                t.far.sheet = None;
                return self.far_look();
            }
            cached(t);
            t.far.sheet = Some(t.far.all.clone().ok_or_else(|| APART.into()));
            return if other { sheet::to(0.) } else { Task::none() };
        }
        let held = match &side {
            Side::File(path) => t.held(path),
            Side::Part(path) => t.far.brought.file(path).cloned(),
            _ => None,
        };
        let other = t.far.turn(side);
        let mut tasks = vec![self.reveal_row()];
        if other {
            tasks.push(sheet::to(0.))
        }
        let asks = held.as_ref().is_none_or(|file| self.far_parts(file));
        let repo = &mut self.tab().far;
        // The boxes of what is open already stay until its lines are here again.
        if let Some(file) = held.filter(|_| !asks || repo.sheet.is_none()) {
            repo.sheet = Some(Ok(Arc::new(Sheet::of(file))))
        }
        if asks {
            tasks.push(self.far_read())
        } else {
            cached(self.tab())
        }
        Task::batch(tasks)
    }
    /// Some blocks of this file can go into a commit, so it has to be read alone: only that
    /// tells which lines are meant.
    fn far_parts(&self, file: &File) -> bool {
        let open = matches!(self.current().far.side, Side::File(_));
        open && file.hunks.len() > 1 && self.far_locked().is_none()
    }
    fn far_read(&mut self) -> Task<Msg> {
        if matches!(self.current().far.side, Side::Commit(_))
            && let Some(why) = self.far_shut()
        {
            self.tab().far.sheet = Some(Err(why));
            return Task::none();
        }
        let repo = &self.current().far;
        let command = match &repo.side {
            Side::File(path) if repo.bare => typed(format!("/diff --all {path}")),
            Side::File(path) => json!({"action":"file","path":path}),
            Side::Commit(id) if !repo.bare => json!({"action":"show","commit":id}),
            _ => return Task::none(),
        };
        self.ssh_work(command, true)
    }
    /// Takes an answer. Almost each of them brings the state of the repository
    /// along, so the list is never older than the lines beside it.
    pub(crate) fn far_answer(&mut self, id: u64, mut git: Git) -> Task<Msg> {
        let (wide, there, open) = (self.git_wide(), self.git_seen(), self.current().id == id);
        let page = self.git_there();
        let parts = open && self.far_locked().is_none();
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let nested = t.nested().map(str::to_owned);
        let Some(link) = &mut t.ssh else {
            return Task::none();
        };
        // It is about a repository that was left since.
        if link.sent["repo"].as_str() != nested.as_deref() {
            return Task::none();
        }
        // Whoever has left the page is not brought back. It looks again when it is opened.
        let here = link.asked_on_git();
        let front = open && (there || !here);
        let sent = std::mem::take(&mut link.sent);
        if sent["superseded"] == true {
            return Task::none();
        }
        let line = sent["line"].as_str().unwrap_or_default();
        let (all, log) = (line == LOOK, line == LOG);
        let look = all || line == NAMES;
        let since = sent["action"] == "since";
        // Something else was pressed since. Its own answer is on the way.
        let late = link.next.is_some();
        let repo = &mut t.far;
        repo.far = true;
        // The counts can stay the same even if every changed line is new.
        // Never mix a fresh file with an older aggregate or a staged patch.
        if sent["action"] == "file" || sent["action"] == "jump" || line.starts_with("/diff ") {
            repo.refresh_all |= repo.all.take().is_some();
            repo.lines = None;
        }
        let choosing = git.selection.is_some();
        let told = git.view.take().map(|view| *view);
        let told = told.or_else(|| (!choosing).then(|| View::plain(&git.status, &git.files)));
        if let Some(mut view) = told {
            if view.bare && all {
                learn(&mut view, &diff::read(&git.patch).0)
            } else if view.bare {
                for change in &mut view.status.changes {
                    if let Some(known) = repo.change(&change.path) {
                        *change = known.clone()
                    }
                }
            }
            if look {
                let sheet = || Sheet::together(&git.patch, git.cut, &view.status.changes);
                repo.refresh_all = false;
                repo.all = all.then(|| Arc::new(sheet()));
                repo.lines.clone_from(&repo.all)
            }
            repo.bare = view.bare;
            repo.auto = git.auto;
            if look || log || since {
                repo.brought.whole = view.whole
            }
            // Something may be looked for by now.
            if log && !view.bare && repo.hunt.asked.empty() {
                let skip = sent["skip"].as_u64().unwrap_or_default();
                repo.hunt.ends(false);
                keep_past(repo, skip as usize, view.past, !view.more)
            }
            repo.see(Ok(Seen::new(view.status, view.below)));
            if sent["mine"] == true {
                repo.tell(id, view.mine.unwrap_or_else(|| Err(UNKNOWN.into())))
            }
            if !since {
                repo.ends_whole();
            }
        }
        if late {
            return Task::none();
        }
        if front && !here {
            self.page = Page::Git
        }
        if since {
            return self.far_since(id, &sent, git, wide && front);
        }
        if let Some(side) = about(&sent, repo) {
            // Typed, or a finding was pressed: the file is in the other list.
            if matches!(side, Side::File(_)) && !repo.owns(&side) {
                repo.pane = Pane::Changes
            }
            // The lines that somebody waits for, maybe because of a finding.
            let known = (repo.side == side).then_some((repo.target, repo.trail));
            let (target, trail) = known.unwrap_or_default();
            repo.turn(side);
            repo.target = git.target.map(|line| line as u32).or(target);
            repo.trail = trail;
            let mut sheet = Sheet::told(&git);
            if let Side::File(path) = &repo.side
                && repo.change(path).is_some_and(|c| c.kind == Kind::Conflict)
            {
                sheet.files.iter_mut().for_each(|file| file.tear(None))
            }
            if let Side::File(path) = &repo.side
                && let Some(change) = repo.change(path).filter(|_| parts && !sheet.cut)
            {
                sheet.mark = split::mark(change, &sheet.files, &git.patch)
            }
            repo.sheet = Some(Ok(Arc::new(sheet)));
            let over = repo.split_check();
            let over = over.map_or_else(Task::none, |toast| self.toast(toast));
            return match front {
                true => Task::batch([over, self.reveal_line()]),
                false => over,
            };
        }
        // The same page as for a folder of this computer.
        if line.starts_with("/review") && git.scope == "--all" && !git.report.is_empty() {
            let mut check = Checked::of(&git.patch);
            check.only = (!git.file.is_empty()).then(|| git.file.clone());
            check.cut |= git.cut;
            repo.check = Some(Arc::new(check));
            repo.checked = Pane::Changes;
            repo.turn(Side::Check);
            // The lines of the files came along.
            let whole = git.file.is_empty();
            repo.lines = whole.then(|| Arc::new(Sheet::told(&git)));
            git.report.clear();
            t.answer(git);
            return if front { sheet::to(0.) } else { Task::none() };
        }
        // A look of the page itself takes no answer away that somebody reads, and none the
        // lines and questions that somebody is choosing.
        let kept = here || t.git.selection.is_some();
        let reading = look && kept && repo.side == Side::Report(id);
        // The commits are in the list now.
        if (!log || repo.bare) && !reading {
            if !look {
                repo.lines = None
            }
            t.answer(git)
        }
        let repo = &mut t.far;
        if !look && !log || log && repo.bare {
            let whole = line.split(' ').any(|word| word == "--branch");
            let unread = choosing && repo.turns_to_lines(whole);
            repo.turn(Side::Report(id));
            if !front {
                return Task::none();
            }
            let read = if unread {
                self.far_look()
            } else {
                Task::none()
            };
            return Task::batch([read, self.reveal_report()]);
        }
        if !front {
            return Task::none();
        }
        let told = match self.wanted() {
            Some(Ok(side)) => return self.far_show(side),
            Some(Err(told)) => told,
            None => Task::none(),
        };
        Task::batch([told, self.far_rest(wide, page)])
    }
    /// What the page or the panel shows after a look there.
    fn far_rest(&mut self, wide: bool, page: bool) -> Task<Msg> {
        let wish = match self.git_place() {
            Some(dir) => self.fulfil(dir),
            None => Task::none(),
        };
        let due = page && self.far_able() && self.tab().far.past_due();
        let past = if due { self.far_past(0) } else { Task::none() };
        Task::batch([wish, past, self.far_lines(wide, page)])
    }
    fn far_lines(&mut self, wide: bool, page: bool) -> Task<Msg> {
        let t = self.tab();
        let repo = &t.far;
        if let Some(side) = repo
            .first()
            .filter(|side| wide && (page || !side.committed()))
        {
            return self.far_show(side);
        }
        // The lines of what is open may be other ones now.
        if repo.side == Side::All {
            return self.far_show(Side::All);
        }
        let path = match &repo.side {
            Side::File(path) => path.clone(),
            // Its answer came after something else had been pressed.
            Side::Commit(_) if repo.sheet.is_none() => return self.far_read(),
            _ => return Task::none(),
        };
        let held = t.held(&path).filter(|file| !self.far_parts(file));
        match held {
            Some(file) => {
                self.tab().far.sheet = Some(Ok(Arc::new(Sheet::of(file))));
                Task::none()
            }
            None => self.far_read(),
        }
    }

    /// The request that has failed was one that the page can do something about.
    pub(crate) fn far_copes(&self, id: u64) -> bool {
        let t = self.current();
        let Some(link) = t.ssh.as_ref().filter(|_| t.id == id) else {
            return false;
        };
        let reached = self.ssh_link().is_some_and(|l| l.write && !l.pipe.closed());
        if link.sent["line"] == LOOK {
            return reached && link.next.is_none();
        }
        if link.sent["line"] == LOG {
            return t.far.pane == Pane::Past && t.far.past.is_empty() && !t.far.bare;
        }
        t.far.sheet.is_none() && about(&link.sent, &t.far).as_ref() == Some(&t.far.side)
    }
    /// Asks for the names alone when the lines were too much, and says at its place why a
    /// file cannot be shown.
    pub(crate) fn far_failed(&mut self, why: String) -> Task<Msg> {
        let there = self.git_seen();
        let tells = self.has_deeds() && self.ssh_link().is_some_and(|l| l.knows(MINE));
        let t = self.tab();
        let left = t.ssh.as_ref().is_some_and(|s| s.asked_on_git()) && !there;
        let sent = t.ssh.as_mut().map(|link| std::mem::take(&mut link.sent));
        if sent.as_ref().is_some_and(|sent| sent["line"] == LOG) {
            t.far.hunt.fails(why);
            return Task::none();
        }
        if sent.is_some_and(|sent| sent["line"] == LOOK) {
            return if left {
                Task::none()
            } else {
                let mut names = typed(NAMES.into());
                if tells {
                    names["mine"] = json!(true)
                }
                self.ssh_work(names, true)
            };
        }
        t.far.sheet = Some(Err(why));
        Task::none()
    }

    /// Takes what a branch brings there.
    fn far_since(&mut self, id: u64, sent: &Value, git: Git, wide: bool) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let repo = &mut t.far;
        let base = repo.whole().map(|whole| whole.base.as_str());
        if base == sent["commit"].as_str() {
            repo.takes_whole(Ok(Brings::new(Sheet::told(&git), &git.patch)));
        } else {
            // The branch or the main one has moved on.
            repo.brought.brings = None;
            repo.ends_whole();
            return if self.current().id == id && self.git_seen() {
                self.far_look()
            } else {
                Task::none()
            };
        }
        let first = repo.first().filter(|_| wide && repo.pane == Pane::Whole);
        first.map_or_else(Task::none, |side| self.far_show(side))
    }

    pub(super) fn far_page(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let Some(status) = &t.far.status else {
            if let Some(page) = self.choose_page(c) {
                return page;
            }
            if t.git_error.is_empty() {
                return hollow("clock", "Depo okunuyor…", "", c);
            }
            let again = press("Yeniden dene", Look::Outline, Some(Call::Look.into()));
            let more = self.far_blind().unwrap_or_default();
            return empty("warn", &t.git_error, more, Some(again), c);
        };
        self.standing_page(&t.far, status, self.far_strip(&t.far, status, c), c)
    }
    /// How the branch stands there, what runs, or how the last request ended.
    fn far_strip<'a>(&'a self, repo: &'a Repo, status: &'a Status, c: Ink) -> El<'a> {
        let t = self.current();
        let told = match (&*t.git_error, &*t.notice) {
            _ if repo.run.is_some() => None,
            ("", "") => None,
            ("", words) => Some(("info", c.muted, words)),
            (words, _) => Some(("warn", c.red, words)),
        };
        if let Some((sign, tone, words)) = told {
            let words = text(words)
                .size(13)
                .line_height(iced::Pixels(18.))
                .color(c.fg)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph);
            let close = tool("close", "Kapat", Call::Dismiss.into(), c);
            let bar = row![glyph(sign, tone, 16.), words, close].spacing(9);
            return stripe(bar, 6.);
        }
        // A computer that does the same as this one has the same line.
        if repo.run.is_some() || repo.last.is_some() || self.far_able() {
            return self.strip(repo, status, c);
        }
        let (mood, words) = standing(repo, status);
        let (sign, tone) = match mood {
            Mood::Calm | Mood::Note => ("info", c.muted),
            Mood::Care => ("warn", c.gold),
            Mood::Up | Mood::Down => ("info", c.fg),
        };
        let words = fit(words).size(13.).color(tone).width(Fill);
        // Only an assistant with tools can do it, and only one that may work there.
        let able = !t.chat.connection.api() && self.ssh_writable();
        let hand = wish(status).filter(|_| able).map(|_| {
            let button = press(self.hand_title(), Look::Outline, Some(Call::Hand.into()));
            tip(button, Way::Hand.hint(), tooltip::Position::Bottom)
        });
        stripe(row![glyph(sign, tone, 16.), words, hand].spacing(9), 14.)
    }
    /// Why nothing can be committed there from here, and what helps.
    pub(super) fn far_foot<'a>(&self, c: Ink) -> Option<El<'a>> {
        let why = self.old_wire(self.current().id).err()?;
        let shut = self.reached() && self.ssh_link().is_some_and(|l| !l.write);
        let open = shut.then(|| {
            let open = crate::ssh::message(crate::ssh::Ui::Grant(true));
            press("Yazmayı aç", Look::Outline, Some(open))
        });
        let words = match shut {
            true => "Buradan commit etmek için o bilgisayarda yazmayı aç.".to_owned(),
            false => why,
        };
        let words = container(small(words, c.muted)).width(Fill);
        let bar = row![words, open].spacing(10).align_y(Center);
        Some(container(bar).padding([10, 14]).into())
    }
}
/// The lines of an answer of another computer, for the right side.
impl Sheet {
    pub(super) fn of(file: File) -> Self {
        Self {
            files: vec![file],
            ..Self::default()
        }
    }
    fn told(git: &Git) -> Self {
        Self {
            files: diff::read(&git.patch).0,
            words: git.report.clone(),
            cut: git.cut,
            ..Self::default()
        }
    }
}
