//! A message for a chat that a terminal is at work on. Claude Code and Codex take none from
//! outside in the middle of an answer, and two answers at once would not know of each
//! other. So it goes out by itself when that one is complete, or at once in a copy.
use crate::{
    along::Along,
    app::{App, Msg, Tab, focus},
    branch,
    composer::queue::{drawer, small_main, small_press},
    fit::fit,
    follow::before,
    pictures::Shot,
    theme::Ink,
    view::{El, glyph, small},
    worker::{Command, Message},
};
use huddlemux_core::archive::follow::State;
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{row, text_editor::Content},
};
use std::time::{Duration, Instant};

const COPY: &str = "Kopyada hemen gönder";
/// So long an assistant may take to say whether it can copy the chat.
const COPYING: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub enum Act {
    /// At once, in a new chat that knows what was said before the answer that is written now.
    Copy(u64),
    /// At once in this chat: where no copy can be made, and after an answer that was broken
    /// off.
    Now(u64),
    /// Back into the message box.
    Back(u64),
    /// The copy is there, with the message in its box.
    Go(u64),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::After(act)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Waits,
    /// It goes along with the copy that is being made of the chat.
    Copied(Instant),
    /// Its files are on their way to the other computer.
    Goes,
    /// The answer was broken off, or the message could not go out. The user has to say.
    Asks,
}
#[derive(Clone, Debug)]
pub struct Held {
    pub message: Message,
    stage: Stage,
}
/// What stands in the box while another message goes out.
struct Beside {
    turn: u64,
    draft: Content,
    pictures: Vec<Shot>,
    along: Along,
    /// The open field of a note, and the pasted text in view.
    fields: (Option<crate::along::Noting>, Option<u64>),
}

impl Tab {
    /// Keeps what stands in the box until the terminal is done. More goes to the same
    /// message, as the terminal does it.
    pub(crate) fn hold(&mut self) {
        let mut message = self.written();
        self.unload();
        self.draft = Default::default();
        if let Some(old) = self.held.take() {
            message.text = before(&old.message.text, &message.text);
            message.pictures.splice(0..0, old.message.pictures);
        }
        self.held = Some(Held {
            message,
            stage: Stage::Waits,
        });
        self.error.clear();
        self.notice.clear()
    }
    fn held_at(&self) -> Option<Stage> {
        let stage = self.held.as_ref()?.stage;
        Some(match stage {
            // The user has stopped it on the way.
            Stage::Goes if !self.brings() => Stage::Asks,
            stage => stage,
        })
    }
    /// The files that are over there now were those of this message.
    pub(crate) fn held_goes(&self) -> bool {
        self.held.as_ref().is_some_and(|h| h.stage == Stage::Goes)
    }
    fn hold_at(&mut self, stage: Stage) {
        if let Some(held) = &mut self.held {
            held.stage = stage
        }
    }
    /// What the terminal does now. After an answer that did not end as it should the user
    /// is asked, unless the terminal has gone on since.
    pub(crate) fn held_hears(&mut self, state: State) {
        match (state, self.held_at()) {
            (State::Runs, Some(Stage::Asks)) => self.hold_at(Stage::Waits),
            (State::Stopped | State::Lost, _) => self.held_asks(),
            _ => {}
        }
    }
    /// Nobody can say that the answer is complete.
    pub(crate) fn held_asks(&mut self) {
        if self.held_at() == Some(Stage::Waits) {
            self.hold_at(Stage::Asks)
        }
    }
    /// The message for the copy that has just been made of this chat.
    pub(crate) fn goes_along(&mut self) -> Option<Message> {
        let along = |held: &mut Held| matches!(held.stage, Stage::Copied(_));
        self.held.take_if(along).map(|held| held.message)
    }
    pub(crate) fn stays_behind(&mut self) {
        if matches!(self.held_at(), Some(Stage::Copied(_))) {
            self.hold_at(Stage::Waits)
        }
    }
    /// No copy has come of it, and nobody is asked about one any more.
    fn copy_failed(&self) -> bool {
        let late = |stage| matches!(stage, Stage::Copied(at) if at.elapsed() > COPYING);
        self.transfer.is_none() && self.held_at().is_some_and(late)
    }
    fn takes_back(&mut self) {
        if let Some(held) = self.held.take() {
            self.comes_back(held.message)
        }
    }
    fn box_aside(&mut self) -> Beside {
        // A note may be written in this moment.
        let fields = (self.noting.take(), self.pasted.take());
        let (pictures, along) = self.unload();
        Beside {
            turn: self.turn,
            draft: std::mem::take(&mut self.draft),
            pictures,
            along,
            fields,
        }
    }
    fn box_again(&mut self, old: Beside) {
        (self.draft, self.pictures, self.along) = (old.draft, old.pictures, old.along);
        (self.noting, self.pasted) = old.fields;
        if self.turn != old.turn {
            self.held = None
        } else {
            let brings = self.brings();
            self.hold_at(if brings { Stage::Goes } else { Stage::Asks })
        }
    }
    /// Nothing is in the way of a message in this window, and the terminal is known to rest.
    fn at_rest(&self) -> bool {
        let far = self.ssh.as_ref();
        !(self.busy
            || self.loading
            || self.runs_there()
            || self.makes()
            || self.waiting()
            || self.transfer.is_some()
            || far.is_some_and(|s| s.lost || s.asks() || !s.follow.told()))
    }
}

impl App {
    /// Enter, while a terminal is at work on the chat.
    pub(crate) fn hold(&mut self) -> Task<Msg> {
        let t = self.current();
        let held = t.held.as_ref().map_or(0, |held| held.message.text.len());
        if held + t.written().text.len() > crate::composer::MOST {
            self.tab().error = "Mesaj sınırı 96 KiB.".into();
            return Task::none();
        }
        self.tab().hold();
        focus()
    }
    pub(crate) fn held_act(&mut self, act: Act) -> Task<Msg> {
        let (Act::Copy(id) | Act::Now(id) | Act::Back(id) | Act::Go(id)) = act;
        let copy = matches!(act, Act::Go(_));
        if self.current().id != id || self.current().held.is_none() != copy {
            return Task::none();
        }
        match act {
            Act::Copy(_) => {
                self.tab().hold_at(Stage::Copied(Instant::now()));
                self.branch_act(branch::Act::Last(true))
            }
            Act::Now(_) => self.send_held_now(),
            Act::Back(_) => {
                self.tab().takes_back();
                focus()
            }
            Act::Go(_) => self.update(Msg::Send),
        }
    }
    /// Sends what has waited long enough.
    pub(crate) fn let_go(&mut self) -> Task<Msg> {
        for t in self.tabs.iter_mut().filter(|t| t.copy_failed()) {
            t.stays_behind()
        }
        let ready = |t: &&Tab| t.held_at() == Some(Stage::Waits) && t.at_rest();
        let ready: Vec<_> = self.tabs.iter().filter(ready).map(|t| t.id).collect();
        let sent: Vec<_> = ready.into_iter().map(|id| self.send_held(id)).collect();
        Task::batch(sent)
    }
    fn send_held(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let task = self.send_held_here();
        self.active = open;
        self.behind = false;
        task
    }
    /// The same for the chat that counts as the open one meanwhile.
    fn send_held_here(&mut self) -> Task<Msg> {
        // Without the right to write it waits on: the line above the box offers that.
        if self.current().ssh.is_some() && !self.ssh_writable() {
            return Task::none();
        }
        let Some(held) = &self.current().held else {
            return Task::none();
        };
        let cmd = Command::Send(held.message.clone());
        self.keeping_box(|app| app.dispatch(cmd, None))
    }
    /// The user does not want to wait. Both answers go on at once then, and what the
    /// terminal still writes comes too late for this message.
    fn send_held_now(&mut self) -> Task<Msg> {
        let t = self.tab();
        let runs = t.runs_there();
        t.insist(true);
        let sent = self.send_held_here();
        let t = self.tab();
        t.outgrown |= runs && t.log.is_none();
        // Nothing was sent, so it goes on here.
        t.insist(false);
        sent
    }
    /// Lets the held message go out, also once its files are over there (ssh/files.rs). The
    /// box belongs to the next message and stays as it is.
    pub(crate) fn keeping_box(&mut self, send: impl FnOnce(&mut Self) -> Task<Msg>) -> Task<Msg> {
        let old = self.tab().box_aside();
        let sent = send(self);
        self.tab().box_again(old);
        sent
    }
    pub(crate) fn any_held(&self) -> bool {
        let waits = |t: &Tab| matches!(t.held_at(), Some(Stage::Waits | Stage::Copied(_)));
        self.tabs.iter().any(waits)
    }
    /// The line over the message box.
    pub(crate) fn held_line(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let (held, stage) = (t.held.as_ref()?, t.held_at()?);
        let asks = stage == Stage::Asks;
        let shut = t.ssh.is_some() && self.ssh_link().is_some_and(|l| !l.write);
        let words = match stage {
            _ if shut => "Yazmayı açınca gönderilecek",
            Stage::Asks => "Henüz gönderilmedi",
            Stage::Waits if t.runs_there() => "Terminaldeki yanıt bitince gönderilecek",
            Stage::Copied(_) => "Kopya hazırlanıyor",
            Stage::Waits | Stage::Goes => "Gönderiliyor",
        };
        let id = t.id;
        let now = match stage {
            _ if shut => None,
            Stage::Asks => Some(("Gönder", Act::Now(id))),
            Stage::Waits if !t.runs_there() => None,
            Stage::Waits if self.no_branch(true).is_none() => Some((COPY, Act::Copy(id))),
            Stage::Waits => Some(("Yine de gönder", Act::Now(id))),
            Stage::Copied(_) | Stage::Goes => None,
        };
        // Stop takes back what is on its way.
        let back = matches!(stage, Stage::Waits | Stage::Asks);
        let first = held.message.text.lines().find(|l| !l.trim().is_empty());
        let line = row![
            glyph("clock", if asks { c.gold } else { c.muted }, 14.),
            fit(first.unwrap_or_default().trim())
                .size(13.)
                .color(c.fg)
                .width(Fill),
            small(words, c.muted),
            now.map(|(words, act)| small_main(words, act.into())),
            back.then(|| small_press("Vazgeç", Act::Back(id).into()))
        ];
        let line = line.spacing(8).align_y(Center).padding([3, 6]);
        Some(drawer(line, c))
    }
}

#[cfg(feature = "visual-test")]
impl Tab {
    /// For pictures: a terminal has just begun to answer.
    pub(crate) fn terminal_works(&mut self) {
        use huddlemux_core::archive::follow::News;
        self.log = Some(Default::default());
        self.hear(&News {
            fresh: Vec::new(),
            state: State::Runs,
            last: Some(huddlemux_core::time::now()),
        })
    }
}
#[cfg(test)]
mod tests;
