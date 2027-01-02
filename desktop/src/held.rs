//! A message for a chat that a terminal is at work on. Claude Code and Codex take none from
//! outside in the middle of an answer, and two answers at once would not know of each
//! other. So it goes out by itself when that one is complete, or at once in a copy.
use crate::{
    along::Along,
    app::{App, Msg, Tab, focus},
    branch,
    composer::queue::{drawer, small_main, small_press},
    fit::fit,
    follow::{Action, before},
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
const FULL: &str = "Önce taslağını gönder veya temizle. Bekleyen mesajın ve ekleri duruyor.";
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
    /// From an earlier run. Only the user may put this message back in the box.
    Recovered,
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
    /// Only recovered messages can wait behind this card. Each needs a click.
    pub(crate) more: std::collections::VecDeque<Message>,
    /// Send turns for this card and those behind it. Zero is an earlier run
    /// or a local hold, both of which precede this run's SSH receipts.
    turns: std::collections::VecDeque<u64>,
    /// Earlier cards already inserted ahead of the user's current draft.
    pub(crate) restored: Option<Message>,
    stage: Stage,
}
impl Held {
    pub(crate) fn cards(&self) -> impl Iterator<Item = (u64, &Message)> {
        self.turns
            .iter()
            .copied()
            .zip(std::iter::once(&self.message).chain(&self.more))
    }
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
    pub(crate) fn held_recovered(&self) -> bool {
        self.held_at() == Some(Stage::Recovered)
    }
    /// An answer never enters draft storage. A send or queue acknowledgement
    /// can still clear the box or remove the submitted text from its start.
    pub(crate) fn can_restore_to_box(&self) -> bool {
        !self.answering()
            && !self.makes()
            && !matches!(self.followups.pending, Some(Action::Add | Action::AddLive))
    }
    pub(crate) fn recover_held(&mut self, message: Message) {
        self.recover_sent(0, message);
    }
    pub(crate) fn recover_sent(&mut self, turn: u64, message: Message) {
        if let Some(held) = &mut self.held {
            let at = held.turns.partition_point(|&n| n <= turn);
            held.turns.insert(at, turn);
            if at == 0 {
                held.more
                    .push_front(std::mem::replace(&mut held.message, message));
            } else {
                held.more.insert(at - 1, message);
            }
            return;
        }
        self.held = Some(Held {
            message,
            more: Default::default(),
            turns: [turn].into(),
            restored: None,
            stage: Stage::Recovered,
        });
    }
    /// A recovery added while another message was in flight must never
    /// inherit that message's permission to send.
    fn take_held(&mut self) -> Option<Message> {
        let mut held = self.held.take()?;
        if let Some(message) = held.more.pop_front() {
            held.turns.pop_front();
            self.held = Some(Held {
                message,
                more: held.more,
                turns: held.turns,
                restored: None,
                stage: Stage::Recovered,
            });
        }
        Some(held.message)
    }
    /// Keeps what stands in the box until the terminal is done. More goes to the same
    /// message, as the terminal does it.
    pub(crate) fn hold(&mut self) {
        if self.held_recovered() {
            self.error = FULL.into();
            return;
        }
        let mut message = self.written();
        if let Some(old) = &self.held {
            message.text = before(&old.message.text, &message.text);
            message
                .pictures
                .splice(0..0, old.message.pictures.iter().cloned());
        }
        // Validate the actual combined message, including the paragraph break,
        // before taking anything from either the held message or the draft.
        if message.text.len() > crate::composer::MOST {
            self.error = "Mesaj sınırı 96 KiB.".into();
            return;
        }
        let files: Vec<_> = message.pictures.iter().map(|s| s.file.clone()).collect();
        if let Err(reason) = huddlemux_core::picture::fit(&files) {
            self.error = reason;
            return;
        }
        self.unload();
        self.draft = Default::default();
        if let Some(held) = &mut self.held {
            held.message = message;
            held.stage = Stage::Waits;
            held.restored = None;
        } else {
            self.recover_held(message);
            self.hold_at(Stage::Waits);
        }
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
        if matches!(self.held_at(), Some(Stage::Copied(_))) {
            self.take_held()
        } else {
            None
        }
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
    /// A drawing replaces the file but keeps its shot key. Removing and
    /// reselecting the same file does the opposite. Both count as edits.
    pub(crate) fn still_has_prefix_files(&self, prefix: &Message) -> bool {
        self.pictures.starts_with(&prefix.pictures)
            && self
                .pictures
                .iter()
                .zip(&prefix.pictures)
                .all(|(now, old)| now.file == old.file)
    }
    /// Rebuild a recovered group only while its exact words and files still
    /// start the draft. Edits and removals must never be undone.
    pub(crate) fn take_recovered_prefix(&mut self, old: &Message) -> bool {
        let draft = self.draft.text();
        if self.still_has_prefix_files(old)
            && let Some(rest) = draft.strip_prefix(old.text.trim_end())
            && (rest.is_empty() || rest.starts_with("\n\n"))
        {
            self.draft = Content::with_text(rest.strip_prefix("\n\n").unwrap_or_default());
            self.pictures.drain(..old.pictures.len());
            return true;
        }
        false
    }
    fn takes_back(&mut self) {
        if let Some(held) = &self.held
            && !self.fits_recovered_draft(&held.message.text, held.message.pictures.len())
        {
            // Cancelling delivery is final even if the draft is full.
            self.hold_at(Stage::Recovered);
            self.error = FULL.into();
            return;
        }
        let restored = self.held.as_mut().and_then(|h| h.restored.take());
        if let Some(mut message) = self.take_held() {
            if self.error == FULL {
                self.error.clear();
            }
            if let Some(old) = restored
                && self.take_recovered_prefix(&old)
            {
                message.text = before(&old.text, &message.text);
                message.pictures.splice(0..0, old.pictures);
            }
            if let Some(next) = &mut self.held {
                next.restored = Some(message.clone());
            }
            self.comes_back(message);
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
        if self.held_recovered() {
            return;
        }
        if self.turn != old.turn {
            let _ = self.take_held();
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
        // A second Enter cannot merge a new draft into a message already
        // reserved for a copy and redirect both back to the original chat.
        if matches!(self.current().held_at(), Some(Stage::Copied(_))) {
            return self.toast(crate::toast::Toast::error("Kopya hazırlanıyor"));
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
        if self.current().held_recovered() && !matches!(act, Act::Back(_)) {
            return Task::none();
        }
        match act {
            Act::Copy(_) => {
                self.tab().hold_at(Stage::Copied(Instant::now()));
                self.branch_act(branch::Act::Last(true))
            }
            Act::Now(_) => self.send_held_now(),
            Act::Back(_) if !self.current().can_restore_to_box() => {
                // A stale click must not take the answer's focus. Cancelling
                // a live hold still revokes its permission to send.
                if matches!(self.current().held_at(), Some(Stage::Waits | Stage::Asks)) {
                    self.tab().hold_at(Stage::Recovered);
                }
                Task::none()
            }
            Act::Back(_) => {
                self.tab().takes_back();
                Task::batch([self.current().read_pictures(), focus()])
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
    /// box belongs to the next message and stays as it is. A command like /new opens another
    /// chat meanwhile, which gets the words only when it took the place of this one.
    pub(crate) fn keeping_box(&mut self, send: impl FnOnce(&mut Self) -> Task<Msg>) -> Task<Msg> {
        let id = self.current().id;
        let old = self.tab().box_aside();
        let sent = send(self);
        let own = self.tabs.iter().position(|t| t.id == id);
        self.tabs[own.unwrap_or(self.active)].box_again(old);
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
        let asks = matches!(stage, Stage::Asks | Stage::Recovered);
        let shut = t.ssh.is_some() && self.ssh_link().is_some_and(|l| !l.write);
        let words = match stage {
            // A transport failure can hide a successful send. Ask the user
            // to check the conversation before putting it back in the box.
            Stage::Recovered if t.ssh.is_some() => "Teslimi denetle",
            Stage::Recovered => "Henüz gönderilmedi",
            _ if shut => "Yazmayı açınca gönderilecek",
            Stage::Asks => "Henüz gönderilmedi",
            Stage::Waits if t.runs_there() => "Terminaldeki yanıt bitince gönderilecek",
            Stage::Copied(_) => "Kopya hazırlanıyor",
            Stage::Waits | Stage::Goes => "Gönderiliyor",
        };
        let id = t.id;
        let now = match stage {
            Stage::Recovered if !t.can_restore_to_box() => None,
            Stage::Recovered => Some(("Kutuya yaz", Act::Back(id))),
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
            (!held.more.is_empty()).then(|| small(format!("+{}", held.more.len()), c.muted)),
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
