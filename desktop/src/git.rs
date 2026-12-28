//! The page for Git: what changed in the project, a commit of it, and the way
//! to the remote and back. The chats of a folder share what is known about it.
mod amend;
mod away;
pub(crate) mod before;
pub(crate) mod below;
mod branches;
mod card;
mod check;
mod far;
mod finds;
mod join;
pub(crate) mod list;
mod look;
mod mine;
mod order;
mod panel;
mod past;
mod picker;
mod place;
mod repo;
mod report;
pub(crate) mod request;
mod reveal;
pub(crate) mod roads;
mod room;
mod run;
mod save;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod scribe;
pub(crate) mod sheet;
mod solve;
mod split;
mod state;
#[cfg(test)]
pub(crate) mod tests;
mod throw;
mod tie;
pub(crate) mod view;
mod whole;
pub(crate) mod wishes;

use crate::{
    app::{App, Msg, Page, blocking},
    palette::{Level, Move},
    toast::Toast,
};
pub use below::Below;
pub(crate) use below::inside;
use card::Plan;
use huddlemux_core::git::{
    Checked,
    branch::Branch,
    focus::Focus,
    log::{Entry, Whole},
    message::{self, Suggestion},
    mine::Mine,
    nested::Nested,
    write::{Done, Failure, PutAside, Source, Step, pull_request_page},
};
use iced::{Task, widget::text_editor};
pub(crate) use order::size as bytes;
pub(crate) use panel::{LIST as CHANGED, into_view};
pub use repo::Repo;
use repo::Seen;
pub use report::Of;
pub(crate) use report::asks;
use request::Ask;
pub use request::Forge;
use run::{Errand, What};
#[cfg(feature = "visual-test")]
pub use scenes::{MORE, SCENES};
use scribe::Pen;
pub use scribe::Scribe;
pub(crate) use sheet::LIST as PATCH;
use sheet::Sheet;
use solve::{Act, Solved};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
pub use view::{MENU_W, REVIEW_W};
use whole::{Asked, Brings};

pub(crate) const BUSY: &str = "Bu projede bir yanıt sürüyor. Dosyalar altından değişmesin diye önce bitmesini bekle ya da durdur.";
const NO_PAGE: &str =
    "Bu deponun pull request sayfası bilinmiyor. GitHub, GitLab ya da Bitbucket adresi gerekli.";

/// The left column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Changes,
    Past,
    /// What the branch brings to the main one.
    Whole,
    /// What the open chat did itself.
    Chat,
}
/// What stands at the right, or over the list in a narrow window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Nothing,
    /// Everything that is not committed, one file below the other.
    All,
    /// A file, by its path from the root of the repository.
    File(String),
    /// A commit, by its id.
    Commit(String),
    /// A file of what the branch brings.
    Part(String),
    /// What the last run printed.
    Output,
    /// What the local check found.
    Check,
    /// The answer to a typed command. It belongs to the chat with this id.
    Report(u64),
}

/// What a click asks for, and what the threads answer. An answer carries the
/// folder it is about: another one may be open by then.
#[derive(Clone, Debug)]
pub enum Call {
    /// Reads again what changed.
    Look,
    /// The same, when only time has passed.
    Pulse,
    Looked(PathBuf, Duration, Result<Seen, String>),
    Pane(Pane),
    Open(String),
    /// Shows all files at once.
    All,
    /// Opens a row that stands for many files, or closes it. They are in this folder, or
    /// nobody could read them.
    Fold(String),
    /// Takes all of them into the commit, or none.
    TickFold(String),
    /// A line of a file.
    Find(String, u32),
    /// Opens the finding after the one that is shown, or the one before.
    Found(bool),
    Commit(String),
    Part(String),
    Read(PathBuf, Side, Result<Arc<Sheet>, String>),
    /// How the branch stands to the main one, and what it brings.
    Whole(PathBuf, Asked, Option<Whole>),
    Since(PathBuf, Asked, String, Result<Brings, String>),
    /// What the chat with this id has done in the folder.
    Mine(PathBuf, u64, Duration, Result<Mine, String>),
    /// The next row, or the one before.
    Next(bool),
    /// Back to the list.
    Close,
    /// More lines of a long file.
    More,
    Output,
    /// The answer to the last typed command.
    Report,
    Tick(String),
    TickAll,
    /// One block of the open file goes into the commit, or it does not.
    TickBlock(usize),
    Edit(text_editor::Action),
    /// The next commit goes to a new branch, or to the one that is open.
    Aside(bool),
    /// Sending comes after the commit, or it does not.
    Onward,
    Name(String),
    /// About a message that an assistant writes.
    Pen(Pen),
    Written(PathBuf, u64, Result<Suggestion, message::Failure>),
    /// The files that it is about, as they are now.
    Stamped(PathBuf, u64, u64),
    /// Commits what is ticked.
    Save,
    Reviewed(String),
    Fetch,
    Pull,
    /// Prepares a push, which then waits for a yes.
    Send,
    /// The same for a merge: commits of another branch come into this one, or
    /// the main branch takes the ones of this.
    Take(Source),
    Land,
    /// Asks for the address of a remote repository.
    Bind,
    /// Asks before a file goes back to the last commit, or all that are ticked do.
    Throw(Option<String>),
    /// What was thrown away last comes again.
    Restore,
    /// The same in this folder, whatever chat is open by then.
    RestoreIn(PathBuf),
    /// Does this in a chat of the folder, whatever chat is open by then.
    GoIn(PathBuf, Box<Msg>),
    /// Opens the menu of a file.
    Aim(String),
    /// The next commit takes the place of the last one, or it does not.
    Amend,
    /// Which commit that is, and its message.
    Mended(PathBuf, Result<(String, String), String>),
    /// All open changes go aside, come back from there, or are deleted there.
    PutAside,
    Return,
    Forget,
    /// The changes that keep a branch from opening, when they could go aside.
    Stands(PathBuf, Option<Box<PutAside>>),
    Address(String),
    /// The answer to that.
    Tie(bool),
    Ready(PathBuf, What, Result<Plan, String>),
    Answer(bool),
    Start,
    Switch(String, bool),
    /// What lies below the project of the chat with this id, which is called this.
    Nested(u64, String, Vec<Nested>),
    /// The page is about this one of them.
    Into(String),
    /// Shows them.
    Repos,
    /// Shows the branches.
    Branches,
    /// The same, to pick one that comes into the open one.
    Merge,
    Listed(PathBuf, Result<Vec<Branch>, String>),
    Filter(usize, String),
    SearchPast,
    Past(
        PathBuf,
        u32,
        huddlemux_core::git::log::Filter,
        Result<Vec<Entry>, String>,
    ),
    Older,
    Told(PathBuf, u64, Step),
    Ended(PathBuf, u64, Result<Done, Failure>),
    /// The thread is gone, with or without an answer.
    Over(PathBuf, u64),
    Stop,
    /// The page on which a pull request starts: found after a push, or asked
    /// for.
    Page(PathBuf, Option<String>),
    Web,
    Webbed(Option<String>),
    /// About a pull request.
    Hub(Ask),
    /// A typed command has ended.
    Said(PathBuf, Result<String, String>),
    /// The result was read.
    Dismiss,
    /// Hands what went wrong to the assistant.
    Hand,
    /// One block of the open file: into the message, or taken back.
    Quote(usize),
    Undo(usize),
    /// Opens more of the lines that are left out before a block.
    Wider(usize),
    /// About a conflict, or the merge that stopped because of one.
    Solve(Act),
    Solved(PathBuf, Solved),
    /// Looks for what does not belong into a commit.
    Check,
    /// The same for all that the branch brings.
    CheckWhole,
    Checked(PathBuf, bool, Result<Arc<Checked>, String>),
    Auto(bool),
    Narrow,
    /// What a second opinion looks at.
    Focus(Focus),
    Scrolled(f32, f32),
    Time,
}
impl From<Call> for Msg {
    fn from(call: Call) -> Self {
        Msg::Repo(call)
    }
}
impl Call {
    /// The menu it was chosen from closes.
    pub fn closes(&self) -> bool {
        use Call::*;
        matches!(
            self,
            Fetch
                | Pull
                | Send
                | Take(_)
                | Land
                | Bind
                | Start
                | Switch(..)
                | Into(_)
                | Web
                | Check
                | CheckWhole
                | Auto(_)
                | Report
                | Aside(_)
                | Amend
                | Throw(_)
                | Restore
                | PutAside
                | Return
                | Hub(Ask::Look(_))
        )
    }
    /// What it leads to is seen on the page only.
    fn shows(&self) -> bool {
        use Call::*;
        matches!(
            self,
            Look | Pane(_)
                | Into(_)
                | Fetch
                | Pull
                | Send
                | Take(_)
                | Land
                | Bind
                | Check
                | CheckWhole
                | Report
                | Amend
                | Throw(_)
                | Restore
                | PutAside
                | Return
                | Hub(Ask::Look(_))
        )
    }
}

/// The typed commands that the page answers itself. For the others it shows
/// what the core says.
pub fn typed(line: &str) -> Option<Call> {
    let words: Vec<_> = line.split_whitespace().collect();
    Some(match words[..] {
        ["/git"] => Call::Look,
        ["/git", "status"] => Call::Pane(Pane::Changes),
        ["/git", "log"] => Call::Pane(Pane::Past),
        ["/review"] | ["/review", "--all"] => Call::Check,
        ["/review", "auto", "on"] => Call::Auto(true),
        ["/review", "auto", "off"] => Call::Auto(false),
        _ => return None,
    })
}
/// A branch name made of what somebody typed: blanks become dashes.
fn branch_name(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join("-")
}

impl App {
    /// The folder of the open chat, when it is on this computer.
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        let t = self.current();
        let here = t.ssh.is_none() && !t.chat.cwd.as_os_str().is_empty();
        here.then(|| t.chat.cwd.clone())
    }
    /// Brings a chat of the folder into view first. Never does it in another project.
    fn go_in(&mut self, dir: &Path, msg: Msg) -> Task<Msg> {
        if self.git_folder().as_deref() == Some(dir) {
            return self.update(msg);
        }
        let of = |t: &&crate::app::Tab| t.git_dir().as_deref() == Some(dir);
        let Some(id) = self.tabs.iter().find(of).map(|t| t.id) else {
            return match self.nested_at(dir) {
                Some((id, name)) => self.go_in_nested(id, name, msg),
                None => self.toast(Toast::error("O projenin açık sohbeti kalmadı.")),
            };
        };
        Task::batch([self.update(Msg::Focus(id)), self.update(msg)])
    }
    pub(crate) fn repo(&self) -> Option<&Repo> {
        self.repos.get(&self.git_folder()?)
    }
    /// An assistant works on the files of this folder, or of one above or below it, here or
    /// in a terminal.
    pub(crate) fn at_work(&self, dir: &Path) -> bool {
        // A sub-agent can go on after the answer.
        let works = |t: &&crate::app::Tab| t.busy || t.helpers() > 0 || t.runs_there();
        let busy = self.tabs.iter().filter(works);
        let busy = busy.filter(|t| t.ssh.is_none());
        let mut folders = busy.map(|t| t.chat.cwd.as_path());
        folders.any(|at| {
            let named = !at.as_os_str().is_empty();
            named && (at.starts_with(dir) || dir.starts_with(at))
        })
    }
    /// The page is open for a folder of this computer.
    pub(crate) fn git_shown(&self) -> bool {
        self.page == Page::Git && self.current().ssh.is_none()
    }
    /// The page is what the user sees, or what lies behind the settings.
    pub(crate) fn git_there(&self) -> bool {
        let behind = self.settings_open() && self.return_page == Page::Git;
        self.page == Page::Git || behind
    }
    /// The arrow keys walk through the list: nothing stands over the page.
    pub(crate) fn git_walks(&self) -> bool {
        let t = self.current();
        let covered = self.popup.is_some()
            || self.projects
            || self.menu.is_some()
            || t.approval.is_some()
            || self.sheet();
        self.page == Page::Git && !covered && !self.git_asks()
    }
    /// Escape on the page: one thing after the other, then back to the chat.
    pub(crate) fn leave_git(&mut self) -> Task<Msg> {
        let t = self.current();
        if let Some((key, _)) = t.approval.as_ref().filter(|_| t.pending.is_empty()) {
            return match self.mild {
                true => Task::none(),
                false => self.update(Msg::Decide(t.id, *key, false)),
            };
        }
        match self.git_leaves() {
            Some(call) => self.git(call),
            None if self.mild => Task::none(),
            None => self.activate(),
        }
    }
    /// What there is to close before.
    fn git_leaves(&self) -> Option<Call> {
        let repo = self.shown_repo().filter(|_| self.page == Page::Git)?;
        if repo.tie.open {
            return Some(Call::Tie(false));
        }
        if repo.plan.is_some() {
            return Some(Call::Answer(false));
        }
        if repo.hub.asks() {
            return Some(Call::Hub(Ask::Answer(false)));
        }
        if repo.solve.quit.is_some() {
            return Some(Call::Solve(Act::Answer(false)));
        }
        // In a narrow window a file covers the list. And from a finding the way
        // goes back to all of them.
        let covers = repo.side != Side::Nothing && !self.git_wide();
        (covers || repo.found().is_some()).then_some(Call::Close)
    }

    pub(crate) fn git(&mut self, call: Call) -> Task<Msg> {
        match call {
            Call::Looked(dir, took, result) => {
                let shown = self.looked(&dir, took, result);
                return Task::batch([shown, self.restamp(&dir), self.find_writer()]);
            }
            Call::Written(dir, n, result) => return self.written(&dir, n, result),
            Call::Stamped(dir, n, stamp) => {
                self.stamped(&dir, n, stamp);
                return Task::none();
            }
            Call::Read(dir, side, result) => return self.sheet_came(&dir, side, result),
            Call::Past(dir, skip, filters, result) => {
                if self
                    .repos
                    .get(&dir)
                    .is_some_and(|r| r.applied_filters == filters)
                {
                    return self.past_came(&dir, skip, result);
                }
                return Task::none();
            }
            Call::Filter(i, value) => {
                if let Some(f) = self.shown_mut().and_then(|r| r.filters.get_mut(i)) {
                    *f = value;
                }
                return Task::none();
            }
            Call::SearchPast => {
                let Some(repo) = self.shown_mut() else {
                    return Task::none();
                };
                repo.applied_filters = repo.filters.clone();
                repo.past.clear();
                repo.turn(Side::Nothing);
                repo.offset = 0.;
                let task = match self.git_folder() {
                    Some(dir) => self.read_past(dir, 0),
                    None => self.far_look(),
                };
                return Task::batch([self.list_top(), task]);
            }
            Call::Whole(dir, asked, whole) => return self.whole_came(&dir, &asked, whole),
            Call::Since(dir, asked, base, result) => {
                return self.since_came(&dir, (&asked, &base), result);
            }
            Call::Mine(dir, chat, took, mine) => return self.mine_came(&dir, chat, took, mine),
            Call::Checked(dir, asked, result) => return self.checked(&dir, asked, result),
            Call::Solved(dir, solved) => return self.solved(&dir, solved),
            Call::Ended(dir, n, result) => return self.ended(&dir, n, result),
            Call::Over(dir, n) => return self.over(&dir, n),
            Call::Told(dir, n, step) => {
                if let Some(run) = self.running(&dir, n) {
                    run.step = Some(step)
                }
                return Task::none();
            }
            Call::Ready(dir, what, plan) => {
                let plan = plan.and_then(|plan| self.free(plan));
                if let Some(repo) = self.repos.get_mut(&dir) {
                    match plan {
                        Ok(plan) if repo.run.is_none() => repo.plan = Some(plan),
                        Ok(_) => {}
                        Err(e) => repo.say(what, Err(e.into())),
                    }
                }
                return Task::none();
            }
            Call::Listed(dir, result) => {
                let result = result.map(|list| self.branches.insert(dir, list));
                self.branches_came();
                return match result {
                    Err(e) => self.toast(Toast::error(e)),
                    Ok(_) => Task::none(),
                };
            }
            Call::Page(dir, page) => {
                let last = self.repos.get_mut(&dir).and_then(|r| r.last.as_mut());
                if let Some(last) = last.filter(|l| l.what == What::Push) {
                    last.page = page
                }
                return Task::none();
            }
            Call::Mended(dir, last) => return self.mended(&dir, last),
            Call::RestoreIn(dir) => return self.restore_in(dir),
            Call::GoIn(dir, msg) => return self.go_in(&dir, *msg),
            Call::Stands(dir, plan) => return self.stands(dir, plan),
            Call::Aim(path) => return self.aim(path),
            Call::Webbed(Some(page)) => return self.update(Msg::OpenLink(page)),
            Call::Hub(ask) if !matches!(ask, Ask::Look(_)) => return self.hub(ask),
            Call::Webbed(None) => return self.toast(Toast::error(NO_PAGE)),
            Call::Said(dir, result) => return self.said(dir, result),
            Call::Quote(block) => return self.quote_block(block),
            Call::Nested(chat, of, list) => return self.nested_came(chat, &of, list),
            Call::Repos => return self.list_nested(),
            _ => {}
        }
        // Commands and the palette lead here from a chat as well.
        let opens = call.shows() && !self.git_shown();
        if opens {
            self.page = Page::Git
        }
        if let Call::Into(name) = call {
            return self.choose_nested(name);
        }
        let place = match call {
            Call::Look => self.page_returns(),
            _ => self.page_goes_on(),
        };
        let Some(dir) = self.git_folder() else {
            return Task::batch([place, self.far_click(call)]);
        };
        let task = Task::batch([place, self.git_click(dir.clone(), call)]);
        if !opens {
            return task;
        }
        Task::batch([task, self.look_at(dir, false)])
    }
    /// A typed command has ended without anything to show but a sentence.
    fn said(&mut self, dir: PathBuf, result: Result<String, String>) -> Task<Msg> {
        let seen = self.git_shown() && self.git_folder().as_ref() == Some(&dir);
        let done = |message| Done::new(message, "");
        let repo = self.repos.entry(dir.clone()).or_default();
        repo.say(What::Other, result.map(done).map_err(Failure::from));
        let toast = repo.last.as_ref().filter(|_| !seen);
        let toast = toast.map(|last| last.toast(&dir));
        let toast = toast.map_or_else(Task::none, |toast| self.toast(toast));
        Task::batch([toast, self.look_at(dir, true)])
    }
    /// What the user does, with the folder of the open chat.
    fn git_click(&mut self, dir: PathBuf, call: Call) -> Task<Msg> {
        let working = self.at_work(&dir);
        let id = self.current().id;
        let repo = self.repos.entry(dir.clone()).or_default();
        match call {
            Call::Look => {
                repo.brought.forget();
                return self.look_here();
            }
            Call::Pulse => return self.look_at(dir, false),
            Call::Pane(pane) => return self.turn_to(pane),
            Call::Open(path) => return self.show(Side::File(path)),
            Call::All => return self.show(Side::All),
            Call::Fold(folder) => repo.fold(&folder),
            Call::TickFold(folder) => repo.tick_fold(&folder),
            Call::Find(path, line) => return self.find_line(path, line),
            Call::Found(down) => return self.find_next(down),
            Call::Commit(id) => return self.show(Side::Commit(id)),
            Call::Part(path) => return self.show(Side::Part(path)),
            Call::Next(down) => {
                if let Some(side) = repo.neighbour(down) {
                    return self.show(side);
                }
            }
            Call::Close => return self.close_side(),
            Call::Wider(block) => return self.widen_block(block),
            Call::More => repo.shown = repo.shown.saturating_add(sheet::LINES * 3),
            Call::Output => {
                repo.turn(Side::Output);
            }
            Call::Report => {
                repo.turn(Side::Report(id));
            }
            Call::Tick(path) => repo.tick(path),
            Call::TickAll => repo.tick_all(),
            Call::TickBlock(block) => repo.tick_block(block),
            Call::Edit(action) => {
                if action.is_edit() {
                    repo.desk.typed()
                }
                repo.message.perform(action)
            }
            Call::Pen(pen) => return self.pen(dir, pen),
            Call::Aside(true) => {
                repo.mend_no_more();
                repo.branch.get_or_insert_default();
                return iced::widget::operation::focus(save::BRANCH);
            }
            Call::Aside(false) => repo.branch = None,
            Call::Onward => repo.send = !repo.send,
            Call::Name(name) => repo.branch = Some(name),
            Call::Save if self.prefs.checks && !std::mem::take(&mut self.extra.checked) => {
                return self.before_here(dir);
            }
            Call::Save | Call::Reviewed(_) => {
                let review = if let Call::Reviewed(patch) = call {
                    Some(patch)
                } else {
                    None
                };
                if repo.hindrance().is_none() {
                    // The message is there, and soon there is nothing left to write about.
                    repo.desk.stop();
                    let errand = Errand::Commit {
                        review,
                        message: repo.message.text(),
                        paths: repo.chosen().map(|c| c.path.clone()).collect(),
                        parts: repo.parts(),
                        branch: repo.branch.as_deref().map(branch_name),
                        amend: repo.amend.as_ref().map(|a| a.oid.clone()),
                    };
                    let send = repo.sends();
                    return self.set_off(dir, errand, send);
                }
            }
            Call::Throw(path) => return self.throw(dir, path),
            Call::Restore => return self.throw_back(dir),
            Call::Amend => return self.amend(dir),
            Call::PutAside => return self.put_aside(dir),
            Call::Return => return self.return_aside(dir),
            Call::Forget => repo.forgets(),
            Call::Bind => return self.ask_address(dir),
            Call::Address(typed) => self.address_typed(dir, typed),
            Call::Tie(yes) => return self.tie_to(dir, yes),
            // There is nothing to ask yet.
            Call::Fetch | Call::Pull | Call::Send if repo.status.is_some() && !repo.tied() => {
                return self.ask_address(dir);
            }
            Call::Fetch => return self.set_off(dir, Errand::Fetch, false),
            Call::Pull if working => repo.say(What::Pull, Err(BUSY.into())),
            Call::Pull => return self.set_off(dir, Errand::Pull, false),
            Call::Start => return self.set_off(dir, Errand::Start, false),
            Call::Switch(..) if working => return self.toast(Toast::error(BUSY)),
            Call::Switch(name, create) => {
                return self.set_off(dir, Errand::Switch { name, create }, false);
            }
            Call::Send if repo.run.is_none() => return Plan::push(dir),
            Call::Take(_) if working => repo.say(What::Merge, Err(BUSY.into())),
            Call::Take(from) if repo.run.is_none() => return Plan::take(dir, from),
            Call::Land if repo.run.is_none() => return Plan::land(dir),
            Call::Answer(yes) => {
                if let Some(plan) = repo.plan.take().filter(|_| yes) {
                    return self.agreed_to(dir, plan);
                }
            }
            Call::Branches => {
                return self.palette_event(Move::Open(Level::Branches, String::new()));
            }
            Call::Merge => return self.palette_event(Move::Open(Level::Merge, String::new())),
            Call::Older => {
                let skip = repo.past.len() as u32;
                return self.read_past(dir, skip);
            }
            Call::Hub(ask) => return self.hub(ask),
            Call::Web => {
                return blocking(
                    move || pull_request_page(&dir),
                    |page| Call::Webbed(page).into(),
                );
            }
            Call::Stop => {
                if let Some(run) = &mut repo.run {
                    run.stop()
                }
            }
            Call::Dismiss => {
                repo.last = None;
                if repo.side == Side::Output {
                    return self.close_side();
                }
            }
            Call::Hand => return self.hand_over(),
            Call::Undo(block) => {
                if let Side::File(path) = &repo.side
                    && let Some(own) = repo.own(path)
                {
                    let line = format!("/undo -h {} {own}", block + 1);
                    return self.update(Msg::Work(line));
                }
            }
            Call::Solve(act) => return self.solve(dir, act),
            Call::Check => return self.check(dir, true),
            Call::CheckWhole => return repo.checks_whole(),
            Call::Auto(on) => {
                repo.auto = on;
                return self.toast(Toast::new(if on {
                    "Yerel denetim her turdan sonra kendiliğinden çalışacak."
                } else {
                    "Yerel denetim artık kendiliğinden çalışmayacak."
                }));
            }
            Call::Narrow => repo.narrowed = !repo.narrowed,
            Call::Focus(focus) => repo.focus = focus,
            Call::Scrolled(y, height) => (repo.offset, repo.view) = (y, height),
            // Not while somebody reads what it printed.
            Call::Time if repo.side != Side::Output => {
                repo.last = repo.last.take().filter(|last| !last.over())
            }
            _ => {}
        }
        Task::none()
    }
    fn quote_block(&mut self, block: usize) -> Task<Msg> {
        let answer = || {
            let file = self.current().patch.first()?;
            sheet::quote(file, &self.in_project(&file.path), block)
        };
        let shown = self.shown_repo();
        let words = match shown.map(|repo| (repo, &repo.side, &repo.sheet)) {
            Some((repo, Side::File(path) | Side::Part(path), Some(Ok(sheet)))) => {
                let file = sheet.files.first();
                file.and_then(|file| sheet::quote(file, &repo.called(path), block))
            }
            // The answer to a typed command.
            _ => answer(),
        };
        match words {
            Some(words) => self.add_to_message(&words),
            None => Task::none(),
        }
    }
}
