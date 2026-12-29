//! A message that failed because the quota was used up goes out once more when the
//! quota is renewed. Only a press begins that, it is one try, and it holds only
//! while Ortak runs: a time that passed while the computer slept leads to a question.
use crate::{
    app::{App, Doc, Msg, Tab},
    composer::queue::{drawer, small_main, small_press},
    fit::fit,
    follow::before,
    ssh::Target,
    theme::Ink,
    usage::moment,
    view::{El, glyph, small},
    worker::{Command, Message},
};
use huddlemux_core::{failure::Kind, mode::Mode, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Subscription, Task,
    widget::{
        row,
        text_editor::{Action, Content, Motion},
    },
};
use std::time::Duration;

/// The button on the card, and the command.
pub const TITLE: &str = "Yenilenince gönder";
pub const ORDER: &str = "Kota yenilenince yeniden gönder";
const BACK: &str =
    "Sohbet yeniden okundu. Kotayı bekleyen mesajın kendiliğinden gitmeyecek, kutuda duruyor.";
/// The clocks of two computers differ a little.
const MARGIN: i64 = 30;
/// How often the clock is looked at, and a pause that only sleep makes.
const LOOK: Duration = Duration::from_secs(5);
const SLEPT: i64 = 60;
/// So full counts as used up, in percent.
const EMPTY: f64 = 99.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The last message of this chat goes out when the quota is renewed.
    Wait(u64),
    /// It does not, after all.
    Drop(u64),
    /// It goes out now: the answer to the question.
    Send(u64),
    /// The time to look at the clock.
    Look,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Renewed(act)
    }
}

/// What a chat waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Due {
    /// The turn that failed.
    attempt: u64,
    at: i64,
    /// When the clock was looked at last.
    seen: i64,
    /// The time passed without anyone there. The user is asked.
    missed: bool,
}

/// "14:30’da", the way it is spoken.
fn at_clock(at: i64) -> String {
    let clock = time::clock(at);
    let number = |s: &str| s.parse::<usize>().unwrap_or(0);
    let (hour, minute) = clock.split_once(':').unwrap_or((&clock, "0"));
    // The hour is the last word when it is full.
    let last = Some(number(minute)).filter(|n| *n > 0);
    let last = last.unwrap_or(number(hour));
    let ending = match (last % 10, last / 10) {
        (0, 0 | 1 | 3) | (6 | 9, _) => "da",
        (0, 4) => "ta",
        (3..=5, _) => "te",
        _ => "de",
    };
    format!("{clock}’{ending}")
}
/// The same with the day, when it is another one.
fn when(at: i64, now: i64) -> String {
    let day = moment(at, now);
    let day = day.strip_suffix(&time::clock(at)).unwrap_or_default();
    let day = day.trim_end();
    match day {
        "" | "bugün" => at_clock(at),
        day => format!("{day} {}", at_clock(at)),
    }
}

impl Tab {
    /// What this chat waits for, as long as nothing came after the turn that failed.
    pub(crate) fn due(&self) -> Option<Due> {
        let last = self.docs.last()?.attempt.as_deref()?;
        self.due.filter(|due| due.attempt == last.id)
    }
    /// The time has passed and the user has to say whether the message goes out.
    pub(crate) fn overdue(&self) -> bool {
        self.due().is_some_and(|due| due.missed)
    }
    /// Its message goes out by itself when the quota is renewed.
    pub(crate) fn sends_later(&self) -> bool {
        self.due().is_some_and(|due| !due.missed)
    }
    /// What the list says about it.
    pub(crate) fn due_words(&self) -> Option<String> {
        let due = self.due()?;
        Some(match due.missed {
            true => "Kota yenilendi".into(),
            false => format!("{} gönderilecek", when(due.at, time::now())),
        })
    }
    /// The message that waits, for when the chat is read anew: its messages have other
    /// numbers then.
    pub(crate) fn waits_with(&self) -> Option<Message> {
        self.due()?;
        let input = self.docs.last()?.attempt.as_ref()?.input;
        let mut asked = self.docs.iter().filter(|d| d.input == Some(input));
        asked.next().map(Doc::message)
    }
    /// The chat was read anew. What waited comes back to the box, and nothing is sent by
    /// itself any more.
    pub(crate) fn wait_ends(&mut self, waited: Option<Message>) {
        let Some(message) = waited.filter(|_| self.due().is_none()) else {
            return;
        };
        self.due = None;
        self.comes_back(message);
        self.notice = BACK.into()
    }
    /// A message is in the box again, before what is written there.
    pub(crate) fn comes_back(&mut self, message: Message) {
        let text = before(&message.text, &self.draft.text());
        self.draft = Content::with_text(&text);
        self.draft.perform(Action::Move(Motion::DocumentEnd));
        self.pictures.splice(0..0, message.pictures);
    }
    /// Without the other computer nothing can go out.
    fn cut_off(&self) -> bool {
        self.ssh.as_ref().is_some_and(|far| far.lost)
    }
}
impl App {
    /// The quota of the open chat that is used up and comes back last, and when.
    pub(crate) fn renews(&self) -> Option<(i64, String)> {
        let empty = |r: &huddlemux_core::indicators::Indicator| r.used.is_some_and(|u| u >= EMPTY);
        let empty = self.rights().into_iter().filter(empty);
        empty.filter_map(|r| Some((r.reset?, r.name))).max()
    }
    /// Why the last message cannot wait for the quota.
    pub(crate) fn no_wait(&self) -> Option<&'static str> {
        let t = self.current();
        let last = t.docs.last().and_then(|d| d.attempt.as_deref());
        let quota = |a: &&crate::turn::Attempt| {
            let kind = a.failure.as_ref().map(|f| f.kind);
            kind == Some(Kind::Quota) && a.refusal.is_none() && t.retries(a.id)
        };
        if last.filter(quota).is_none() {
            return Some("Kotası dolan mesaj yok");
        }
        if t.due().is_some() {
            return Some("Zaten bekliyor");
        }
        let known = self.renews().is_some_and(|(at, _)| at > time::now());
        (!known).then_some("Yenilenme zamanı bilinmiyor")
    }
    pub(crate) fn renewed(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Wait(id) => {
                let now = time::now();
                let ready = self.current().id == id && self.no_wait().is_none();
                let Some((at, _)) = self.renews().filter(|_| ready) else {
                    return Task::none();
                };
                let t = self.tab();
                let last = t.docs.last().and_then(|d| d.attempt.as_deref());
                t.due = last.map(|a| Due {
                    attempt: a.id,
                    at: at + MARGIN,
                    seen: now,
                    missed: false,
                });
                // Who chose that has read the failure.
                t.unread = false;
                Task::none()
            }
            Act::Drop(id) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    t.due = None
                }
                Task::none()
            }
            Act::Send(id) => self.send_due(id),
            Act::Look => {
                let due = self.look_at_clock(time::now());
                Task::batch([due, self.let_go()])
            }
        }
    }
    fn look_at_clock(&mut self, now: i64) -> Task<Msg> {
        let mut ready = Vec::new();
        for t in &mut self.tabs {
            let slept = t.due.is_some_and(|due| now - due.seen > SLEPT);
            let Some(due) = t.due().filter(|due| !due.missed) else {
                if !t.overdue() {
                    t.due = None
                }
                continue;
            };
            let over = now >= due.at;
            t.due = Some(Due {
                seen: now,
                missed: over && slept,
                ..due
            });
            if over && !slept {
                ready.push(t.id)
            }
        }
        let sent: Vec<_> = ready.into_iter().map(|id| self.send_due(id)).collect();
        Task::batch(sent)
    }
    /// Sends the message with what the user has chosen for the chat by now. When that
    /// cannot be done, the question stays.
    fn send_due(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let Some(due) = self.tabs[i].due() else {
            return Task::none();
        };
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let task = self.send_waiting(due);
        self.active = open;
        self.behind = false;
        task
    }
    /// The same for the chat that counts as the open one meanwhile.
    fn send_waiting(&mut self, due: Due) -> Task<Msg> {
        let (t, behind) = (self.current(), self.behind);
        if !due.missed && t.ssh.as_ref().is_some_and(Target::asks) {
            // That is over in a moment, and the clock is looked at again soon.
            return Task::none();
        }
        let free = t.transfer.is_none() && !t.cut_off() && !t.runs_there();
        // Whoever presses reads why the other computer takes nothing.
        let free = free && (due.missed || t.ssh.is_none() || self.ssh_writable());
        let message = t.retry(due.attempt).filter(|_| free);
        let turn = t.turn;
        self.tab().due = None;
        let task = message.map(|(input, m)| self.dispatch(Command::Send(m), Some(input)));
        let t = self.tab();
        if t.turn == turn && !t.brings() {
            t.due = Some(Due {
                missed: true,
                ..due
            });
            if behind {
                t.followups.later = None
            }
        }
        task.unwrap_or_else(Task::none)
    }
    pub(crate) fn due_clock(&self) -> Option<Subscription<Msg>> {
        let waits = |t: &Tab| t.due.is_some_and(|due| !due.missed);
        let any = self.tabs.iter().any(waits) || self.any_held();
        any.then(|| iced::time::every(LOOK).map(|_| Act::Look.into()))
    }
    /// The line over the message box.
    pub(crate) fn due_line(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let due = t.due()?;
        let full = t.governed() && t.rights.mode == Mode::Full;
        let (words, note) = match (due.missed, full) {
            (true, _) => (
                format!("Kota {} yenilendi, mesaj gönderilmedi", at_clock(due.at)),
                "",
            ),
            (false, true) => (
                format!("{} gönderilecek", when(due.at, time::now())),
                "Tam yetkiyle. Huddlemux açık kalmalı",
            ),
            (false, false) => (
                format!("{} gönderilecek", when(due.at, time::now())),
                "Huddlemux açık kalmalı",
            ),
        };
        let send = due
            .missed
            .then(|| small_main("Gönder", Act::Send(t.id).into()));
        let line = row![
            glyph("clock", if due.missed { c.gold } else { c.muted }, 14.),
            fit(words).size(13.).color(c.fg).width(Fill),
            small(note, if full { c.gold } else { c.muted }),
            send,
            small_press("Vazgeç", Act::Drop(t.id).into())
        ];
        let line = line.spacing(8).align_y(Center).padding([3, 6]);
        Some(drawer(line, c))
    }
}

#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
pub(crate) mod tests;
