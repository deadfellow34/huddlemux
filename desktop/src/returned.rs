//! "Buraya dön": the chat goes on from before one of the messages of the user, and the files of
//! the project return to how they were then. The talk is a new chat (branch.rs), so the old one
//! stays. What the return does to the files is recorded like a turn, so it can be taken back.
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    branch::{Can, Point},
    git::BUSY,
    pictures::Shot,
    toast::Toast,
    touched::{ANEW, Later, Proposal, leftover},
};
use huddlemux_core::{
    checkpoint::{COMING, Checkpoint, Coming},
    turns::{Done, Turn},
};
use iced::Task;
use std::path::{Path, PathBuf};

pub(crate) const HERE: &str = "Buraya dön…";
pub(crate) const LAST: &str = "Son mesajına dön…";
const WRITES: &str = "Son yanıtın değiştirdiği dosyalar hâlâ kaydediliyor. Birazdan yeniden dene.";
const ASKED: &str = "Önce bekleyen soruyu yanıtla.";

#[derive(Clone, Debug)]
pub enum Act {
    /// To this message of the user in the chat in view.
    Ask(usize),
    Last,
    /// Whether the assistant can go back there, and what would happen to the files.
    Looked(u64, bool, Plan),
    /// True: the files too. False: only the talk.
    Go(bool),
    Leave,
    Ended(u64, Result<Box<Done>, String>),
    /// Takes the return back that this chat began with.
    Again(u64),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Returned(act)
    }
}
/// None when no file is to change.
type Plan = Option<Result<Box<Proposal>, String>>;

#[derive(Default)]
pub(crate) struct Returns {
    open: Option<Open>,
    /// Those that can be taken back, by the chat that came of them.
    done: Vec<Returned>,
    serial: u64,
}
impl Returns {
    /// Files are being written.
    pub(crate) fn writes(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.runs)
    }
}
/// The question before anything happens.
struct Open {
    id: u64,
    /// The chat that asks.
    tab: u64,
    dir: PathBuf,
    /// Where the talk goes on. None: a return is taken back.
    to: Option<To>,
    plan: Plan,
    /// It is looked at what would happen.
    looks: bool,
    runs: bool,
}
struct To {
    point: Point,
    /// The assistant knows the talk up to there. Otherwise quotes go along.
    knows: bool,
    /// The message.
    text: String,
    later: Later,
}
/// A return that has happened.
struct Returned {
    tab: u64,
    /// The chat that it began in.
    old: u64,
    /// The record of what happened to the files.
    turn: Turn,
    count: usize,
    /// Files that stayed, because they had changed since.
    stay: usize,
    /// What the message box had at first.
    text: String,
    pictures: Vec<Shot>,
}

impl App {
    /// Why the chat in view cannot go back to a message now, for the list of commands.
    pub(crate) fn no_return(&self) -> Option<&'static str> {
        let t = self.current();
        self.no_branch(true)
            .or_else(|| (t.busy || t.runs_there()).then_some("Yanıt sürüyor"))
    }
    pub(crate) fn return_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Ask(i) => self.return_asked(i),
            Act::Last => {
                let last = self.current().docs.iter().rposition(|d| d.asked());
                last.map_or_else(Task::none, |i| self.return_asked(i))
            }
            Act::Looked(id, knows, plan) => self.return_looked(id, knows, plan),
            Act::Go(files) => self.return_goes(files),
            Act::Leave => {
                self.leaves_return();
                focus()
            }
            Act::Ended(id, result) => self.return_ended(id, result),
            Act::Again(tab) => self.return_undone(tab),
        }
    }
    /// The question stands over the chat in view.
    pub(crate) fn returning(&self) -> bool {
        self.asked_return().is_some()
    }
    fn asked_return(&self) -> Option<&Open> {
        let open = self.returned.open.as_ref();
        open.filter(|open| open.tab == self.current().id)
    }
    /// Closes the question. It stays while files are written.
    pub(crate) fn leaves_return(&mut self) -> bool {
        if !self.returning() {
            return false;
        }
        self.returned.open.take_if(|open| !open.runs);
        true
    }
    /// Whoever works in the folder would lose the files under the hands.
    fn return_refused(&mut self, tab: u64, dir: &Path) -> Option<Task<Msg>> {
        if self.returned.writes() {
            return Some(Task::none());
        }
        if let Some(why) = self.refuses_back(tab) {
            return Some(why);
        }
        let asks = self.tabs.iter().any(|t| t.id == tab && t.waiting());
        let why = match self.works_at(dir) {
            _ if asks => ASKED,
            true => BUSY,
            false => return None,
        };
        Some(self.toast(Toast::error(why)))
    }
    fn return_asked(&mut self, i: usize) -> Task<Msg> {
        self.close_popup();
        self.menu = None;
        let (tab, dir) = (self.current().id, self.chat_ground(self.current()));
        if let Some(why) = self.return_refused(tab, &dir) {
            return why;
        }
        let (point, can) = match self.branch_from(i, true) {
            Ok(found) => found,
            Err(why) => return self.toast(Toast::error(why)),
        };
        let later = self.current().since(i, &dir);
        // An older program over there keeps no records, so there is nothing to wait for.
        if later.waits && !self.no_far_turns() {
            return self.toast(Toast::error(WRITES));
        }
        let turns = later.turns.clone();
        let way = (!turns.is_empty()).then(|| self.way_of(self.current()));
        let to = To {
            point,
            knows: false,
            text: self.current().docs[i].raw.clone(),
            later,
        };
        let look = move || {
            let knows = match can {
                Can::Known(can) => can,
                Can::Asks(ask) => ask(),
            };
            let plan = way.map(|way| way?.look_all(turns).map(Box::new));
            (knows, plan)
        };
        self.return_looks(tab, dir, Some(to), look)
    }
    fn return_looks(
        &mut self,
        tab: u64,
        dir: PathBuf,
        to: Option<To>,
        look: impl FnOnce() -> (bool, Plan) + Send + 'static,
    ) -> Task<Msg> {
        self.returned.serial += 1;
        let id = self.returned.serial;
        self.returned.open = Some(Open {
            id,
            tab,
            dir,
            to,
            plan: None,
            looks: true,
            runs: false,
        });
        blocking(look, move |(knows, plan)| {
            Act::Looked(id, knows, plan).into()
        })
    }
    fn return_looked(&mut self, id: u64, knows: bool, plan: Plan) -> Task<Msg> {
        let open = self.returned.open.as_mut().filter(|open| open.id == id);
        let Some(open) = open else {
            return Task::none();
        };
        (open.looks, open.plan) = (false, plan);
        match &mut open.to {
            Some(to) => to.knows = knows,
            // A return that can go back whole needs no second question.
            None => {
                let whole = |plan: &Proposal| plan.shown.count > 0 && plan.shown.stay == 0;
                if matches!(&open.plan, Some(Ok(plan)) if whole(plan)) {
                    return self.return_goes(true);
                }
            }
        }
        Task::none()
    }
    fn return_goes(&mut self, files: bool) -> Task<Msg> {
        let Some(open) = self.returned.open.as_ref().filter(|open| !open.looks) else {
            return Task::none();
        };
        let (id, tab, dir) = (open.id, open.tab, open.dir.clone());
        // A turn may have begun since the question was asked.
        let held = match self.return_refused(tab, &dir) {
            Some(why) => return why,
            None if files => match self.return_holds(tab, &dir) {
                Ok(held) => held,
                Err(why) => return self.toast(Toast::error(why)),
            },
            None => None,
        };
        let Some(open) = self.returned.open.as_mut() else {
            return Task::none();
        };
        let plan = open.plan.take_if(|plan| plan.is_ok() && files);
        let Some(plan) = plan.and_then(Result::ok).filter(|p| p.shown.count > 0) else {
            let to = self.returned.open.take().and_then(|open| open.to);
            return match to {
                Some(to) => {
                    let point = self.branch_point(to.point, &to.text);
                    self.branch_now(point, to.knows)
                }
                None => focus(),
            };
        };
        open.plan = Some(Ok(plan.clone()));
        open.runs = true;
        let write = move || {
            let _held = held;
            plan.run().map(Box::new)
        };
        blocking(write, move |done| Act::Ended(id, done).into())
    }
    /// A message that is sent from now on waits until the files are written. The program on
    /// another computer does the same there.
    fn return_holds(&self, tab: u64, dir: &Path) -> Result<Option<Coming>, String> {
        if self.tabs.iter().any(|t| t.id == tab && t.ssh.is_some()) {
            return Ok(None);
        }
        let home = self.records.home()?;
        if Checkpoint::is_taken(&home, dir) {
            return Err(COMING.into());
        }
        Checkpoint::coming_in(&home, dir).map(Some)
    }
    fn return_ended(&mut self, id: u64, result: Result<Box<Done>, String>) -> Task<Msg> {
        let open = self.returned.open.take_if(|open| open.id == id);
        let Some(open) = open else {
            return Task::none();
        };
        let done = match result {
            Ok(done) => *done,
            Err(why) => return self.toast(Toast::error(why)),
        };
        let look = self.files_changed(open.dir.clone());
        let rest = done.rest.clone();
        let (then, words) = match open.to {
            Some(to) => {
                let of = done.turn.undoes(&done.turn.files_named());
                self.mark_turns(&of, false);
                let stay = open.plan.and_then(Result::ok).map_or(0, |p| p.shown.stay);
                self.return_talks(open.tab, &to, done, stay)
            }
            None => {
                self.mark_turns(&done.turn.undoes(&done.turn.back), true);
                self.return_leaves(open.tab)
            }
        };
        let toast = match (rest, words) {
            (Some(rest), words) => self.toast(Toast::error(leftover(&words, &rest))),
            (None, words) if words.is_empty() => Task::none(),
            (None, words) => self.toast(Toast::new(words)),
        };
        Task::batch([then, look, toast])
    }
    /// The files are back. The talk goes on from there, and the message is in the box again.
    fn return_talks(&mut self, old: u64, to: &To, done: Done, stay: usize) -> (Task<Msg>, String) {
        let count = done.count;
        let words = format!("{count} dosya eski haline döndü.");
        if !self.tabs.iter().any(|t| t.id == old) {
            return (Task::none(), words);
        }
        let there = match self.current().id == old {
            true => Task::none(),
            false => self.update(Msg::Focus(old)),
        };
        let point = self.branch_point(to.point, &to.text);
        let talk = Task::batch([there, self.branch_now(point, to.knows)]);
        let new = self.current();
        if new.id == old {
            return (talk, format!("{words} {ANEW}"));
        }
        let returned = Returned {
            tab: new.id,
            old,
            turn: done.turn,
            count: done.count,
            stay,
            text: new.draft.text(),
            pictures: new.pictures.clone(),
        };
        let open: Vec<_> = self.tabs.iter().map(|t| t.id).collect();
        self.returned.done.retain(|one| open.contains(&one.tab));
        self.returned.done.push(returned);
        // The line over the box says it, with the way back.
        (talk, String::new())
    }
    fn return_of(&self, tab: u64) -> Option<&Returned> {
        self.returned.done.iter().find(|one| one.tab == tab)
    }
    fn return_undone(&mut self, tab: u64) -> Task<Msg> {
        let Some(t) = self.tabs.iter().find(|t| t.id == tab) else {
            return Task::none();
        };
        let dir = self.chat_ground(t);
        if let Some(why) = self.return_refused(tab, &dir) {
            return why;
        }
        let way = self
            .tabs
            .iter()
            .find(|t| t.id == tab)
            .map(|t| self.way_of(t));
        let turn = self.return_of(tab).map(|one| one.turn.clone());
        let (Some(way), Some(turn)) = (way, turn) else {
            return Task::none();
        };
        let look = move || {
            let plan = way.and_then(|way| way.look(turn, None, false));
            (true, Some(plan.map(Box::new)))
        };
        self.return_looks(tab, dir, None, look)
    }
    /// The files are as they were before the return, and so is the talk: the old chat is in
    /// view. The new one goes when nothing was written in it.
    fn return_leaves(&mut self, tab: u64) -> (Task<Msg>, String) {
        const DONE: &str = "Dosyalar dönüşten önceki haline geldi.";
        let at = self.returned.done.iter().position(|one| one.tab == tab);
        let Some(one) = at.map(|at| self.returned.done.remove(at)) else {
            return (Task::none(), DONE.into());
        };
        let untouched = |t: &Tab| {
            let sent = t.origin.is_none_or(|origin| origin.sent);
            let same = t.draft.text() == one.text && t.pictures == one.pictures;
            let more = !t.along.is_empty() || !t.followups.queue.rows().is_empty();
            !sent && !t.busy && same && !more
        };
        if !self.tabs.iter().any(|t| t.id == one.old) {
            return (Task::none(), DONE.into());
        }
        let shown = self.update(Msg::Focus(one.old));
        let new = self.tabs.iter().position(|t| t.id == tab && untouched(t));
        let _ = new.map(|new| self.take_out(new));
        self.arrange();
        (Task::batch([shown, self.save()]), DONE.into())
    }
}

#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
mod view;
