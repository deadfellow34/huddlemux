//! Where a new chat works: in the folder of its project, or in a copy with a branch of its
//! own. The copy is made when the first message is sent; until then only the wish is kept.
//!
//! homes.rs knows which project a copy belongs to, clear.rs takes a copy away.
pub(crate) mod all;
pub(crate) mod along;
mod clear;
pub(crate) use clear::within;
pub(crate) mod far;
mod far_list;
mod homes;
pub(crate) mod onward;
#[cfg(feature = "visual-test")]
mod scenes;
#[cfg(test)]
mod tests;

use crate::{
    app::{App, Menu, Msg, Tab, blocking, focus},
    composer::menu::{Choice, Sign, under},
    reader::space_of,
    sidebar::order::folder_name,
    toast::Toast,
};
use huddlemux_core::{
    connection::Connection,
    git::copy::{self, Copy, Local, Loose, Removal, Start},
    time,
};
use iced::Task;
#[cfg(feature = "visual-test")]
pub use scenes::SCENES;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Copies of the project that the menu offers besides a new one.
const OTHERS: usize = 3;
/// From then on the line below the box counts the seconds.
const LONG: Duration = Duration::from_secs(3);
const HERE: &str = "Proje klasöründe";
const NEW: &str = "Yeni bir kopyada";
/// The sign of a copy, wherever a chat works in one.
pub(crate) const SIGN: &str = "branch";
pub(crate) use homes::KEPT;
pub(crate) mod setup;

/// Where a chat begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The folder of the chat.
    Here,
    /// A new copy, from where the folder stands now.
    Copy,
    /// The same with the files that no commit has.
    Work,
    /// A new copy, from the main branch.
    Main,
}
impl Place {
    /// The word that a file keeps.
    pub fn word(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Copy => "copy",
            Self::Work => "work",
            Self::Main => "main",
        }
    }
    pub fn read(word: &str) -> Option<Self> {
        let all = [Self::Here, Self::Copy, Self::Work, Self::Main];
        all.into_iter().find(|place| place.word() == word)
    }
}
/// A copy on its way. Whoever drops this does not want it any more.
pub(crate) struct Making {
    cancel: Arc<AtomicBool>,
    since: Instant,
    /// Hears when Git has ended and nothing half done is left.
    over: Option<mpsc::Receiver<()>>,
    /// The chat has begun already and goes on there as a new one.
    onward: Option<onward::Onward>,
    /// Ends the wait for another computer.
    halt: Option<mpsc::Sender<()>>,
}
impl Making {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(halt) = &self.halt {
            // Nobody listens any more when the copy is there already.
            let _ = halt.send(());
        }
    }
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// Nobody is left who could tell the end.
    fn lost(&self) -> bool {
        let end = self.over.as_ref().map(mpsc::Receiver::try_recv);
        matches!(end, Some(Err(mpsc::TryRecvError::Disconnected)))
    }
}
impl Drop for Making {
    fn drop(&mut self) {
        self.stop()
    }
}
/// A copy that was just made, here or on the computer of its chat.
#[derive(Clone, Debug)]
pub enum New {
    Here(Box<Copy>),
    There(Box<far::Fresh>),
}
impl New {
    /// Takes it away again. Runs on a worker.
    fn undo(self) {
        match self {
            // One in which somebody works already stays.
            Self::Here(copy) => drop(copy.undo()),
            Self::There(new) => new.give_up(),
        }
    }
    /// What did not come along as it was wished.
    fn lost(&self) -> Vec<String> {
        let mut lost = match self {
            Self::Here(copy) => vec![copy.along.trouble.clone(), copy.trouble.clone()],
            Self::There(new) => new.made.lost.clone(),
        };
        lost.retain(|why| !why.is_empty());
        lost
    }
    fn left(&self) -> &Loose {
        match self {
            Self::Here(copy) => &copy.left,
            Self::There(new) => &new.made.left,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Act {
    Pick(Place),
    /// The files without a commit come along into the copy, or not.
    Work,
    /// A new chat that works in a copy.
    New,
    /// Whether this folder is under Git.
    Under(PathBuf, bool),
    /// What a copy of this folder could begin with.
    Begin(PathBuf, Result<Start, String>),
    /// The local files that a copy of this folder could get.
    Locals(PathBuf, Local),
    Made(u64, Box<Result<New, String>>),
    /// The copies of a project on another computer.
    Far(far::Do),
    Homes(Vec<homes::Seen>),
    /// The copy that this folder is in is to go.
    Clear(PathBuf),
    /// It can go, if the user of this chat says yes.
    Ready(u64, Box<Result<Removal, String>>),
    Cleared(PathBuf, Result<String, String>),
    /// The chat in view has lost its copy and goes on in the project.
    GoOn,
    /// The command that makes a new copy ready.
    Setup(setup::Set),
    /// A chat that has begun goes on in a copy.
    Onward(onward::Do),
    /// The page with all copies.
    All(all::Ask),
    /// An answer that nobody waits for.
    Done,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Apart(act)
    }
}
#[derive(Default)]
pub(crate) struct Apart {
    /// The copies, and the folders of the projects that they stand for.
    homes: HashMap<PathBuf, PathBuf>,
    /// What stands for a project on another computer, and what it is called there.
    far: HashMap<PathBuf, String>,
    /// A copy on another computer that waits for a yes to go.
    pub(crate) leaving: Option<far::Leaving>,
    /// Copies that were taken away.
    gone: HashSet<PathBuf>,
    /// Ortak has removed these. A program can have kept some of the files.
    cleared: HashSet<PathBuf>,
    /// Folders that are under Git, or not.
    under: HashMap<PathBuf, bool>,
    /// The new chat whose folder was looked at last.
    seen: Option<(u64, PathBuf)>,
    /// What a copy can begin with, as far as Git was asked.
    starts: HashMap<PathBuf, Result<Start, String>>,
    locals: HashMap<PathBuf, Local>,
    pub(crate) all: all::List,
    /// The form for the command that makes new copies ready.
    pub(crate) setup: Option<setup::Form>,
    pub(crate) onward: Option<onward::Card>,
    /// Reaches a copy on another computer without a network.
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) reach: Option<far::Reach>,
    /// Takes the next message that goes into a copy, so that no assistant starts.
    #[cfg(test)]
    stand_in: Option<crate::worker::Handle>,
}

/// Where a copy begins.
fn from(branch: Option<&str>) -> String {
    match branch {
        Some(branch) => format!("{branch} dalından"),
        None => "son commit’ten".into(),
    }
}
/// What comes along into a copy and what does not. With `work` it is for one that gets the
/// files without a commit.
fn stays(start: &Start, work: bool) -> String {
    match (start.changed, start.comes) {
        (0, _) => "Kendi klasörü ve dalı olur. Yalnızca commit edilen dosyalar gelir.".into(),
        (_, n) if work && n > 0 => {
            format!("Kendi klasörü ve dalı olur. Commit edilmemiş {n} dosya da gelir.")
        }
        (n, _) => format!("Kendi klasörü ve dalı olur. Commit edilmemiş {n} dosya gelmez."),
    }
}

impl Tab {
    /// Its message waits until the copy or its files are there.
    pub(crate) fn makes(&self) -> bool {
        self.making.is_some() || self.brings()
    }
    /// It has not begun, and its assistant works in a folder.
    fn movable(&self) -> bool {
        self.welcome() && !self.homeless() && !self.free() && !self.chat.connection.api()
    }
    /// Gives a copy up that is being made.
    pub(crate) fn stop_copy(&mut self) {
        if let Some(making) = &self.making {
            making.stop();
            if making.lost() {
                self.making = None
            }
        }
    }
}
impl App {
    pub(crate) fn apart_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Pick(place) => {
                self.menu = None;
                self.tab().place = Some(place);
                return focus();
            }
            Act::Work => {
                let on = self.brings_work();
                self.tab().place = Some(if on { Place::Copy } else { Place::Work })
            }
            Act::New => {
                let new = self.update(Msg::New(self.new_partner()));
                self.tab().place = Some(Place::Copy);
                return Task::batch([new, self.read_start()]);
            }
            Act::Under(dir, under) => {
                // Settings in a folder can make Git run a program, so one in which nobody
                // has worked yet is left alone. The menu and the first message do ask Git.
                let known = self.repos.contains_key(&dir);
                self.apart.under.insert(dir, under);
                // The line below the box names the branch.
                if known && self.place_of(self.current()) != Place::Here {
                    return self.read_start();
                }
            }
            Act::Begin(dir, start) => return self.began(dir, start),
            Act::Locals(dir, local) => {
                self.apart.locals.insert(dir, local);
            }
            Act::All(ask) => return self.all_copies(ask),
            Act::Made(id, made) => return self.copy_made(id, *made),
            Act::Far(what) => return self.far_apart(what),
            Act::Homes(seen) => return self.homes_seen(seen),
            Act::Clear(dir) => return self.clear_copy(dir),
            Act::Ready(id, removal) => return self.copy_ready(id, *removal),
            Act::Cleared(top, result) => return self.copy_cleared(top, result),
            Act::GoOn => {
                let t = self.current();
                let home = Some(self.home_of(&t.chat.cwd).to_owned());
                let to = t.chat.connection;
                // A message that was refused here has been said to nobody.
                let last = t.docs.last().and_then(|d| d.attempt.as_ref());
                let refused = last.filter(|a| a.refusal.is_some()).map(|a| a.input);
                return match refused {
                    Some(input) => self.relieve(to, home, input),
                    None => self.hand_on(to, home),
                };
            }
            Act::Setup(set) => return self.setup_act(set),
            Act::Onward(what) => return self.onward_act(what),
            Act::Done => {}
        }
        Task::none()
    }
    fn began(&mut self, dir: PathBuf, start: Result<Start, String>) -> Task<Msg> {
        let here = self.chat_ground(self.current()) == dir;
        match &start {
            // The folders of another computer mean nothing here.
            Ok(_) if space_of(&dir).is_some() => {}
            Ok(start) => {
                let home = self.home_of(&dir).to_owned();
                let others = start.others.iter().map(|o| (o.dir.clone(), home.clone()));
                self.learn(others.collect())
            }
            // The choice was made before Git was asked, by an order or by the last run.
            Err(why) if self.menu != Some(Menu::Place) => {
                let t = self.tab();
                let picked = t.place.is_some_and(|place| place != Place::Here);
                if here && picked && !t.makes() {
                    t.place = Some(Place::Here);
                    // The line above the box may say it already.
                    let toast = Toast::error(format!("Kopya oluşturulamıyor. {why}"));
                    let toast = t.error.is_empty().then_some(toast);
                    self.apart.starts.insert(dir, start);
                    return toast.map_or_else(Task::none, |toast| self.toast(toast));
                }
            }
            Err(_) => {}
        }
        self.apart.starts.insert(dir, start);
        Task::none()
    }
    /// Where this chat will begin: as it was picked, or as the settings say. A copy that
    /// somebody opened is meant itself.
    fn place_of(&self, t: &Tab) -> Place {
        let dir = &self.chat_ground(t);
        let works = !matches!(self.apart.starts.get(dir), Some(Err(_)));
        let works = works && self.no_far_copy(t).is_none();
        let under = self.apart.under.get(dir) == Some(&true);
        let apart = self.prefs.apart && under && works && !self.is_copy(dir);
        t.place.unwrap_or(match apart {
            true => Place::Copy,
            false => Place::Here,
        })
    }
    /// The chat in view can choose where it works.
    pub(crate) fn picks_place(&self) -> bool {
        let t = self.current();
        // One that has begun can go on in a copy.
        let moves = t.movable() && !t.makes() && self.no_far_copy(t).is_none();
        let can = moves || self.no_onward().is_none();
        can && self.apart.under.get(&self.chat_ground(t)) == Some(&true)
    }
    /// Looks at the folder of a new chat when it comes into view, without asking Git.
    pub(crate) fn look_at_place(&mut self) -> Task<Msg> {
        self.count_quotes();
        let t = self.current();
        if self.no_copy().is_some() {
            return Task::none();
        }
        let here = (t.id, self.chat_ground(t));
        if self.apart.seen.as_ref() == Some(&here) {
            return Task::none();
        }
        let far = t.ssh.as_ref().map(|s| s.space.clone());
        let (dir, told) = (here.1.clone(), here.1.clone());
        self.apart.seen = Some(here);
        if let Some(space) = far {
            return self.ask_stands(space);
        }
        blocking(
            move || dir.ancestors().any(|dir| dir.join(".git").exists()),
            move |under| Act::Under(told.clone(), under).into(),
        )
    }
    /// Asks Git what a copy of the folder in view could begin with.
    pub(crate) fn read_start(&self) -> Task<Msg> {
        let dir = self.chat_ground(self.current());
        if space_of(&dir).is_some() {
            return self.ask_begins(dir);
        }
        let told = dir.clone();
        let locals = self.read_locals(&dir);
        let start = blocking(
            move || copy::start(&dir),
            move |start| Act::Begin(told.clone(), start).into(),
        );
        Task::batch([start, locals])
    }
    /// Where the chat in view works or will work, for the line below its message box.
    pub(crate) fn place_words(&self) -> (&'static str, String) {
        let t = self.current();
        let dir = &self.chat_ground(t);
        if let Some(making) = &t.making {
            let words = match (making.stopped(), making.since.elapsed()) {
                (true, _) => crate::app::STOPPING.into(),
                (_, long) if long >= LONG => {
                    let time = time::elapsed(long.as_secs());
                    format!("Projenin kopyası hazırlanıyor… {time}")
                }
                _ => "Projenin kopyası hazırlanıyor…".into(),
            };
            return (SIGN, words);
        }
        let start = self.apart.starts.get(dir).and_then(|s| s.as_ref().ok());
        let new = |branch: Option<Option<&str>>| match branch {
            Some(branch) => format!("Yeni kopyada, {}", from(branch)),
            None => "Yeni kopyada".into(),
        };
        match self.place_of(t) {
            _ if !t.movable() => {}
            Place::Here => {}
            // The files stand first: a long name of a branch is cut.
            Place::Work if start.is_none_or(|s| s.comes > 0) => {
                let words = start.map(|s| {
                    let branch = from(s.here.as_deref());
                    format!("Yeni kopyada, {} dosyayla, {branch}", s.comes)
                });
                let bare = || "Yeni kopyada, değişen dosyalarla".into();
                return (SIGN, words.unwrap_or_else(bare));
            }
            Place::Copy | Place::Work => {
                return (SIGN, new(start.map(|s| s.here.as_deref())));
            }
            Place::Main => {
                let main = start.map(|s| s.main.as_deref().or(s.here.as_deref()));
                return (SIGN, new(main));
            }
        }
        if t.ssh.is_some() {
            let link = self.ssh_link();
            // On which computer that is stands over the list and in the title bar.
            let place = link.map(|l| l.place());
            let sign = if self.is_copy(dir) { SIGN } else { "folder" };
            return (sign, place.unwrap_or_default());
        }
        let sign = if self.is_copy(dir) { SIGN } else { "folder" };
        (sign, self.told_dir(dir))
    }
    /// The rows of the menu "Nerede çalışsın?".
    pub(crate) fn place_rows(&self) -> Vec<Choice> {
        let t = self.current();
        let dir = &self.chat_ground(t);
        let home = self.home_of(dir);
        let far = t.ssh.is_some();
        let pick = |title: &str, place| {
            let row = Choice::new(title, Act::Pick(place).into());
            row.on(self.place_of(t) == place)
        };
        let go = |title: String, dir: &Path| {
            let msg = match far {
                true => far::Do::Enter(dir.into()).into(),
                false => Msg::Project(Some(dir.into())),
            };
            Choice::new(title, msg)
        };
        // The copies are told with the folders that they have over there.
        let told = |dir: &Path| match far {
            true => dir.to_string_lossy().into_owned(),
            false => self.told_dir(dir),
        };
        let (folder, copy) = (Sign::Icon("folder"), Sign::Icon(SIGN));
        let mut rows = if home == dir {
            vec![
                pick(HERE, Place::Here)
                    .about(self.told_dir(dir))
                    .sign(folder),
            ]
        } else {
            let here = pick("Bu kopyada", Place::Here).about(self.told_dir(dir));
            let project = go(HERE.into(), home).about(self.told_dir(home));
            vec![project.sign(folder), here.sign(copy)]
        };
        if !t.movable() {
            // It stays where it is, and a new one goes on elsewhere.
            let here = rows.pop().map(|row| row.on(true));
            rows = here.into_iter().collect();
            let about = "Kendi klasörü ve dalı olur, bu sohbet olduğu gibi kalır.";
            let on = Choice::new(onward::TITLE, onward::Do::Ask(None).into()).about(about);
            rows.push(on.sign(copy));
            rows.extend(self.leave_row());
            return rows;
        }
        let start = match self.apart.starts.get(dir) {
            Some(Err(why)) => {
                let bare = why == huddlemux_core::git::status::NONE;
                let why = if bare {
                    "Bu klasör Git ile izlenmiyor."
                } else {
                    why
                };
                let new = pick(NEW, Place::Copy).about(why.to_owned()).sign(copy);
                rows.push(new.off(true));
                return rows;
            }
            start => start.and_then(|s| s.as_ref().ok()),
        };
        // Whoever chooses it once more does not take the files away.
        let work = self.brings_work();
        let new = pick(NEW, if work { Place::Work } else { Place::Copy }).sign(copy);
        rows.push(match start {
            Some(s) => {
                let about = stays(s, work);
                new.note(from(s.here.as_deref())).about(about)
            }
            None => new.about("Kendi klasörü ve dalı olur."),
        });
        let comes = start.map_or(0, |s| s.comes);
        if comes > 0 {
            let title = format!("Commit edilmemiş {comes} dosya da gelsin");
            let row = Choice::new(title, Act::Work.into()).on(work);
            let row = row.about("Kopyalanır, projede de olduğu gibi kalır.");
            let row = row.sign(Sign::Icon("file"));
            rows.push(Choice {
                switch: true,
                ..row
            })
        }
        if let Some(main) = start.and_then(|s| s.main.as_deref()) {
            let new = pick(NEW, Place::Main).sign(copy);
            let about = format!("{main} dalının bilinen son commit’iyle başlar.");
            rows.push(new.note(from(Some(main))).about(about))
        }
        let setup = Choice::new("Kurulum komutu…", setup::Set::Open.into())
            .note(self.setup_of(dir).unwrap_or_default())
            .about("Yeni kopya hazır olunca bir kez çalışır.")
            .sign(Sign::Icon("shell"));
        rows.push(setup);
        rows.extend(self.local_row(dir));
        let mut others: Vec<_> = start.map_or(&[][..], |s| &s.others).iter().collect();
        others.sort_by_key(|o| std::cmp::Reverse(self.last_in(&o.dir)));
        let others = others.into_iter().take(OTHERS).map(|o| {
            let name = o.branch.clone().unwrap_or_else(|| folder_name(&o.dir));
            go(name, &o.dir).about(told(&o.dir)).sign(copy)
        });
        rows.extend(under("Var olan kopyalar", others.collect()));
        rows.extend(self.leave_row());
        rows
    }
    /// A copy on another computer goes from here, one of this computer from the list of chats.
    fn leave_row(&self) -> Option<Choice> {
        let (by, dir) = self.far_copy()?;
        let row = Choice::new("Kopyayı kaldır…", far::Do::Ask(by, dir).into());
        let about = "Yalnızca klasör gider. Dal ve commit’ler projede kalır.";
        Some(row.about(about).sign(Sign::Icon("trash")))
    }
    /// The main branch may know nothing of what is changed here, so nothing goes there.
    fn brings_work(&self) -> bool {
        self.place_of(self.current()) == Place::Work
    }
    /// When a chat in this folder was used last.
    fn last_in(&self, dir: &Path) -> Option<i64> {
        let rows = self.library.rows.iter().filter(|r| r.chat.cwd == dir);
        rows.map(|r| r.last).max()
    }
    pub(crate) fn needs_copy_before_send(&self) -> bool {
        self.place_of(self.current()) != Place::Here && self.current().movable()
    }
    /// The first message of a chat that gets a copy: the copy comes first, and the words
    /// stay in the box until it is there. None sends at once.
    pub(crate) fn copy_first(&mut self) -> Option<Task<Msg>> {
        if !self.needs_copy_before_send() {
            return None;
        }
        let place = self.place_of(self.current());
        let words = self.current().draft.text();
        Some(self.make_copy(words, place == Place::Main, place == Place::Work, None))
    }
    /// Makes a copy for the chat in view. `words` tell what it is for, and `work` says that
    /// the files without a commit come along.
    fn make_copy(
        &mut self,
        words: String,
        main: bool,
        work: bool,
        onward: Option<onward::Onward>,
    ) -> Task<Msg> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (end, over) = mpsc::channel();
        let (halt, stop) = mpsc::channel();
        let far = self.current().ssh.is_some();
        let t = self.tab();
        t.making = Some(Making {
            halt: far.then_some(halt),
            cancel: cancel.clone(),
            since: Instant::now(),
            over: Some(over),
            onward,
        });
        t.error.clear();
        t.notice.clear();
        self.menu = None;
        let t = self.current();
        let (id, dir) = (t.id, self.chat_ground(t));
        let picked = self.picked(&dir).to_vec();
        if far {
            let wish = far::Wish {
                words,
                main,
                work,
                picked,
            };
            return self.make_there(wish, end, stop, cancel);
        }
        let make = move || {
            let _end: mpsc::Sender<()> = end;
            let made = copy::make(&dir, &words, main, &picked, &cancel).map(|mut copy| {
                if work {
                    copy.bring_work(&cancel)
                }
                copy
            });
            match made {
                Ok(copy) if cancel.load(Ordering::Relaxed) => {
                    let _ = copy.undo();
                    Err(String::new())
                }
                made => made.map(|copy| New::Here(Box::new(copy))),
            }
        };
        blocking(make, move |made| Act::Made(id, Box::new(made)).into())
    }
    fn copy_made(&mut self, id: u64, made: Result<New, String>) -> Task<Msg> {
        let place = self.tabs.iter().position(|t| t.id == id);
        let mut making = place.and_then(|i| self.tabs[i].making.take());
        let wanted = place.filter(|_| making.as_ref().is_some_and(|m| !m.stopped()));
        let onward = making.as_mut().and_then(|m| m.onward.take());
        match (made, wanted) {
            (Ok(copy), Some(i)) if onward.is_some() => {
                self.onward_in(i, copy, onward.expect("just seen"))
            }
            (Ok(copy), Some(i)) => self.begin_in(i, copy),
            // The chat was closed, or it was stopped at the last moment.
            (Ok(copy), None) => blocking(move || copy.undo(), |_| Act::Done.into()),
            (Err(why), Some(i)) => {
                let front = i == self.active;
                let t = &mut self.tabs[i];
                t.error = why;
                t.unread = !front;
                self.arrange();
                // The menu tells the same reason, if it is one that lasts.
                if front {
                    self.read_start()
                } else {
                    Task::none()
                }
            }
            (Err(_), None) => Task::none(),
        }
    }
    /// The chat moves into its copy and sends what waits in its box, also behind another one.
    fn begin_in(&mut self, i: usize, copy: New) -> Task<Msg> {
        let behind = onward::behind(copy.left());
        let lost = copy.lost().into_iter().chain(behind);
        let lost = lost.reduce(|all, why| format!("{all} {why}"));
        let joined = match copy {
            New::Here(copy) => {
                let home = self.home_of(&self.tabs[i].chat.cwd).to_owned();
                self.learn(vec![(copy.dir.clone(), home)]);
                self.settle_in(i, copy.dir);
                Task::none()
            }
            New::There(new) => {
                let (dir, joined) = self.far_joins(i, new);
                self.ssh_settle(i, space_of(&dir).unwrap_or_default());
                joined
            }
        };
        let lost = lost.map(|why| self.toast(Toast::error(why)));
        #[cfg(test)]
        {
            self.tabs[i].worker = self.apart.stand_in.take()
        }
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let sent = Task::batch([self.send_written(), self.set_up()]);
        self.active = open;
        self.behind = false;
        self.arrange();
        Task::batch([joined, sent, self.save(), lost.unwrap_or_else(Task::none)])
    }
    /// Gives every copy up that is being made, and says who tells the end of it.
    pub(crate) fn stop_copies(&mut self) -> Vec<mpsc::Receiver<()>> {
        let stop = |t: &mut Tab| t.making.take()?.over.take();
        self.tabs.iter_mut().filter_map(stop).collect()
    }
    /// While a copy is made or files are on their way, the message that waits for it stays as it is.
    pub(crate) fn holds_words(&self, msg: &Msg) -> bool {
        use crate::pictures::Act as Shots;
        self.current().makes()
            && match msg {
                Msg::Edit(action) => action.is_edit(),
                Msg::Picture(act) => matches!(act, Shots::Paste | Shots::Remove(_)),
                Msg::Menu(Menu::Place | Menu::Commands | Menu::Add) | Msg::Switch(_) => true,
                Msg::EditAgain(_) | Msg::Relieve(..) => true,
                Msg::TypeOn(_) | Msg::Write(_) | Msg::Dropped(_) | Msg::Attach(_) => true,
                Msg::Recall(_) | Msg::Mention(_) | Msg::Send | Msg::Shelf(_) => true,
                // What a review found is nobody's word.
                Msg::Along(act) => !matches!(
                    act,
                    crate::along::Act::Finds(..)
                        | crate::along::Act::Talk(crate::along::talk::Do::Read(..))
                ),
                _ => false,
            }
    }
    /// Why nothing can be added to the message. It goes as it was, and the box is
    /// emptied behind it.
    pub(crate) fn no_adding(&self) -> Option<&'static str> {
        let goes = self.current().makes();
        goes.then_some("Mesajın gönderiliyor, bitince ekleyebilirsin")
    }
    /// Why no chat can begin in a copy.
    pub(crate) fn no_copy(&self) -> Option<&'static str> {
        let t = self.current();
        if t.ssh.is_some() {
            self.no_far_copy(t)
        } else if t.homeless() {
            Some("Önce klasör aç")
        } else if t.free() {
            Some("Bu sohbetin projesi yok")
        } else {
            let api = |c: Connection| c.api();
            api(t.chat.connection).then_some("Doğrudan API dosyalarda çalışmaz")
        }
    }
}
