//! Tells a user who is somewhere else that a chat needs them: a note of the
//! system while Ortak is in the background, a line over the page while another
//! chat is open. The title of the window says it as well.
mod acts;

use crate::{
    app::{App, Msg, Page, Tab},
    kit::{Look, press, segmented, setting},
    notify::{Click, Kind, Note, Notifier, State},
    permit::Want,
    preferences::Set,
    theme::Ink,
    toast::Toast,
    view::{El, cut, short_name, small},
};
use iced::{Task, futures::channel::mpsc, widget::column, window};
use std::{collections::HashMap, time::Instant};

/// What the system is told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    Off,
    /// Only what cannot go on without the user.
    Needed,
    #[default]
    All,
}
impl Level {
    pub const EACH: [(Self, &str); 3] = [
        (Self::Off, "Kapalı"),
        (Self::Needed, "Gerekince"),
        (Self::All, "Hepsi"),
    ];
    pub fn read(n: u8) -> Self {
        Self::EACH.get(n as usize).map_or(Self::All, |(l, _)| *l)
    }
    pub(crate) fn about(self) -> &'static str {
        match self {
            Self::Off => "Huddlemux arka plandayken hiçbir şey bildirilmez.",
            Self::Needed => "Bir sohbet izin, yanıt veya düzeltme beklediğinde bildirilir.",
            Self::All => "Bir sohbet seni beklediğinde ve yanıtı hazır olduğunda bildirilir.",
        }
    }
    fn tells(self, news: News) -> bool {
        match self {
            Self::Off => false,
            Self::Needed => news != News::Ready,
            Self::All => true,
        }
    }
}
/// What a chat has to say to a user who does not look at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum News {
    Ready,
    Failed,
    /// The quota is there again, and the message waits for a word (renewed.rs).
    Late,
    /// The request in front, by its number.
    Waiting(Want, u64),
}
impl News {
    fn of(t: &Tab) -> Option<Self> {
        if let Some(want) = t.wants() {
            let number = t.front().map_or(0, |r| r.key);
            return Some(Self::Waiting(want, number));
        }
        if t.overdue() && !t.busy {
            return Some(Self::Late);
        }
        // The next message of the queue starts at once, here or on the host.
        let queue = &t.followups.queue;
        let goes_on = !queue.rows().is_empty() && !queue.paused;
        if t.busy || goes_on {
            None
        } else if t.unread {
            Some(Self::Failed)
        } else {
            // Its sub-agents go on: the answer is ready with the last of them.
            (t.fresh && !t.goes_on_after()).then_some(Self::Ready)
        }
    }
    /// Nothing of the chat itself: a locked screen may show it.
    fn body(self, t: &Tab) -> String {
        let name = short_name(t.chat.connection);
        match self {
            Self::Ready if t.proposed().is_some() => "Plan hazır, kararını bekliyor.".into(),
            Self::Ready => "Yanıt hazır.".into(),
            Self::Failed => "Yanıt tamamlanamadı.".into(),
            Self::Late => "Kota yenilendi, mesajın senden onay bekliyor.".into(),
            Self::Waiting(want, _) => format!("{name} {}.", want.of_chat()),
        }
    }
    fn kind(self) -> Kind {
        match self {
            Self::Ready => Kind::Ready,
            Self::Failed => Kind::Failed,
            Self::Late | Self::Waiting(..) => Kind::Waiting,
        }
    }
}
#[derive(Default)]
pub struct Alerts {
    /// Notes may reach the system. Not in tests and not while pictures are taken.
    live: bool,
    notifier: Option<Notifier>,
    /// What each chat had to say last, with the turn it was about.
    told: HashMap<u64, (u64, News)>,
    /// Only one delayed reminder per outstanding request.
    reminded: HashMap<u64, (u64, u64)>,
    /// The notes that are still there.
    notes: HashMap<u64, Note>,
    /// Since when.
    since: HashMap<u64, Instant>,
}
impl Alerts {
    pub fn allow(&mut self) {
        self.live = true
    }
    pub fn runs(&self) -> bool {
        self.notifier.is_some()
    }
    /// Why nothing would appear. None as long as nothing is known against it.
    pub fn trouble(&self) -> Option<String> {
        match self.notifier.as_ref()?.state() {
            State::Off(why) => Some(why),
            State::Unknown | State::Ready => None,
        }
    }
    /// Can take half a second.
    pub fn close(&mut self) -> impl FnOnce() + Send + 'static {
        let notifier = self.notifier.take();
        move || drop(notifier)
    }
    fn show(&mut self, note: Note) {
        if let Some(n) = &self.notifier {
            n.show(note.clone())
        }
        self.since.insert(note.chat, Instant::now());
        self.notes.insert(note.chat, note);
    }
    /// One that is not about the state of a chat.
    pub(crate) fn remind(&mut self, note: Note, focused: bool, level: Level) {
        if let Some(n) = self
            .notifier
            .as_ref()
            .filter(|_| !focused && level != Level::Off)
        {
            n.show(note)
        }
    }
    fn take_back(&mut self, chat: u64) {
        self.since.remove(&chat);
        if self.notes.remove(&chat).is_some()
            && let Some(n) = &self.notifier
        {
            n.clear(chat)
        }
    }
}
impl App {
    /// Connects to the notes of the system, unless the user wants none.
    pub(crate) fn listen_to_notes(&mut self) -> Task<Msg> {
        let needed = self.alerts.live && self.prefs.alerts != Level::Off;
        if !needed || self.alerts.notifier.is_some() {
            return Task::none();
        }
        let (tx, clicks) = mpsc::unbounded();
        let clicked = move |click: Click| drop(tx.unbounded_send(click));
        self.alerts.notifier = Some(Notifier::start(clicked));
        Task::run(clicks, acts::message)
    }
    /// The user chose another level.
    pub(crate) fn follow_alerts(&mut self) -> Task<Msg> {
        let chats: Vec<_> = self.alerts.notes.keys().copied().collect();
        for chat in chats {
            self.alerts.take_back(chat)
        }
        self.listen_to_notes()
    }
    /// The row of the settings, with what stands in the way of the notes.
    pub(crate) fn alert_settings(&self, c: Ink) -> El<'_> {
        let level = self.prefs.alerts;
        let each = Level::EACH.map(|(l, title)| (title, l == level, Set::Alerts(l).into()));
        let row = setting("Sistem bildirimleri", level.about(), segmented(each, c), c);
        let trouble = self.alerts.trouble().filter(|_| level != Level::Off);
        let sample = (self.alerts.runs() && level != Level::Off)
            .then(|| press("Örnek göster", Look::Outline, Some(Msg::SampleNote)));
        let trouble = trouble.map(|why| small(why, c.gold));
        column![row, trouble, sample].spacing(10).into()
    }
    /// One to look at, from the settings.
    pub(crate) fn sample_note(&mut self) {
        if let Some(n) = &self.alerts.notifier {
            n.show(Note {
                silent: !self.prefs.outside.sound,
                ..Note::new(0, Kind::Ready, "Huddlemux", "Bildirimler böyle görünür.")
            })
        }
    }
    /// Compares what the chats have to say with what they said before.
    pub(crate) fn tell(&mut self) -> Task<Msg> {
        let covered = self.sheet()
            || self.palette_open()
            || self.chat_covered()
            || self.tasks_whole()
            || self.panel_whole()
            || self.popup.is_some()
            || self.projects;
        let front = self.focused && self.page == Page::Chat && !self.is_mini();
        let open = (front && !covered).then(|| self.current().id);
        let before = std::mem::take(&mut self.alerts.told);
        let (mut tasks, mut toast) = (Vec::new(), None);
        let mut reminder = None;
        let shows_toasts = self.focused && !self.is_mini() && !self.asks_stop();
        let can_remind = shows_toasts && self.toast.is_none() && !self.sheet();
        for t in &self.tabs {
            let news = News::of(t).map(|news| (t.turn, news));
            let seen = open == Some(t.id);
            let new = before.get(&t.id) != news.as_ref();
            if seen || new {
                self.alerts.take_back(t.id)
            }
            let Some((turn, news)) = news else { continue };
            self.alerts.told.insert(t.id, (turn, news));
            let remind = matches!(news, News::Waiting(Want::Permission, _))
                && t.pending.first().is_some_and(|r| {
                    r.at.elapsed().as_secs() >= 60
                        && r.limit.is_none_or(|limit| r.at.elapsed() < limit)
                        && self.alerts.reminded.get(&t.id) != Some(&(turn, r.key))
                });
            if remind && can_remind && reminder.is_none() {
                reminder = Some((t, turn, t.pending[0].key));
            }
            if remind && !self.focused {
                self.alerts.reminded.insert(t.id, (turn, t.pending[0].key));
            } else if seen || !new {
                continue;
            }
            let waiting = matches!(news, News::Waiting(..));
            if !self.focused && self.prefs.alerts.tells(news) {
                let note = self.note(t, news);
                self.alerts.show(note);
                if waiting && self.alerts.live {
                    tasks.push(call_attention())
                }
            }
            if shows_toasts && let News::Waiting(want, _) = news {
                let text = format!("{} {}", cut(&t.title, 44), want.of_chat());
                let told = Toast::waiting(text);
                // What lies over the open chat is closed by whoever has it open.
                toast = Some(match front && t.id == self.current().id {
                    true => told,
                    false => told.action("Aç", Msg::Focus(t.id)),
                })
            }
        }
        // A new request takes priority. Remember a reminder only once it can be shown.
        if toast.is_none()
            && let Some((t, turn, key)) = reminder
        {
            let words = format!("{} bir dakikadır izin bekliyor.", cut(&t.title, 44));
            toast = Some(Toast::waiting(words).action("İsteği göster", Msg::ReviewRequests(t.id)));
            self.alerts.reminded.insert(t.id, (turn, key));
        }
        // An undo that is still offered matters more: the list and the bar say
        // that a chat waits.
        if let Some(toast) = toast.filter(|_| self.toast.as_ref().is_none_or(Toast::passing)) {
            tasks.push(self.toast(toast))
        }
        // Leave pending decisions and undo actions in front. Each burst is
        // announced once, and only while there is still a live reading.
        if self.focused && self.toast.is_none() {
            let here = self.current().id;
            for tab in &mut self.tabs {
                let id = tab.id;
                let warning = tab
                    .crews()
                    .find_map(|a| a.rates.take(a.end.is_none(), &a.agents));
                if let Some(words) = warning {
                    let mut toast = Toast::low(words);
                    if id != here || !front {
                        toast = toast.action("Aç", Msg::Focus(id));
                    }
                    tasks.push(self.toast(toast));
                    break;
                }
            }
        }
        let here = |chat: &u64| self.tabs.iter().any(|t| t.id == *chat);
        self.alerts.reminded.retain(|id, (turn, key)| {
            matches!(self.alerts.told.get(id), Some((current, News::Waiting(_, k))) if current == turn && k == key)
        });
        let gone: Vec<_> = self.alerts.notes.keys().copied().collect();
        for chat in gone.into_iter().filter(|chat| !here(chat)) {
            self.alerts.take_back(chat)
        }
        Task::batch(tasks)
    }
    /// A note was clicked: the window comes to the front with its chat.
    pub(crate) fn come_to(&mut self, chat: u64) -> Task<Msg> {
        let known = self.tabs.iter().position(|t| t.id == chat);
        let open = known.map_or(Task::none(), |i| {
            self.active = i;
            self.activate()
        });
        Task::batch([self.come_forward(), open])
    }
    /// On the task bar this is all there is to see of Ortak.
    pub fn window_title(&self) -> String {
        let t = self.current();
        let count = match self.calls() {
            0 => String::new(),
            n => format!("({n}) "),
        };
        // Two windows are told apart by the first words.
        let there = self.there().map(|p| format!("{} - ", p.name));
        let there = there.unwrap_or_default();
        let title = t.title.trim();
        if t.docs.is_empty() || title.is_empty() {
            format!("{count}{there}Huddlemux Desktop")
        } else {
            format!("{count}{there}{} - Huddlemux Desktop", cut(title, 80))
        }
    }
}
/// Brings the window to the front, whatever stands over it. One that is out of sight
/// needs `App::come_forward`.
pub(crate) fn raise() -> Task<Msg> {
    window::oldest().and_then(|id| {
        let shown = window::minimize(id, false);
        shown.chain(window::gain_focus(id))
    })
}
fn call_attention() -> Task<Msg> {
    window::oldest().and_then(|id| {
        let kind = window::UserAttention::Informational;
        window::request_user_attention(id, Some(kind))
    })
}

#[cfg(test)]
mod tests;
