//! Terminals beside the chat: a shell in the folder of the project, here or over SSH, with
//! keys, colours and programs that fill the screen. They belong to the folder and not to a
//! chat, live on while nobody looks, and end with the window.
use crate::{
    app::{App, Msg, blocking, focus},
    extra,
    panel::{self, Tab},
    toast::Toast,
};
use iced::{Subscription, Task, futures::stream, widget::operation};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, PoisonError, mpsc::Receiver},
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

mod boxes;
mod colors;
mod flow;
mod glyphs;
mod hands;
mod keys;
mod live;
mod mouse;
mod paint;
mod pty;
#[cfg(feature = "visual-test")]
mod scenes;
mod screen;
mod seat;
mod view;

pub(crate) use hands::took;
use live::{Live, Typed};
use seat::Seat;

pub(crate) const TITLE: &str = "Terminal";
pub(crate) const ORDER: &str = "Terminali aç";
/// Terminals of one folder.
const MOST: usize = 6;
/// The app looks at a terminal that is not in view only so often.
const REST: Duration = Duration::from_secs(1);

/// Something that waits for an answer below the screen.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// These lines would all run at once.
    Paste(String),
    /// A program runs in it.
    Close,
}
struct One {
    live: Arc<Live>,
    seat: Seat,
    /// The folder or the computer, until the program says something better.
    name: String,
    ask: Option<Ask>,
}
#[derive(Default)]
struct Group {
    all: Vec<One>,
    shown: usize,
}
impl Group {
    fn now(&self) -> Option<&One> {
        self.all.get(self.shown)
    }
    fn at(&self, id: u64) -> Option<usize> {
        self.all.iter().position(|one| one.live.id == id)
    }
}
/// Where every terminal says that it has something new.
#[derive(Clone)]
struct Bell {
    to: UnboundedSender<u64>,
    from: Arc<Mutex<Option<UnboundedReceiver<u64>>>>,
}
impl Default for Bell {
    fn default() -> Self {
        let (to, from) = unbounded_channel();
        let from = Arc::new(Mutex::new(Some(from)));
        Self { to, from }
    }
}
impl Hash for Bell {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.from).hash(state)
    }
}
#[derive(Default)]
pub struct Consoles {
    /// By the computer and the folder.
    groups: HashMap<String, Group>,
    count: u64,
    bell: Bell,
}
impl Consoles {
    pub(crate) fn events(&self) -> Subscription<Msg> {
        let rings = Subscription::run_with(self.bell.clone(), |bell| {
            let mut from = bell.from.lock().unwrap_or_else(PoisonError::into_inner);
            // There is one window that listens, as long as it lives.
            let from = from.take();
            stream::unfold(from, |from| async {
                let mut from = from?;
                from.recv().await.map(|id| (id, Some(from)))
            })
        });
        rings.map(|id| Act::Woke(id).into())
    }
    fn one(&mut self, id: u64) -> Option<&mut One> {
        let mut all = self.groups.values_mut().flat_map(|group| &mut group.all);
        all.find(|one| one.live.id == id)
    }
    fn busy(&self) -> impl Iterator<Item = &One> {
        let all = self.groups.values().flat_map(|group| &group.all);
        all.filter(|one| one.live.busy())
    }
}
#[derive(Clone, Debug)]
pub enum Act {
    /// There is something new in it.
    Woke(u64),
    /// Nobody looks at it, and it may ring again.
    Rested(u64),
    New,
    Pick(u64),
    Step(bool),
    /// Closes it, or asks first when a program runs in it.
    Close(u64),
    /// Its program once more, after the end.
    Again(u64),
    /// Several lines are to be pasted.
    Pasted(u64, String),
    /// The answer to what stands below the screen.
    Answer(u64, bool),
    /// The same for a text that the program wants in the clipboard: the one that was shown, or
    /// none.
    Offer(u64, Option<Arc<str>>),
    /// The marked text goes into the message.
    Quote(u64),
    /// Back to the message box.
    Leave,
    /// Writes this line into a terminal, and runs it if a button has said so.
    Type(Result<String, String>, bool),
    /// The line of a button that says run, with the place that it was meant for.
    Runs(Option<String>, Result<String, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Console(act).into()
    }
}
impl Act {
    /// Changes nothing that is kept.
    pub fn quiet(&self) -> bool {
        !matches!(self, Self::Quote(_))
    }
}
fn into_screen() -> Task<Msg> {
    operation::focus(screen::SCREEN)
}

impl App {
    /// The computer and the folder that the terminals of the open chat belong to.
    fn console_key(&self) -> Option<String> {
        let t = self.current();
        match &t.ssh {
            Some(target) => Some(format!("ssh\n{}", target.space)),
            None if t.chat.cwd.as_os_str().is_empty() => None,
            None => Some(format!("\n{}", t.chat.cwd.display())),
        }
    }
    fn console_group(&self) -> Option<&Group> {
        self.extra.consoles.groups.get(&self.console_key()?)
    }
    /// Why none can be opened for this chat.
    fn no_console(&self) -> Option<&'static str> {
        let t = self.current();
        match t.ssh.is_some() {
            true => self.ssh_link().is_none().then_some("Önce bağlan"),
            false => t
                .chat
                .cwd
                .as_os_str()
                .is_empty()
                .then_some("Önce klasör aç"),
        }
    }
    fn console_seat(&self) -> Result<Seat, String> {
        if self.current().ssh.is_none() {
            return Ok(Seat::Here(self.current().chat.cwd.clone()));
        }
        let (bin, mut args) = self.far_seat(None)?;
        // A pasted line that begins with "~." would end the connection. This terminal has a
        // button for that.
        args.splice(0..0, ["-e".into(), "none".into()]);
        Ok(Seat::There(bin, args))
    }
    fn console_start(&mut self, seat: Seat, typed: Option<Typed>) -> Arc<Live> {
        let own = &mut self.extra.consoles;
        own.count += 1;
        let (id, wake) = (own.count, own.bell.to.clone());
        Live::start(id, wake, typed, move || seat.program())
    }
    /// Opens another one in the folder of the chat.
    fn console_new(&mut self, typed: Option<Typed>) -> Task<Msg> {
        if let Some(why) = self.no_console() {
            return self.toast(Toast::error(format!("{why}.")));
        }
        if self.console_group().is_some_and(|g| g.all.len() >= MOST) {
            let words = format!("Bir projede en fazla {MOST} terminal açabilirsin.");
            return self.toast(Toast::error(words));
        }
        let (key, seat) = match (self.console_key(), self.console_seat()) {
            (Some(key), Ok(seat)) => (key, seat),
            (None, _) => return Task::none(),
            (_, Err(why)) => return self.toast(Toast::error(why)),
        };
        let name = match self.far_place() {
            Some((_, _, name)) => name,
            None => crate::sidebar::order::folder_name(&self.current().chat.cwd),
        };
        let live = self.console_start(seat.clone(), typed);
        let group = self.extra.consoles.groups.entry(key).or_default();
        group.all.push(One {
            live,
            seat,
            name,
            ask: None,
        });
        group.shown = group.all.len() - 1;
        into_screen()
    }
    /// The user has gone to the tab. The first terminal opens by itself then, but not when the
    /// panel only follows to another chat.
    pub(crate) fn console_shows(&mut self) -> Task<Msg> {
        let none = self.console_group().is_none_or(|g| g.all.is_empty());
        let opens = match none && self.no_console().is_none() {
            true => self.console_new(None),
            false => into_screen(),
        };
        Task::batch([self.shells_look(), opens])
    }
    /// Whether terminals of this window have a program that would stop with it.
    pub(crate) fn consoles_busy(&self) -> usize {
        self.extra.consoles.busy().count()
    }
    /// Ends all of them. The receivers hear when they are gone.
    pub(crate) fn consoles_close(&mut self) -> Vec<Receiver<()>> {
        let groups = std::mem::take(&mut self.extra.consoles.groups);
        let all = groups.into_values().flat_map(|group| group.all);
        all.map(|one| one.live.close()).collect()
    }
    /// This one is in view.
    fn console_seen(&self, id: u64) -> bool {
        let now = self.console_group().and_then(Group::now);
        self.panel_shows(Tab::Console) && now.is_some_and(|one| one.live.id == id)
    }
    pub(crate) fn console_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Woke(id) if !self.console_seen(id) => {
                let rest = async { tokio::time::sleep(REST).await };
                return Task::perform(rest, move |()| Act::Rested(id).into());
            }
            Act::Woke(id) | Act::Rested(id) => {
                if let Some(one) = self.extra.consoles.one(id) {
                    one.live.heard()
                }
            }
            Act::New => return self.console_new(None),
            Act::Pick(id) => {
                self.console_group_do(|group| {
                    if let Some(at) = group.at(id) {
                        group.shown = at
                    }
                });
                return into_screen();
            }
            Act::Step(back) => {
                self.console_group_do(|group| {
                    let count = group.all.len().max(1);
                    let step = if back { count - 1 } else { 1 };
                    group.shown = (group.shown + step) % count
                });
                return into_screen();
            }
            Act::Close(id) => return self.console_closes(id, false),
            Act::Again(id) => return self.console_again(id),
            Act::Pasted(id, text) => {
                if let Some(one) = self.extra.consoles.one(id) {
                    one.ask = Some(Ask::Paste(text))
                }
            }
            Act::Answer(id, yes) => return self.console_answer(id, yes),
            Act::Offer(id, yes) => return self.console_offered(id, yes),
            Act::Quote(id) => return self.console_quotes(id),
            Act::Leave => return focus(),
            Act::Type(line, runs) => return self.console_types(line, runs),
            Act::Runs(key, _) if key != self.console_key() => {
                return self.toast(Toast::error("Sohbet değişti, komut çalıştırılmadı."));
            }
            Act::Runs(_, line) => return self.console_types(line, true),
        }
        Task::none()
    }
    fn console_group_do(&mut self, what: impl FnOnce(&mut Group)) {
        let key = self.console_key();
        let group = key.and_then(|key| self.extra.consoles.groups.get_mut(&key));
        group.map(what).unwrap_or_default()
    }
    fn console_answer(&mut self, id: u64, yes: bool) -> Task<Msg> {
        let Some(one) = self.extra.consoles.one(id) else {
            return Task::none();
        };
        match one.ask.take().filter(|_| yes) {
            Some(Ask::Close) => return self.console_closes(id, true),
            Some(Ask::Paste(text)) => {
                let bytes = keys::pasted(&text, one.live.mode()).bytes;
                one.live.keys(bytes)
            }
            None => {}
        }
        into_screen()
    }
    fn console_offered(&mut self, id: u64, yes: Option<Arc<str>>) -> Task<Msg> {
        if let Some(one) = self.extra.consoles.one(id) {
            let mut said = one.live.said();
            // Another one that came meanwhile is asked about as well.
            if yes.is_none() || said.offer == yes {
                said.offer = None
            }
        }
        match yes {
            Some(text) => {
                let copied = self.update(Msg::CopyText(text.to_string()));
                Task::batch([copied, into_screen()])
            }
            None => into_screen(),
        }
    }
    /// `sure`: the user knows that a program ends with it.
    fn console_closes(&mut self, id: u64, sure: bool) -> Task<Msg> {
        let Some(one) = self.extra.consoles.one(id) else {
            return Task::none();
        };
        if !sure && one.live.busy() {
            one.ask = Some(Ask::Close);
            return self.console_act(Act::Pick(id));
        }
        // Nobody waits for the end here; the window does when it closes.
        drop(one.live.close());
        for group in self.extra.consoles.groups.values_mut() {
            let Some(at) = group.at(id) else { continue };
            group.all.remove(at);
            if group.shown > at || group.shown >= group.all.len() {
                group.shown = group.shown.saturating_sub(1)
            }
        }
        self.extra.consoles.groups.retain(|_, g| !g.all.is_empty());
        match self.console_group().is_some() {
            true => into_screen(),
            false => focus(),
        }
    }
    fn console_again(&mut self, id: u64) -> Task<Msg> {
        let ready = self
            .console_group()
            .is_some_and(|g| g.at(id).is_some_and(|at| g.all[at].live.over()));
        if !ready {
            return Task::none();
        }
        // The connection or its settings may have been removed in the meantime.
        let seat = match self.console_seat() {
            Ok(seat) => seat,
            Err(why) => return self.toast(Toast::error(why)),
        };
        let live = self.console_start(seat.clone(), None);
        if let Some(one) = self.extra.consoles.one(id) {
            (one.live, one.seat, one.ask) = (live, seat, None)
        }
        into_screen()
    }
    fn console_quotes(&mut self, id: u64) -> Task<Msg> {
        let one = self.extra.consoles.one(id);
        match one.and_then(|one| hands::marked(&one.live)) {
            Some(text) => self.add_to_message(&crate::quote::quoted(&text)),
            None => self.toast(Toast::new("Önce terminalde yazı seç.")),
        }
    }
    /// Opens the tab and writes the line where nobody has typed yet.
    fn console_types(&mut self, line: Result<String, String>, runs: bool) -> Task<Msg> {
        let line = match line {
            Ok(line) if line.chars().any(char::is_control) => Err("Komut tek satır olmalı.".into()),
            line => line,
        };
        let line = match line {
            Ok(line) => line,
            Err(why) => return self.toast(Toast::error(why)),
        };
        if let Some(why) = self.no_console() {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let typed = Typed { line, runs };
        let free = |one: &&One| !one.live.used() && !one.live.over();
        let free = self.console_group().and_then(Group::now).filter(free);
        let task = match free {
            Some(one) => {
                one.live.line(typed);
                Task::none()
            }
            None => self.console_new(Some(typed)),
        };
        // There is one now, so the tab opens none.
        let shows = self.update(panel::Act::Show(Tab::Console).into());
        Task::batch([task, shows])
    }
    /// Whether a line of ours can run beside the chat, on this computer.
    pub(crate) fn console_here(&self) -> bool {
        self.current().ssh.is_none() && self.no_console().is_none()
    }
    /// Finds the line beside the window and runs it in a terminal beside the chat.
    pub(crate) fn console_runs(
        &self,
        line: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Task<Msg> {
        let key = self.console_key();
        blocking(line, move |line| Act::Runs(key.clone(), line).into())
    }
}

#[cfg(all(test, unix))]
mod tests;
