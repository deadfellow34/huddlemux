//! A chat in a window of its own. That is another run of this program which is only told
//! the name of the chat; what goes with it lies in a file of Ortak's own folder
//! (keep/over.rs), and without that file no window opens. When a window for the chat is
//! there already, it comes to the front.
use crate::{
    app::{App, Msg, Tab, blocking},
    keep::{self, Parcel},
    navigation::{choice, entry},
    post::{LOOK, Post, leave, waits},
    sidebar::act::Which,
    theme::Ink,
    toast::Toast,
    view::{El, cut, icon},
};
use huddlemux_core::{editors, system};
use iced::Task;
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

pub(crate) const TITLE: &str = "Ayrı pencerede aç";
/// `--chat <name>`, with the name that the chat has in the notes.
const FLAG: &str = "--chat";
/// Exit codes of a run that opens no window.
const UNKNOWN: i32 = 2;
const THERE: i32 = 3;
/// How long a new window is watched for a bad start.
const WATCH: Duration = Duration::from_millis(1500);
/// How long a window that is there may take to answer. One that is being closed waits
/// for its assistants first, and has its place until then.
const PATIENCE: Duration = Duration::from_secs(8);
const CALL: &str = "show";
const DEAF: &str = "Bu sohbetin penceresi açık ama yanıt vermiyor. Onu kapatıp yeniden dene.";
/// Letters of a title in a message.
const NAME: usize = 40;

#[derive(Clone, Debug)]
pub enum Act {
    Open(Which),
    /// Whether a window has this chat already.
    Called(String, Found),
    /// The same for a chat that the user wants to see.
    Wanted(String, Found),
    /// The new window has it, or why there is none.
    Sent(String, Result<(), String>),
    /// Another window was asked for the chat of this one.
    Show,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Alone(act)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    None,
    /// It has heard that it is wanted.
    Came,
    Deaf,
}
#[derive(Default)]
pub(crate) struct State {
    own: Option<Own>,
    /// Chats that were asked for and have no window yet.
    asked: HashSet<String>,
}
/// What a window has that was opened for one chat.
pub(crate) struct Own {
    pub key: String,
    /// How others find it. They ask for the chat, not for the window.
    post: Post,
}

/// The place of the window for a chat, among those of computers and of folders.
fn place(key: &str) -> String {
    format!("chat {key}")
}
/// The chat that this run is for, None for the usual window. An error is the exit code.
pub(crate) fn arrive(first: Option<&str>, rest: &[String]) -> Option<Result<Own, i32>> {
    let key = rest.first().filter(|_| first == Some(FLAG))?;
    let home = system::own().ok().filter(|_| keep::real());
    Some(home.map_or(Err(UNKNOWN), |home| enter(&home, key)))
}
fn enter(home: &Path, key: &str) -> Result<Own, i32> {
    system::private(&home.join("locks")).map_err(|_| UNKNOWN)?;
    let post = Post::take(home, &place(key)).ok_or(THERE)?;
    let key = key.to_owned();
    Ok(Own { key, post })
}
/// What the window begins with. Nobody opens one with a name alone.
pub(crate) fn begin(own: &Own) -> keep::Start {
    keep::find_over(&own.key).unwrap_or_else(|| std::process::exit(UNKNOWN))
}
/// Brings the window for this chat to the front, if there is one.
fn call(home: &Path, key: &str, wait: Duration) -> Found {
    let place = place(key);
    let call = Post::call(home, &place);
    let until = Instant::now() + wait;
    let mut left = false;
    loop {
        if left && !waits(&call, CALL) {
            return Found::Came;
        }
        let free = !Post::taken(home, &place);
        let late = Instant::now() >= until;
        if free || late {
            if left {
                let _ = fs::remove_file(&call);
            }
            return if free { Found::None } else { Found::Deaf };
        }
        left = left || leave(&call, CALL);
        thread::sleep(LOOK / 8)
    }
}
/// Starts Ortak a second time. An error says that it is over already.
fn start(key: &str) -> Result<(), String> {
    let program = env::current_exe().map_err(|e| e.to_string())?;
    let mut run = Command::new(program);
    run.arg(FLAG).arg(key);
    match editors::launch(&mut run, WATCH)? {
        Some(status) if !status.success() => Err(match status.code() {
            Some(code) => format!("Çıkış kodu {code}."),
            None => "Pencere hemen kapandı.".into(),
        }),
        _ => Ok(()),
    }
}
fn send(parcel: Parcel) -> Result<(), String> {
    // Tests and pictures start nothing.
    if !keep::real() {
        return Ok(());
    }
    let home = system::own()?;
    parcel.send(&home, start)
}
fn named(title: &str) -> String {
    format!("“{}”", cut(title, NAME))
}
/// Where windows find each other. None in tests and pictures.
fn home() -> Option<PathBuf> {
    system::own().ok().filter(|_| keep::real())
}

impl App {
    /// This window was opened for one chat.
    pub(crate) fn alone_enter(&mut self, mut own: Own) -> Task<Msg> {
        let calls = own.post.listen(|_| Act::Show.into());
        self.alone.own = Some(own);
        calls
    }
    /// The window closes. Whoever wants the chat now opens a new one.
    pub(crate) fn alone_leave(&mut self) {
        if let Some(own) = &mut self.alone.own {
            own.post.hush()
        }
    }
    fn opened_tab(&self, which: Which) -> Option<&Tab> {
        self.tabs.iter().find(|t| Some(t.id) == which.tab)
    }
    /// Why this chat cannot get a window now.
    pub(crate) fn no_window(&self, which: Which) -> Option<&'static str> {
        let tab = self.opened_tab(which);
        if self.is_far() || tab.is_some_and(|t| t.ssh.is_some()) {
            return Some("Uzak bilgisayarın kendi penceresi var");
        }
        let Some(key) = self.key_of(which) else {
            return Some("Önce bir mesaj gönder");
        };
        if self.alone.own.as_ref().is_some_and(|own| own.key == key) {
            return Some("Bu pencere zaten onun için açıldı");
        }
        if self.alone.asked.contains(&key) {
            return Some("Penceresi açılıyor");
        }
        let t = tab?;
        Some(match () {
            () if t.waiting() => "Önce sorulan isteği yanıtla",
            () if t.busy => "Yanıt sürerken yapılamaz",
            () if t.works() => "Arka plandaki iş bitince yapılabilir",
            () if t.sends_later() => "Bekleyen mesajı gidince yapılabilir",
            () if t.makes() => "Kopyası hazırlanıyor",
            () if t.along.reads() => "Eklenen sohbet okunuyor",
            () => return self.loses_words(t),
        })
    }
    /// The row in the menu of a chat. One that cannot be used says why.
    pub(crate) fn window_row(&self, which: Which, c: Ink) -> Option<El<'_>> {
        if self.is_far() || self.opened_tab(which).is_some_and(|t| t.ssh.is_some()) {
            return None;
        }
        Some(match self.no_window(which) {
            None => entry("external", TITLE, Act::Open(which).into(), false, c),
            Some(why) => choice(icon("external", c.muted), TITLE, why, None, None, c),
        })
    }
    /// The chat with this name, wherever the lists have it now.
    fn chat_named(&self, key: &str) -> Which {
        let named =
            |t: &&Tab| t.ssh.is_none() && crate::notes::key(&t.chat).as_deref() == Some(key);
        Which {
            tab: self.tabs.iter().find(named).map(|t| t.id),
            row: self.library.rows.iter().position(|r| r.key == key),
        }
    }
    pub(crate) fn alone_event(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(which) => self.ask_alone(which),
            Act::Called(key, found) => {
                self.alone.asked.remove(&key);
                match found {
                    Found::None => self.go_alone(key),
                    Found::Came => {
                        let words = "Bu sohbetin penceresi zaten açıktı, öne getirildi.";
                        self.toast(Toast::new(words))
                    }
                    Found::Deaf => self.toast(Toast::error(DEAF)),
                }
            }
            // It was just being closed, and what was written there is here now.
            Act::Wanted(key, Found::None) => {
                // The one that says that it comes to the front.
                let _ = self.toast.take_if(|toast| toast.passing());
                self.show_named(&key)
            }
            Act::Wanted(_, Found::Came) => Task::none(),
            Act::Wanted(_, Found::Deaf) => self.toast(Toast::error(DEAF)),
            Act::Sent(key, done) => {
                self.alone.asked.remove(&key);
                let (title, shown) = self.given_away(&key, done.is_ok());
                let Err(why) = done else {
                    return shown;
                };
                log::warn!("a window for one chat: {why}");
                let words = format!(
                    "{} ayrı pencerede açılamadı, burada duruyor. {why}",
                    named(&title)
                );
                Task::batch([shown, self.toast(Toast::error(words))])
            }
            Act::Show => self.show_own(),
        }
    }
    fn ask_alone(&mut self, which: Which) -> Task<Msg> {
        self.close_popup();
        if let Some(why) = self.no_window(which) {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let Some(key) = self.key_of(which) else {
            return Task::none();
        };
        self.alone.asked.insert(key.clone());
        let look = {
            let key = key.clone();
            move || home().map_or(Found::None, |home| call(&home, &key, PATIENCE))
        };
        blocking(look, move |found| Act::Called(key.clone(), found).into())
    }
    /// A chat that has a window of its own does not open here as well: that window comes
    /// to the front. None: there is no such window.
    pub(crate) fn shown_alone(&mut self, row: usize) -> Option<Task<Msg>> {
        self.shown_in(home(), row)
    }
    fn shown_in(&mut self, home: Option<PathBuf>, row: usize) -> Option<Task<Msg>> {
        let row = self.library.rows.get(row)?;
        let own = self.alone.own.as_ref();
        if self.is_far() || own.is_some_and(|own| own.key == row.key) {
            return None;
        }
        let (key, title) = (row.key.clone(), named(&row.title));
        if self.alone.asked.contains(&key) {
            self.close_popup();
            let words = format!("{title} ayrı pencerede açılıyor.");
            return Some(self.toast(Toast::new(words)));
        }
        let home = home.filter(|home| Post::taken(home, &place(&key)))?;
        self.close_popup();
        let words = format!("{title} kendi penceresinde açık, o öne geliyor.");
        let told = self.toast(Toast::new(words));
        let look = {
            let key = key.clone();
            move || call(&home, &key, PATIENCE)
        };
        let called = blocking(look, move |found| Act::Wanted(key.clone(), found).into());
        Some(Task::batch([told, called]))
    }
    /// No window has the chat, so it goes to a new one. An answer may have begun since
    /// the user asked for that.
    fn go_alone(&mut self, key: String) -> Task<Msg> {
        let which = self.chat_named(&key);
        if let Some(why) = self.no_window(which) {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let title = match (self.opened_tab(which), which.row) {
            (Some(t), _) => t.title.clone(),
            (None, Some(i)) => self.library.rows[i].title.clone(),
            _ => return Task::none(),
        };
        let Some((parcel, shown)) = self.give_away(which) else {
            return Task::none();
        };
        self.alone.asked.insert(key.clone());
        let words = format!("{} ayrı pencerede açılıyor.", named(&title));
        let told = self.toast(Toast::new(words));
        let sent = blocking(
            move || send(parcel),
            move |done| Act::Sent(key.clone(), done).into(),
        );
        Task::batch([shown, told, sent])
    }
    /// Comes to the front with its chat, which may have been closed here meanwhile.
    fn show_own(&mut self) -> Task<Msg> {
        let forward = self.come_forward();
        let Some(key) = self.alone.own.as_ref().map(|own| own.key.clone()) else {
            return forward;
        };
        Task::batch([forward, self.show_named(&key)])
    }
    fn show_named(&mut self, key: &str) -> Task<Msg> {
        let which = self.chat_named(key);
        match (which.tab, which.row) {
            (Some(id), _) => self.update(Msg::Focus(id)),
            (None, Some(row)) => self.update(Msg::Open(row)),
            _ => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests;
