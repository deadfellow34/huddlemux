//! Questions that an assistant goes on without: Codex says them in its answer and works on, and
//! Antigravity ends its answer with them. Only what the provider itself marks as a question
//! comes here; no answer is ever searched for one. They stand on the same card as a question
//! that is waited for. What is answered there goes out at once, as a message.
use super::reply::Reply;
use crate::{
    app::{App, Msg, Tab},
    worker::Request,
};
use huddlemux_core::stream::{Answer, Ask, Question};
use iced::Task;

/// The number of such a request. No provider has given it one.
pub(crate) const OPEN: u64 = u64::MAX;

/// The questions of a turn.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The turn that asked.
    turn: u64,
    questions: Vec<Question>,
    /// None: put away, or answered.
    request: Option<Request>,
}
impl Standing {
    /// As long as nobody has said anything after them.
    fn open(&self, turn: u64) -> Option<&Request> {
        self.request.as_ref().filter(|_| self.turn == turn)
    }
}
/// The request that the card in front is about. One that the assistant waits for goes first.
/// It takes the parts of a chat, so that others of them can be changed meanwhile.
pub(super) fn front<'a>(
    pending: &'a [Request],
    standing: &'a Standing,
    turn: u64,
    free: bool,
) -> Option<&'a Request> {
    let open = || standing.open(turn).filter(|_| free);
    pending.first().or_else(open)
}
impl Tab {
    /// The request that the user can answer now.
    pub(crate) fn front(&self) -> Option<&Request> {
        let free = self.approval.is_none() && !self.loading && !self.cancelled;
        front(&self.pending, &self.standing, self.turn, free)
    }
    /// Nobody waits in the program for the answer, but the assistant has asked.
    pub(crate) fn asks_openly(&self) -> bool {
        self.front().is_some_and(|r| r.key == OPEN)
    }
    /// Something in it is for the user to say, whether the program waits for that or not.
    pub(crate) fn awaits_user(&self) -> bool {
        self.waiting() || self.asks_openly()
    }
    /// The assistant has told which of its questions are open. A host tells them with every word
    /// about the turn, so the ones that were put away stay away.
    pub(crate) fn questions_stand(&mut self, questions: Vec<Question>) {
        let known = &self.standing;
        if known.turn == self.turn && known.questions == questions {
            return;
        }
        let ask = Ask::with_questions("Soru", questions.clone());
        let request = ask
            .fits()
            .then(|| Request::of(self.id, self.turn, OPEN, ask, None));
        self.standing = Standing {
            turn: self.turn,
            questions,
            request,
        };
        // The same number stands for other questions now.
        if self.reply.is_open() {
            self.reply = Reply::default()
        }
    }
    /// The user has said something after them.
    pub(crate) fn questions_close(&mut self) {
        self.standing.request = None
    }
}
impl App {
    /// What the user did on the card of such questions. They stay open when the words do not
    /// get out.
    pub(crate) fn answer_open(&mut self, turn: u64, answer: Answer) -> Task<Msg> {
        let t = self.tab();
        let Some(r) = t.standing.open(turn).cloned() else {
            return Task::none();
        };
        let Answer::Choices(rows) = answer else {
            t.questions_close();
            return Task::none();
        };
        let words = r.ask.told(&rows, t.busy);
        t.questions_close();
        let (sent, task) = self.say(words);
        if !sent {
            self.tab().standing.request = Some(r)
        }
        task
    }
}

#[cfg(test)]
mod tests;
