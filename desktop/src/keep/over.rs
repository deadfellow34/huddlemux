//! A chat leaves for a window of its own (alone.rs). Until that window has it, it is
//! still a chat of this one: out of sight, but with its words, and it can come back.
use super::{
    App, Entry, Event, Kept, Start, Store, Task, Words,
    back::blank,
    entry, real,
    store::over::{arrived, put, sweep, take_back},
    words,
};
use crate::{
    app::{Msg, Tab},
    data::Row,
    notes,
    sidebar::act::Which,
    worker::Handle,
};
use huddlemux_core::{
    json::{Value, quote},
    mode::Mode,
    system, time,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// So long the assistant of the chat may take to end here.
const ENDS: Duration = Duration::from_secs(8);
/// So long a window may take to come.
const COMES: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(50);
/// A window is out of sight for some seconds before its run is over. So often, and with
/// this pause, what it leaves is looked for again.
const AGAIN: u8 = 10;
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1000 });

pub(super) const UNFREE: &str = "Bu sohbetteki izin seçimin ayrı pencereye taşınmaz, burada kendi ayarların geçerli. Gerekiyorsa yeniden seç.";

/// A chat on its way.
pub(super) struct Leaving {
    key: String,
    pub(super) entry: Entry,
    /// Where it stood in the list, and whether it was in view.
    tab: Option<(Box<Tab>, usize, bool)>,
    /// What was put by for it, which is in the entry as well.
    shelved: Option<Entry>,
    /// The new window has it, and nobody has told this one yet.
    gone: Arc<AtomicBool>,
    /// Ends when it has arrived or stays here.
    over: Option<mpsc::Receiver<()>>,
}
impl Leaving {
    pub(super) fn gone(&self) -> bool {
        self.gone.load(Relaxed)
    }
}
/// What was written in windows for one chat that are closed now.
#[derive(Clone, Debug)]
pub struct Left {
    words: Vec<Entry>,
    /// Such a window is still there. It may be about to end.
    held: bool,
    /// The search that this belongs to, and how often it looks again.
    search: u64,
    again: u8,
}
/// What the new window gets.
pub(crate) struct Parcel {
    key: String,
    kept: Kept,
    /// The end of the assistant that ran here.
    ends: Option<mpsc::Receiver<()>>,
    gone: Arc<AtomicBool>,
    /// Whoever waits for the end of this hears it when it is dropped.
    _over: mpsc::Sender<()>,
}

/// How freely the assistant may work in the chat. It goes to a new window, and to no file
/// that a later run reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rights {
    /// None for a choice that no file can make.
    mode: Option<Mode>,
    plan: bool,
}
impl Rights {
    fn of(rights: &crate::composer::Rights) -> Self {
        Self {
            mode: Mode::parse(rights.mode.name()),
            plan: rights.plan,
        }
    }
    pub(super) fn encode(self) -> String {
        let mode = quote(self.mode.map_or("", Mode::name));
        format!("[{mode},{}]", self.plan)
    }
    pub(super) fn decode(v: &Value<'_>) -> Option<Self> {
        let [mode, plan] = v.items() else {
            return None;
        };
        Some(Self {
            mode: Mode::parse(mode.text()),
            plan: plan.yes(),
        })
    }
}
impl Entry {
    /// The name of the chat in the notes.
    pub(super) fn key(&self) -> Option<String> {
        Some(notes::key_of(self.connection, self.id.as_ref()?))
    }
    /// A chat that is not open, as it stands in the archive.
    fn of(row: &Row) -> Self {
        let chat = &row.chat;
        Self {
            connection: chat.connection,
            account: chat.account,
            id: chat.id.clone(),
            dir: chat.cwd.clone(),
            space: None,
            model: chat.model.clone(),
            effort: chat.effort.clone(),
            agent_limit: None,
            hands: None,
            context_size: None,
            title: row.title.clone(),
            named: false,
            words: Words::default(),
            place: None,
            open: true,
            active: true,
            at: row.last,
        }
    }
}
impl Parcel {
    /// Hands it over. `begin` starts the window, and says why it is over when it is.
    pub(crate) fn send(
        self,
        home: &Path,
        begin: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let ended = |ends: mpsc::Receiver<()>| {
            // Nothing is ever sent: it is closed when the assistant is gone.
            ends.recv_timeout(ENDS) != Err(mpsc::RecvTimeoutError::Timeout)
        };
        if !self.ends.is_none_or(ended) {
            return Err("Asistan bu pencerede henüz kapanmadı.".into());
        }
        put(home, &self.key, &self.kept)?;
        let begun = begin(&self.key);
        let until = Instant::now() + COMES;
        while begun.is_ok() && !arrived(home, &self.key) && Instant::now() < until {
            thread::sleep(STEP)
        }
        // Whatever has become of that run: whoever has the file has the chat.
        match take_back(home, &self.key) {
            false => {
                self.gone.store(true, Relaxed);
                Ok(())
            }
            true => Err(begun.err().unwrap_or("Pencere açılmadı.".into())),
        }
    }
}
/// What the window for this chat starts with. None: nobody has given it away.
pub(crate) fn find_over(key: &str) -> Option<Start> {
    let home = system::own().ok().filter(|_| real())?;
    find_over_in(&home, key)
}
pub(crate) fn find_over_in(home: &Path, key: &str) -> Option<Start> {
    Some(Start {
        found: Some(Store::over(home, key, time::now())?),
        given: true,
        ..Start::default()
    })
}
/// Removes what no window came for.
pub(super) fn tidy() {
    if let Ok(home) = system::own()
        && real()
    {
        sweep(&home)
    }
}

impl App {
    /// The user comes back to this window or opens a chat. Windows for one chat may have
    /// been closed meanwhile, and what was written in them waits here now.
    pub(crate) fn ask_for_left(&mut self) -> Task<Msg> {
        self.keep.search += 1;
        self.look_for_left(AGAIN, Duration::ZERO)
    }
    fn look_for_left(&self, again: u8, wait: Duration) -> Task<Msg> {
        let store = self.keep.store.clone();
        let Some(store) = store.filter(|_| self.saves() && !self.is_far()) else {
            return Task::none();
        };
        let search = self.keep.search;
        let look = move || {
            let store = store.lock();
            store.map_or_else(|_| Default::default(), |mut s| s.collect(time::now()))
        };
        let look = async move {
            tokio::time::sleep(wait).await;
            tokio::task::spawn_blocking(look).await.unwrap_or_default()
        };
        Task::perform(look, move |(words, held)| {
            let left = Left {
                words,
                held,
                search,
                again,
            };
            Event::Left(left).into()
        })
    }
    pub(super) fn take_left(&mut self, left: Left) -> Task<Msg> {
        let more = match left.again.checked_sub(1) {
            Some(again) if left.held && left.search == self.keep.search => {
                self.look_for_left(again, PAUSE)
            }
            _ => Task::none(),
        };
        if left.words.is_empty() {
            return more;
        }
        for entry in left.words {
            self.shelve(Entry {
                open: false,
                active: false,
                ..entry
            })
        }
        // The chat in view may be one of them.
        self.keep.seen = None;
        self.keep.written = None;
        Task::batch([more, self.remember(Instant::now())])
    }
    /// The words of a chat would not go along whole.
    pub(crate) fn loses_words(&self, tab: &Tab) -> Option<&'static str> {
        let words = words(tab, None);
        if words.carried {
            return Some("Önce aktardığın geçmişi gönder");
        }
        (words.cut || words.short).then_some("Yazdıkların taşınamayacak kadar uzun")
    }
    /// Takes a chat out of this window, for the one that it gets.
    pub(crate) fn give_away(&mut self, which: Which) -> Option<(Parcel, Task<Msg>)> {
        let key = self.key_of(which)?;
        let at = self.tabs.iter().position(|t| Some(t.id) == which.tab);
        let mut new = match (at, which.row.and_then(|i| self.library.rows.get(i))) {
            (Some(at), _) => {
                let t = &self.tabs[at];
                let answer = self.keep.marks.get(&t.id).and_then(|m| m.answer);
                entry(t, words(t, answer), time::now(), true)?
            }
            (None, Some(row)) => Entry::of(row),
            _ => return None,
        };
        // It may have been closed with something in it.
        let shelf = &mut self.keep.shelf;
        let shelved = shelf.iter().position(|e| e.same_chat(&new));
        let shelved = shelved.map(|i| shelf.remove(i));
        if let Some(old) = shelved.clone() {
            new.words = new.words.join(old.words)
        }
        let mut ends = None;
        let mut rights = None;
        let mut shown = Task::none();
        let tab = at.map(|at| {
            let front = at == self.active;
            let mut tab = self.take_out(at);
            ends = tab.worker.take().map(Handle::close);
            rights = tab.governed().then(|| Rights::of(&tab.rights));
            if front {
                shown = self.activate()
            }
            (Box::new(tab), at, front)
        });
        let kept = Kept {
            at: time::now(),
            frame: self.keep.frame,
            chats: vec![Entry {
                open: true,
                active: true,
                ..new.clone()
            }],
            rights,
        };
        let gone = Arc::<AtomicBool>::default();
        let (_over, over) = mpsc::channel();
        self.keep.leaving.push(Leaving {
            key: key.clone(),
            entry: Entry {
                open: false,
                active: false,
                ..new
            },
            tab,
            shelved,
            gone: gone.clone(),
            over: Some(over),
        });
        self.arrange();
        let parcel = Parcel {
            key,
            kept,
            ends,
            gone,
            _over,
        };
        Some((parcel, shown))
    }
    /// Ortak ends. It waits for chats that are just going to a window of their own, so
    /// that its file does not say what is in the one of that window as well.
    pub(crate) fn hand_overs(&mut self) -> Vec<mpsc::Receiver<()>> {
        let leaving = self.keep.leaving.iter_mut();
        leaving.filter_map(|one| one.over.take()).collect()
    }
    /// The chat of a new window comes with what was chosen for it. No other file has that.
    pub(super) fn come_with(&mut self, kept: Kept, given: bool) -> Task<Msg> {
        let rights = kept.rights.filter(|_| given);
        let task = self.come_back(kept);
        if let Some(rights) = rights {
            let t = &mut self.tabs[self.active];
            t.rights.plan = rights.plan;
            t.rights.mode = rights.mode.unwrap_or_default();
            if rights.mode.is_none() {
                self.keep.say(t, UNFREE)
            }
        }
        task
    }
    /// The new window has the chat, or it comes back as it was. Returns its title.
    pub(crate) fn given_away(&mut self, key: &str, gone: bool) -> (String, Task<Msg>) {
        let mut all = self.keep.leaving.iter();
        let Some(at) = all.position(|one| one.key == key) else {
            return (String::new(), Task::none());
        };
        let one = self.keep.leaving.remove(at);
        let (entry, tab, title) = (one.entry.clone(), one.tab, one.entry.title);
        if gone {
            return (title, Task::none());
        }
        let again = |t: &Tab| notes::key(&t.chat).as_deref() == Some(key) && t.ssh.is_none();
        let Some((tab, place, front)) = tab.filter(|_| !self.tabs.iter().any(again)) else {
            // Its words are there when it is shown the next time.
            self.keep.seen = None;
            self.shelve(entry);
            return (title, Task::none());
        };
        self.keep.shelf.extend(one.shelved);
        let here = &mut self.tabs[self.active];
        if front && here.ssh.is_none() && blank(here) {
            // It took the place of the last chat.
            *here = *tab;
            return (title, self.activate());
        }
        let place = place.min(self.tabs.len());
        self.tabs.insert(place, *tab);
        if !front {
            self.active += usize::from(place <= self.active);
            self.arrange();
            return (title, Task::none());
        }
        self.active = place;
        (title, self.activate())
    }
}
