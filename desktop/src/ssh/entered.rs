//! Enter in a moment in which the other computer takes no message: the turn only begins
//! there, or the message before this one is still on its way to the queue. The words stay in
//! the box and go into the queue as soon as they can.
use super::*;
use crate::{along::Along, composer::Line, follow::Action, pictures::Shot};
use iced::widget::text_editor::{Action as Edit, Content, Motion};

const WAITS: &str = "Mesajın, yanıt başlayınca sıraya girecek.";
const STAYS: &str = "Mesajın gönderilmedi. Yazdıkların duruyor.";
/// For a message that was not written in the box of its chat, so that nothing waits there.
pub(crate) const LATER: &str = "Mesajın henüz gitmedi. Yazdıkların duruyor, birazdan yeniden dene.";

/// What stood in the box when Enter was pressed, and beside it.
pub(crate) struct Entered {
    action: Action,
    text: String,
    pictures: Vec<Shot>,
    along: Along,
}

impl Tab {
    /// Whether the host takes the next message in a moment.
    pub(crate) fn enters_soon(&self) -> bool {
        let f = &self.followups;
        let begins = self.ssh.as_ref().is_some_and(|s| s.starting) || self.chat.id.is_none();
        let answers = self.busy && !self.cancelled && self.response.is_some();
        answers && !self.loading && !f.staged && (begins || f.pending.is_some())
    }
    /// Keeps this Enter for later. False when nothing says that its moment will come.
    pub(super) fn enters_later(&mut self, action: &Action) -> bool {
        let sends = matches!(action, Action::Add | Action::AddLive | Action::Steer);
        if !sends || !self.enters_soon() {
            return false;
        }
        let f = &mut self.followups;
        let mut entered = Entered {
            action: action.clone(),
            text: self.draft.text().trim_end().to_owned(),
            pictures: self.pictures.clone(),
            along: self.along.clone(),
        };
        if matches!(f.pending, Some(Action::Add | Action::AddLive)) && !f.beside {
            entered.leave_out(f);
            if entered.is_empty() {
                return true;
            }
        }
        if f.pending.is_none() {
            self.notice = WAITS.into()
        }
        f.entered = Some(entered);
        true
    }
    /// It still stands there as it was, and only more has come.
    fn still_holds(&self, e: &Entered) -> bool {
        self.draft.text().starts_with(&e.text)
            && e.pictures.iter().all(|shot| self.pictures.contains(shot))
            && self.along.holds(&e.along)
    }
    /// How the message in the box goes now. Meanwhile the answer may take no more, or another
    /// message goes into it first.
    fn enters_as(&self, action: Action) -> Action {
        match action {
            Action::Steer | Action::AddLive if !self.steers_draft() => Action::Add,
            Action::Steer if self.followups.directs() => Action::AddLive,
            action => action,
        }
    }
    /// The words have gone into the running answer. What was written after them stays.
    fn leaves_box(&mut self, text: &str) {
        let sent = self.followups.sent().unwrap_or_default().to_owned();
        self.went(&sent);
        let draft = self.draft.text();
        if let Some(rest) = draft.strip_prefix(text) {
            self.draft = Content::with_text(rest.trim_start());
            self.draft.perform(Edit::Move(Motion::DocumentEnd))
        }
    }
}
impl Entered {
    /// The box still shows the message that is on its way to the queue.
    fn leave_out(&mut self, f: &crate::follow::State) {
        if let Some(rest) = self.text.strip_prefix(f.typing.trim_end()) {
            self.text = rest.trim_start().to_owned()
        }
        self.pictures
            .retain(|shot| !f.pending_pictures.contains(shot));
        self.along.went(&f.submitted)
    }
    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.pictures.is_empty() && self.along.is_empty()
    }
}
impl App {
    /// The other computer takes no message for the chat now, but will in a moment.
    pub(crate) fn sends_soon(&self) -> bool {
        self.ssh_writable() && self.current().enters_soon()
    }
    /// Looks after every event whether an Enter that waited can be carried out now.
    pub(crate) fn enters_now(&mut self) -> Task<Msg> {
        let open = self.active;
        let mut tasks = Vec::new();
        for i in 0..self.tabs.len() {
            let t = &mut self.tabs[i];
            // The queue may begin the next turn meanwhile.
            if t.enters_soon() || t.followups.pending.is_some() {
                continue;
            }
            let Some(entered) = t.followups.entered.take() else {
                continue;
            };
            self.active = i;
            self.behind = i != open;
            tasks.push(self.enters(entered))
        }
        self.active = open;
        self.behind = false;
        Task::batch(tasks)
    }
    fn enters(&mut self, e: Entered) -> Task<Msg> {
        // Behind the message before it a command was no command.
        let message = self.judge(&e.text) == Line::Message;
        let t = self.tab();
        if t.notice == WAITS {
            t.notice.clear()
        }
        if !message || t.ssh.is_none() || !t.busy || t.cancelled || !t.still_holds(&e) {
            if t.error.is_empty() {
                t.error = STAYS.into()
            }
            return Task::none();
        }
        let directs = t.followups.direction.is_some();
        let Entered { action, text, .. } = e;
        // Only what was there at that time goes. The rest is still being written.
        let task = self.keeping_box(|app| {
            let t = app.tab();
            (t.draft, t.pictures, t.along) = (Content::with_text(&text), e.pictures, e.along);
            let action = t.enters_as(action);
            app.ssh_follow(action)
        });
        // The queue says when it has an addition. A direction is not in the box any more.
        let t = self.tab();
        if !directs && t.followups.direction.is_some() {
            t.leaves_box(&text)
        }
        task
    }
}
