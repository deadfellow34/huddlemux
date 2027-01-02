//! The same for a chat on another computer. The program over there makes the copy, lists it and
//! takes it away (`remote::bridge::copies`). A copy is a project of its own there, so its chat
//! moves to a connection of its own (ssh/joined.rs).
use super::{Act, Apart, New, clear::BUSY, onward};
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    reader::{ground, space_of},
    ssh::{Link, Profile, joined::Reached},
    toast::Toast,
    touched::{There, read},
};
use huddlemux_core::{
    fork::Fork,
    git::copy::{Local, Start},
    remote::{
        bridge::copies::{
            FEATURE,
            told::{self, Going, Made, Place},
        },
        random_code,
    },
};
use iced::Task;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

pub(crate) const BEHIND: &str = "Uzak bilgisayardaki Huddlemux’u güncelle";
const AWAY: &str = "Önce bağlan";
const SHUT: &str = "Önce mesaj kutusunun üstünden yazmayı aç";
const STRANGE: &str = "Uzak bilgisayarın yanıtı okunamadı. Yeniden dene.";
const WAITS: &str =
    "Bu kopyadaki bir sohbette gönderilmemiş mesajın var. Önce onu gönder ya da sil.";

#[derive(Clone, Debug)]
pub enum Do {
    /// Where the project of this connection stands.
    Stands(String, Place),
    /// What a copy of it could begin with.
    Begins(PathBuf, Box<Result<(Start, Local), String>>),
    /// The chat in view goes on in this folder: the project, or another copy of it.
    Enter(PathBuf),
    Entered(u64, Box<Result<Reached, String>>),
    /// The copy in this folder is to go. The project that it is asked of comes first.
    Ask(String, PathBuf),
    Asked(Box<Result<Leaving, String>>),
    /// The user said yes, or no.
    Answer(bool),
    Gone(String, PathBuf, Result<String, String>),
    /// The copies of the projects that are connected, for the page with all of them.
    Listed(u64, super::far_list::Heard),
}
impl From<Do> for Msg {
    fn from(what: Do) -> Self {
        Act::Far(what).into()
    }
}

/// Connects to another project of the computer.
pub(crate) type Reach =
    Arc<dyn Fn(&Profile, &str, bool, Arc<AtomicBool>) -> Result<Reached, String> + Send + Sync>;
/// The program on the other computer, and the way to its other projects.
#[derive(Clone)]
pub struct Host {
    there: There,
    profile: Profile,
    reach: Reach,
}
impl Host {
    pub(super) fn of(link: &Link) -> Self {
        Self {
            there: There::of(link),
            profile: link.profile.clone(),
            // Tests and pictures reach nobody.
            reach: match cfg!(any(test, feature = "visual-test")) {
                true => Arc::new(|_, _, _, _| Err("Ağ yok.".into())),
                false => Arc::new(Reached::go),
            },
        }
    }
    pub(super) fn ask(&self, request: Value) -> Result<Value, String> {
        // Its sender lives as long as the request, so nobody stops it.
        let (_goes_on, stop) = mpsc::channel();
        self.there.asks(FEATURE, request, &stop)
    }
    fn drops(&self, copy: &str) {
        // One that cannot be reached any more takes it away by itself.
        let _ = self.ask(json!({"action":"drop","copy":copy}));
    }
}
/// A new copy on the other computer, with the connection to it.
pub struct Fresh {
    pub(super) made: Made,
    /// The name that this window has given it.
    copy: String,
    reached: Reached,
    host: Host,
}
impl std::fmt::Debug for Fresh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.made.fmt(f)
    }
}
impl Clone for Fresh {
    fn clone(&self) -> Self {
        Self {
            made: self.made.clone(),
            copy: self.copy.clone(),
            reached: self.reached.clone(),
            host: self.host.clone(),
        }
    }
}
impl Fresh {
    /// Nobody wants it. The host takes it away unless it was worked in.
    pub(super) fn give_up(self) {
        self.reached.close();
        self.host.drops(&self.copy)
    }
}
/// What is asked before a copy over there goes.
#[derive(Clone, Debug)]
pub struct Leaving {
    /// The connection that takes it away.
    by: String,
    pub(super) going: Going,
}
impl Leaving {
    /// It is about this copy.
    pub(super) fn is(&self, host: &str, dir: &Path) -> bool {
        self.by.split('#').next() == Some(host) && self.going.dir == dir
    }
}
/// How a copy is wished.
pub(super) struct Wish {
    pub words: String,
    pub main: bool,
    pub work: bool,
    pub picked: Vec<String>,
}
/// Runs on a worker. `stop` ends the wait, and `cancel` says that nobody wants the copy.
fn make(
    host: Host,
    wish: Wish,
    cancel: &Arc<AtomicBool>,
    stop: &mpsc::Receiver<()>,
) -> Result<Fresh, String> {
    let copy = random_code()?;
    let Wish {
        words,
        main,
        work,
        picked,
    } = wish;
    let ask = json!({
        "action":"make","copy":copy,"words":words,"main":main,"work":work,"picked":picked
    });
    let stopped = || cancel.load(Ordering::Relaxed);
    let given_up = |why: String| {
        host.drops(&copy);
        Err(if stopped() { String::new() } else { why })
    };
    let told = host.there.asks(FEATURE, ask, stop);
    let made = match told.and_then(|v| read(&v, Made::read).ok_or_else(|| STRANGE.into())) {
        Ok(made) if !stopped() => made,
        Ok(_) => return given_up(String::new()),
        Err(why) => return given_up(why),
    };
    // The copy was wished where writing is allowed.
    let reached = match (host.reach)(&host.profile, &made.project, true, cancel.clone()) {
        Ok(reached) => reached,
        Err(why) => {
            return given_up(format!(
                "Kopyaya bağlanılamadı, bu yüzden kopya kaldırıldı. {why}"
            ));
        }
    };
    let kept = host.ask(json!({"action":"keep","copy":copy}));
    if let Some(why) = kept.err().or_else(|| stopped().then(String::new)) {
        reached.close();
        return given_up(why);
    }
    Ok(Fresh {
        made,
        copy,
        reached,
        host,
    })
}

impl Apart {
    /// Leaves the question whether a copy may go.
    pub(crate) fn unask(&mut self) -> bool {
        self.leaving.take().is_some() | self.all.unask()
    }
    /// What the other computer calls the folder that this one stands for.
    fn named(&self, dir: &Path) -> Option<&str> {
        self.far.get(dir).map(String::as_str)
    }
}
impl App {
    /// The folder that a chat works in, or what stands for the project on another computer.
    pub(crate) fn chat_ground(&self, t: &Tab) -> PathBuf {
        match &t.ssh {
            Some(s) => ground(&s.space),
            None => t.chat.cwd.clone(),
        }
    }
    /// A folder as the user knows it.
    pub(crate) fn told_dir(&self, dir: &Path) -> String {
        let Some(space) = space_of(dir) else {
            return crate::platform::tilde(dir);
        };
        let link = self.ssh.links.get(space).map(|l| l.dir.as_str());
        link.or_else(|| self.apart.named(dir))
            .unwrap_or_default()
            .to_owned()
    }
    /// Why no copy of the project of this chat can be made over there.
    pub(super) fn no_far_copy(&self, t: &Tab) -> Option<&'static str> {
        let space = &t.ssh.as_ref()?.space;
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed());
        match link {
            None => Some(AWAY),
            Some(l) if !l.knows(FEATURE) => Some(BEHIND),
            Some(l) if !l.write => Some(SHUT),
            Some(_) => None,
        }
    }
    fn far_host(&self, space: &str) -> Option<Host> {
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed());
        let host = link.filter(|l| l.knows(FEATURE)).map(Host::of);
        #[cfg(any(test, feature = "visual-test"))]
        let host = host.map(|host| match self.apart.reach.clone() {
            Some(reach) => Host { reach, ..host },
            None => host,
        });
        host
    }
    /// Asks where the project of the chat in view stands. The host reads two small files.
    pub(super) fn ask_stands(&mut self, space: String) -> Task<Msg> {
        let Some(host) = self.far_host(&space) else {
            // It is asked as soon as it is connected.
            self.apart.seen = None;
            return Task::none();
        };
        let ask = move || {
            let told = host.ask(json!({"action":"place"})).ok()?;
            read(&told, |v| Some(Place::read(v)))
        };
        blocking(ask, move |place| match place {
            Some(place) => Do::Stands(space.clone(), place).into(),
            None => Act::Done.into(),
        })
    }
    /// Asks Git over there what a copy could begin with.
    pub(super) fn ask_begins(&self, dir: PathBuf) -> Task<Msg> {
        let Some(host) = space_of(&dir).and_then(|space| self.far_host(space)) else {
            return Task::none();
        };
        let ask = move || {
            let told = host.ask(json!({"action":"start"}))?;
            read(&told, |v| Some(told::read_start(v))).ok_or_else(|| STRANGE.to_owned())
        };
        blocking(ask, move |start| {
            Do::Begins(dir.clone(), Box::new(start)).into()
        })
    }
    pub(super) fn far_apart(&mut self, what: Do) -> Task<Msg> {
        match what {
            Do::Stands(space, place) => return self.far_stands(&space, place),
            Do::Begins(dir, start) => {
                let start = start.map(|(start, local)| {
                    self.apart.locals.insert(dir.clone(), local);
                    start
                });
                return self.began(dir, start);
            }
            Do::Enter(dir) => return self.far_enter(dir),
            Do::Entered(id, there) => return self.far_entered(id, *there),
            Do::Ask(space, dir) => return self.far_leave(space, dir),
            Do::Asked(leaving) => match *leaving {
                Ok(leaving) => self.apart.leaving = Some(leaving),
                Err(why) => return self.toast(Toast::error(why)),
            },
            Do::Answer(yes) => {
                let asked = self.apart.leaving.take().filter(|_| yes);
                return asked.map_or_else(focus, |leaving| self.far_clear(leaving));
            }
            Do::Gone(by, dir, told) => return self.far_gone(&by, &dir, told),
            Do::Listed(turn, heard) => self.apart.all.hears(turn, heard),
        }
        Task::none()
    }
    fn far_stands(&mut self, space: &str, place: Place) -> Task<Msg> {
        let dir = ground(space);
        self.apart.under.insert(dir.clone(), place.under);
        match &place.home {
            Some(home) => {
                let host = space.split('#').next().unwrap_or_default();
                let project = place.project.as_deref().unwrap_or_default();
                let of = ground(&format!("{host}#{project}"));
                // A project that is not open there any more can still be known here.
                if !project.is_empty() || !self.is_copy(&dir) {
                    let named = home.to_string_lossy().into_owned();
                    self.apart.far.insert(of.clone(), named);
                    self.apart.homes.insert(dir.clone(), of);
                }
            }
            None => drop(self.apart.homes.remove(&dir)),
        }
        let t = self.current();
        // The line below the box names the branch.
        let picks = self.chat_ground(t) == dir && self.place_of(t) != super::Place::Here;
        if picks {
            self.read_start()
        } else {
            Task::none()
        }
    }
    /// Another folder of the same project. A chat that has not begun moves there.
    fn far_enter(&mut self, dir: PathBuf) -> Task<Msg> {
        self.menu = None;
        let t = self.current();
        let (id, Some(space)) = (t.id, t.ssh.as_ref().map(|s| s.space.clone())) else {
            return Task::none();
        };
        if let Some(space) = space_of(&dir)
            && self.ssh_joined(space)
        {
            return self.far_moves(id, space);
        }
        let Some(host) = self.far_host(&space) else {
            return self.toast(Toast::error(format!("{AWAY}.")));
        };
        // Of a folder that this window knows it is known whether the user lets it write there.
        // The other one is a copy, which only a project that can be written to opens.
        let write = space_of(&dir).is_none_or(|space| self.ssh_granted(space));
        // The project itself is known by its name, a copy by its folder.
        let project = space_of(&dir).and_then(|space| Some(space.split_once('#')?.1.to_owned()));
        let reach = move || {
            let project = match project {
                Some(project) if !project.is_empty() => project,
                Some(_) => return Err("Projenin klasörü orada açık değil.".into()),
                None => {
                    let told = host.ask(json!({"action":"enter","dir":dir.to_string_lossy()}))?;
                    told["project"].as_str().ok_or(STRANGE)?.to_owned()
                }
            };
            (host.reach)(&host.profile, &project, write, Arc::default())
        };
        blocking(reach, move |there: Result<Reached, String>| {
            Do::Entered(id, Box::new(there)).into()
        })
    }
    fn far_entered(&mut self, id: u64, there: Result<Reached, String>) -> Task<Msg> {
        match there {
            Ok(there) => {
                let (space, joined) = self.ssh_join(there);
                Task::batch([joined, self.far_moves(id, &space)])
            }
            Err(why) => self.toast(Toast::error(format!("Klasör açılamadı. {why}"))),
        }
    }
    /// The chat goes along if it has not begun and is still in view.
    fn far_moves(&mut self, id: u64, space: &str) -> Task<Msg> {
        let t = self.current();
        if t.id == id && t.welcome() && !t.makes() {
            self.ssh_settle(self.active, space);
            return self.activate();
        }
        self.ssh_begins(space, id)
    }
    /// Has the copy made for the chat in view.
    pub(super) fn make_there(
        &mut self,
        wish: Wish,
        end: mpsc::Sender<()>,
        stop: mpsc::Receiver<()>,
        cancel: Arc<AtomicBool>,
    ) -> Task<Msg> {
        let t = self.current();
        let id = t.id;
        let host = t.ssh.as_ref().and_then(|s| self.far_host(&s.space));
        let make = move || {
            let _end: mpsc::Sender<()> = end;
            let host = host.ok_or("Bağlantı kesildi. Yeniden bağlanınca bir daha dene.")?;
            make(host, wish, &cancel, &stop).map(|new| New::There(Box::new(new)))
        };
        blocking(make, move |made| Act::Made(id, Box::new(made)).into())
    }
    /// The connection to the new copy takes its place among the others. Gives the folder that
    /// stands for the copy.
    pub(super) fn far_joins(&mut self, i: usize, new: Box<Fresh>) -> (PathBuf, Task<Msg>) {
        let home = self.home_of(&self.chat_ground(&self.tabs[i])).to_owned();
        let (space, joined) = self.ssh_join(new.reached);
        let dir = ground(&space);
        let named = new.made.dir.to_string_lossy().into_owned();
        self.apart.far.insert(dir.clone(), named);
        self.apart.homes.insert(dir.clone(), home);
        self.apart.under.insert(dir.clone(), true);
        (dir, joined)
    }
    /// Asks what a copy of this project would be, before its chat goes on there.
    pub(super) fn look_there(&self, t: &Tab) -> Task<Msg> {
        let (id, words) = (t.id, t.title.clone());
        let session = t.chat.id.clone().unwrap_or_default();
        let bin = t.chat.connection.provider().bin();
        let host = t.ssh.as_ref().and_then(|s| self.far_host(&s.space));
        let look = move || {
            let ask = json!({"action":"look","words":words,"provider":bin,"chat":session});
            let told = host.ok_or_else(|| AWAY.to_owned()).and_then(|h| h.ask(ask));
            let told = told.and_then(|v| read(&v, told::read_look).ok_or_else(|| STRANGE.into()));
            let whole = told.as_ref().is_ok_and(|(_, whole)| *whole);
            onward::Seen {
                look: told.map(|(look, _)| look),
                whole: Fork::new(&session, None).filter(|_| whole),
            }
        };
        blocking(look, move |seen| {
            onward::Do::Looked(id, Box::new(seen)).into()
        })
    }
    /// The connections to the copy in this folder of the computer that `by` leads to.
    fn far_at(&self, by: &str, dir: &Path) -> Vec<String> {
        let host = by.split('#').next().unwrap_or_default();
        let within =
            |l: &Link| l.profile.id() == host && super::clear::within(Path::new(&l.dir), dir);
        let links = self.ssh.links.iter().filter(|(_, l)| within(l));
        links.map(|(space, _)| space.clone()).collect()
    }
    /// Why the copy cannot go now. Its chats are closed with it.
    fn far_held(&self, by: &str, dir: &Path) -> Option<&'static str> {
        let spaces = self.far_at(by, dir);
        let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| spaces.contains(&s.space));
        let works = |t: &Tab| t.works() || t.makes() || t.runs_there();
        let waits = |t: &Tab| {
            !t.draft.is_empty()
                || t.laden()
                || t.held.is_some()
                || !t.followups.saved_rows().is_empty()
                || t.followups.editing.is_some()
                || t.ssh.as_ref().is_some_and(|s| s.delivery.needs_recovery())
        };
        if self.tabs.iter().filter(there).any(works) {
            return Some(BUSY);
        }
        let waits = self.tabs.iter().filter(there).any(waits);
        waits.then_some(WAITS)
    }
    fn far_leave(&mut self, by: String, dir: PathBuf) -> Task<Msg> {
        self.menu = None;
        self.close_popup();
        if let Some(why) = self.far_held(&by, &dir) {
            return self.toast(Toast::error(why));
        }
        let Some(host) = self.far_host(&by) else {
            return self.toast(Toast::error(format!("{AWAY}.")));
        };
        let ask = move || {
            let ask = json!({"action":"prepare","dir":dir.to_string_lossy()});
            let going = read(&host.ask(ask)?, Going::read).ok_or(STRANGE)?;
            Ok(Leaving { by, going })
        };
        blocking(ask, |leaving| Do::Asked(Box::new(leaving)).into())
    }
    fn far_clear(&mut self, leaving: Leaving) -> Task<Msg> {
        let Leaving { by, going } = leaving;
        let dir = going.dir;
        if let Some(why) = self.far_held(&by, &dir) {
            return self.toast(Toast::error(why));
        }
        let Some(host) = self.far_host(&by) else {
            return self.toast(Toast::error(format!("{AWAY}.")));
        };
        self.apart.all.going = Some(dir.clone());
        let ask = move || {
            let told = host.ask(json!({"action":"clear","token":going.token}))?;
            Ok(told["words"].as_str().ok_or(STRANGE)?.to_owned())
        };
        blocking(ask, move |told| {
            Do::Gone(by.clone(), dir.clone(), told).into()
        })
    }
    fn far_gone(&mut self, by: &str, dir: &Path, told: Result<String, String>) -> Task<Msg> {
        self.apart.all.going = None;
        let words = match told {
            Ok(words) => words,
            Err(why) => return self.toast(Toast::error(why)),
        };
        self.apart.all.far_gone(by, dir);
        let spaces = self.far_at(by, dir).into_iter();
        let gone = spaces.map(|space| {
            let home = self.home_of(&ground(&space)).to_owned();
            let home = space_of(&home).filter(|home| *home != space);
            self.ssh_gone(&space, home)
        });
        let gone: Vec<_> = gone.collect();
        Task::batch([Task::batch(gone), self.toast(Toast::new(words))])
    }
    /// The copy that the chat in view works in, over there: who is asked, and its folder.
    pub(super) fn far_copy(&self) -> Option<(String, PathBuf)> {
        let space = self.current().ssh.as_ref()?.space.clone();
        let link = self.ssh.links.get(&space)?;
        let copy = self.is_copy(&ground(&space));
        copy.then(|| (space, PathBuf::from(&link.dir)))
    }
}

#[cfg(test)]
mod paths {
    use super::super::clear::within;
    use super::*;

    #[test]
    fn git_and_the_host_can_spell_a_windows_copy_differently() {
        for (folder, top, expected) in [
            (r"\\?\C:\proje\kopya", "C:/proje/kopya", true),
            (r"c:\proje\kopya\src", r"\\?\C:\proje\kopya", true),
            (r"C:\Proje\KOPYA\src", "c:/proje/kopya", true),
            (
                r"\\?\UNC\server\share\work\src",
                "//server/share/work",
                true,
            ),
            (r"C:\proje\kopya-b", "C:/proje/kopya", false),
            ("/srv/copy/sub", "/srv/copy", true),
            (r"/srv/copy\sub", "/srv/copy", false),
            ("/srv/COPY/sub", "/srv/copy", false),
        ] {
            assert_eq!(
                within(Path::new(folder), Path::new(top)),
                expected,
                "{folder:?} and {top:?}"
            );
        }
    }

    #[test]
    fn a_recovery_card_keeps_its_worktree_until_it_is_read() {
        let (mut a, _) = App::new();
        a.far("Test", "/srv/copy".into());
        let by = a.current().ssh.as_ref().unwrap().space.clone();
        let folder = PathBuf::from(&a.ssh.links[&by].dir);
        a.tab().recover_held(crate::worker::Message {
            text: "check".into(),
            pictures: vec![],
        });
        assert_eq!(a.far_held(&by, &folder), Some(WAITS));
    }
}
