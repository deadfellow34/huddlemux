//! A limit for what is spent, at the prices of the API: for one chat, and for a day. Who
//! goes over it hears of it once. If the user wants that, the work is stopped too.
use crate::{
    app::{App, Msg, Page, Tab},
    kit::{group, pick, setting, switch},
    notes,
    preferences::Set,
    theme::Ink,
    toast::Toast,
    view::El,
};
use huddlemux_core::{json::Value, time};
use iced::Task;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

/// Limits that can be chosen, in dollars.
const STEPS: [u32; 10] = [0, 2, 5, 10, 20, 50, 100, 250, 500, 1000];
/// While something runs the sums are read again so often.
const LOOK: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cap {
    /// Dollars. 0 is no limit.
    pub chat: u32,
    pub day: u32,
    /// The work stops there.
    pub stop: bool,
}
impl Cap {
    pub fn read(v: &Value<'_>) -> Self {
        let [chat, day, stop] = v.items() else {
            return Self::default();
        };
        let step = |v: &Value<'_>| v.number().filter(|n| STEPS.contains(n)).unwrap_or(0);
        Self {
            chat: step(chat),
            day: step(day),
            stop: stop.yes(),
        }
    }
    pub fn write(self) -> String {
        format!("[{},{},{}]", self.chat, self.day, self.stop)
    }
    fn none(self) -> bool {
        self.chat == 0 && self.day == 0
    }
}
/// What was already said: for each chat the limit it went over, and for a day.
#[derive(Default)]
pub struct Told {
    chats: HashMap<u64, u32>,
    day: Option<(i64, u32)>,
    /// What the projects over SSH have used on a day, and when they were asked.
    far: HashMap<String, Far>,
}
impl Told {
    /// The chat goes on in another tab with another assistant. What was said of it counts there.
    pub(crate) fn goes_on(&mut self, from: u64, to: u64) {
        if let Some(limit) = self.chats.get(&from).copied() {
            self.chats.insert(to, limit);
        }
    }
}
#[derive(Default)]
struct Far {
    asked: Option<Instant>,
    day: i64,
    cost: f64,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// What a project over SSH has used today.
    Told(String, i64, Option<f64>),
    /// Opens the page where the limits stand.
    Open,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Cap(act)
    }
}
/// A choice as the menu shows it.
#[derive(Clone, Copy, PartialEq)]
struct Step(u32);
impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Sınır yok"),
            n => write!(f, "{} $", huddlemux_core::hud::amount(n.into())),
        }
    }
}

impl App {
    /// What was spent today, on this computer and in the open projects over SSH.
    pub(crate) fn spent_today(&self) -> f64 {
        let today = time::day(time::now());
        let far = self.capped.far.values().filter(|far| far.day == today);
        let here = match self.library.day == today {
            true => self.library.today,
            false => 0.,
        };
        here + far.map(|far| far.cost).sum::<f64>()
    }
    fn ask_far(&mut self) -> Task<Msg> {
        let spaces = self.far_spaces(|t| t.busy || t.runs_there());
        let today = time::day(time::now());
        let mut tasks = Vec::new();
        for (space, works) in spaces {
            let far = self.capped.far.entry(space.clone()).or_default();
            let old = far.asked.is_none_or(|at| works && at.elapsed() > LOOK);
            if !old && far.day == today {
                continue;
            }
            // One answer of a day is enough while nothing runs.
            if far.asked.is_some_and(|at| at.elapsed() <= LOOK) {
                continue;
            }
            far.asked = Some(Instant::now());
            tasks.push(self.far_cost(space.clone(), move |cost| {
                Act::Told(space.clone(), today, cost).into()
            }))
        }
        Task::batch(tasks)
    }
    /// What a chat has used up to now with all of its assistants, as far as it is known.
    fn chat_spent(&self, t: &Tab) -> f64 {
        let told = t.book.told.as_ref().map_or(0., |told| told.stats.usd);
        let key = notes::key(&t.chat).filter(|_| t.ssh.is_none());
        let logged = key.and_then(|key| self.library.spent.get(&key).copied());
        let now = told.max(logged.unwrap_or(0.)).max(t.state.stats.usd);
        now + self.earlier_usd(t)
    }
    /// Over a limit that stops the work. What goes on by itself asks this first.
    pub(crate) fn spent_out(&self, id: u64) -> bool {
        let cap = self.prefs.cap;
        let chat = self.tabs.iter().find(|t| t.id == id);
        let chat = chat.is_some_and(|t| cap.chat > 0 && self.chat_spent(t) >= cap.chat.into());
        cap.stop && (chat || cap.day > 0 && self.spent_today() >= cap.day.into())
    }
    fn stop_behind(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let behind = std::mem::replace(&mut self.behind, i != self.active);
        let task = self.stop_there(i);
        self.behind = behind;
        task
    }
    /// After every message.
    pub(crate) fn watch_cap(&mut self) -> Task<Msg> {
        let cap = self.prefs.cap;
        if cap.none() {
            return Task::none();
        }
        let works = |t: &Tab| t.busy || t.runs_there();
        let old = !self.scanning && self.scanned.elapsed() > LOOK;
        let look = match old && self.tabs.iter().any(works) {
            true => self.scan(true),
            false => Task::none(),
        };
        let look = match cap.day {
            0 => look,
            _ => Task::batch([look, self.ask_far()]),
        };
        let today = time::day(time::now());
        let day = cap.day > 0
            && self.spent_today() >= cap.day.into()
            && self.capped.day != Some((today, cap.day));
        let over = |t: &&Tab| {
            cap.chat > 0
                && works(t)
                && self.capped.chats.get(&t.id) != Some(&cap.chat)
                && self.chat_spent(t) >= cap.chat.into()
        };
        let chats: Vec<_> = self.tabs.iter().filter(over).map(|t| t.id).collect();
        if !day && chats.is_empty() {
            return look;
        }
        if day {
            self.capped.day = Some((today, cap.day))
        }
        let mut stopped = false;
        for t in &mut self.tabs {
            if chats.contains(&t.id) {
                self.capped.chats.insert(t.id, cap.chat);
            }
            if cap.stop && t.ssh.is_none() && (day || chats.contains(&t.id)) {
                stopped |= t.busy;
                t.halt_work()
            }
        }
        // An answer on another computer is stopped over its connection.
        let far =
            |t: &&Tab| cap.stop && t.busy && t.ssh.is_some() && (day || chats.contains(&t.id));
        let far: Vec<_> = self.tabs.iter().filter(far).map(|t| t.id).collect();
        let tasks: Vec<_> = far.iter().map(|id| self.stop_behind(*id)).collect();
        // Only what has really been told to stop is said to have stopped.
        stopped |= self.tabs.iter().any(|t| far.contains(&t.id) && t.cancelled);
        let far = Task::batch(tasks);
        let what = match day {
            true => format!("Bugünkü harcama {} $ sınırını geçti.", cap.day),
            false => {
                let first = self.tabs.iter().find(|t| Some(&t.id) == chats.first());
                let title = first.map_or("", |t| t.title.as_str());
                format!(
                    "“{}” {} $ sınırını geçti.",
                    crate::view::cut(title, 40),
                    cap.chat
                )
            }
        };
        let end = if stopped {
            " Yanıt durduruldu, yeni mesajla sürdürebilirsin."
        } else {
            ""
        };
        let toast = Toast::low(format!("{what}{end}")).action("Sınırlar", Act::Open.into());
        Task::batch([look, far, self.toast(toast)])
    }
    pub(crate) fn cap_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Told(space, day, cost) => {
                if let (Some(far), Some(cost)) = (self.capped.far.get_mut(&space), cost) {
                    (far.day, far.cost) = (day, cost)
                }
                Task::none()
            }
            Act::Open => self.update(Msg::Page(Page::Settings)),
        }
    }
    pub(crate) fn cap_settings(&self, c: Ink) -> El<'_> {
        let cap = self.prefs.cap;
        let choose = |now: u32, put: fn(Cap, u32) -> Cap| {
            let on = move |step: Step| Set::Cap(put(cap, step.0)).into();
            pick(STEPS.map(Step).into(), Some(Step(now)), on, c)
        };
        let stop = Set::Cap(Cap {
            stop: !cap.stop,
            ..cap
        });
        let rows = [
            Some(self.cheaper_setting(c)),
            Some(setting(
                "Bir sohbet için",
                "Sohbet API fiyatıyla bu tutarı geçince bir kez söylenir.",
                choose(cap.chat, |cap, chat| Cap { chat, ..cap }),
                c,
            )),
            Some(setting(
                "Bir gün için",
                "Bu bilgisayardaki ve bağlı SSH projelerindeki sohbetlerin bugünkü toplamı. Fiyatı bilinmeyen modeller sayılmaz.",
                choose(cap.day, |cap, day| Cap { day, ..cap }),
                c,
            )),
            Some(setting(
                "Sınırda durdur",
                "Süren yanıt durur, sıradaki mesajlar bekler. Yeni mesaj yazarak sürdürebilirsin.",
                switch(cap.stop, stop.into(), c),
                c,
            )),
        ];
        group("Harcama sınırı", rows, c)
    }
}
impl Tab {
    /// Stops the answer of a chat here, and what waits for its end.
    fn halt_work(&mut self) {
        if let Some(worker) = self.worker.as_ref().filter(|_| self.busy) {
            worker.cancel();
            self.cancelled = true;
            self.pending.clear();
            self.notice = crate::app::STOPPING.into()
        }
        self.followups.halt()
    }
}
