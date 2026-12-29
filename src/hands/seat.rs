//! One sub-agent at work: a chat of Codex without a window. What it says is kept as its
//! report, and what it asks goes to the user by way of the desk.
use super::desk::{Desk, Seen};
use crate::{
    chat::Chat,
    engine::Engine,
    hud::Hud,
    mode::Mode,
    model::Tokens,
    stream::{Answer, Ask, Event, Sink, Steering},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// The most that is kept of a report.
const KEPT: usize = 256 * 1024;
const TICK: Duration = Duration::from_millis(200);
/// Its turn had more rights than the chat has now, and was interrupted.
const NARROWED: &str = "The user has narrowed what you may do, so your turn was interrupted. Go on within the new limits. You worked on this message:";

/// Whatever happens to the thread, nobody waits for ever for its sub-agent.
struct Leaves {
    desk: Arc<Desk>,
    number: u32,
    /// It has said how it ended. Another thread can go on with the sub-agent already.
    done: bool,
}
impl Drop for Leaves {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        self.desk.with(self.number, |m| {
            if m.status.live() {
                m.ends(Err("It ended without a report.".into()))
            }
        });
    }
}

pub(super) fn run(desk: Arc<Desk>, number: u32) {
    let mut leaves = Leaves {
        desk: desk.clone(),
        number,
        done: false,
    };
    let mut engine = Engine::default();
    let Some((mut chat, Some(mut text))) = desk.with(number, |m| (m.chat.clone(), m.next())) else {
        return;
    };
    let base = crate::system::own().unwrap_or_default();
    // The message without what is said beside it.
    let mut given = text.clone();
    loop {
        chat.mode = desk.mode();
        let mut seat = Seat::new(&desk, number, &chat);
        let result = match desk.stands(&chat) {
            Ok(()) => engine.send(&mut chat, &base, &text, &mut seat),
            Err(why) => Err(why),
        };
        seat.show();
        chat.stats = seat.hud.stats;
        if let Some(text) = seat.held.take().or(seat.sent.take()) {
            desk.with(number, |m| m.again(text));
        }
        let cut = result.is_err() && seat.beyond() && !desk.is_stopped(number);
        let (said, result) = seat.said(result);
        let next = desk.with(number, |m| {
            (m.chat, m.said) = (chat.clone(), said);
            let next = match () {
                _ if m.stopped() => None,
                // Without a thread nobody has read the message yet.
                _ if cut && chat.id.is_none() => Some(given.clone()),
                // Nobody can tell whether it was read.
                _ if cut => Some(format!("{NARROWED}\n\n{given}")),
                _ if result.is_ok() => m.next(),
                _ => None,
            };
            next.inspect(|_| m.goes_on())
        });
        if let Some(Some(next)) = next {
            if !cut {
                given.clone_from(&next)
            }
            text = next;
            continue;
        }
        // Its process is gone before it counts as done, so that it needs no memory and
        // another one can open its thread.
        drop(std::mem::take(&mut engine));
        let last = desk.with(number, |m| {
            // After a failure the messages wait until the assistant goes on with it.
            let next = (result.is_ok() && !m.stopped()).then(|| m.next()).flatten();
            match &next {
                Some(_) => m.goes_on(),
                None => m.ends(result),
            }
            next
        });
        match last.flatten() {
            Some(next) => {
                given.clone_from(&next);
                text = next
            }
            None => {
                leaves.done = true;
                return;
            }
        }
    }
}

struct Seat<'a> {
    desk: &'a Arc<Desk>,
    number: u32,
    /// What this turn may do.
    mode: Mode,
    hud: Hud,
    said: String,
    /// Why it failed, in the words for the user.
    trouble: Option<&'static str>,
    /// A message that went into the running turn, until it is known that it was read.
    sent: Option<String>,
    /// The turn did not take it. It becomes the next message.
    held: Option<String>,
    shown: Seen,
    at: Option<Instant>,
}
impl<'a> Seat<'a> {
    fn new(desk: &'a Arc<Desk>, number: u32, chat: &Chat) -> Self {
        let mut hud = Hud::new(chat, &Default::default());
        // Only what this turn uses, beside what the earlier ones did.
        hud.stats = chat.stats;
        Self {
            desk,
            number,
            mode: chat.mode,
            hud,
            said: String::new(),
            trouble: None,
            sent: None,
            held: None,
            shown: Seen::default(),
            at: None,
        }
    }
    /// The chat has less rights now than this turn.
    fn beyond(&self) -> bool {
        self.mode.exceeds(self.desk.mode())
    }
    /// Its report and how the turn ended.
    fn said(self, result: Result<(), String>) -> (String, Result<(), String>) {
        let why = |why: String| match self.trouble {
            Some(more) if more != why => format!("{why} {more}"),
            _ => why,
        };
        (self.said.trim().to_owned(), result.map_err(why))
    }
    fn show(&mut self) {
        self.at = Some(Instant::now());
        let p = &self.hud.progress;
        let known = |word: &str| {
            if word == "auto" {
                String::new()
            } else {
                word.to_owned()
            }
        };
        let seen = Seen {
            model: known(&self.hud.model),
            effort: known(&self.hud.effort),
            phase: p.phase.clone(),
            tools: p.tools as u64,
            tokens: Tokens {
                hour: 0,
                ..self.hud.stats.tokens
            },
        };
        if seen != self.shown {
            self.shown = seen.clone();
            self.desk.with(self.number, |m| m.seen = seen);
        }
    }
}
impl Sink for Seat<'_> {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        if self.said.len() + text.len() <= KEPT {
            self.said.push_str(text)
        }
    }
    fn refresh(&mut self) {
        if self.at.is_none_or(|at| at.elapsed() >= TICK) {
            self.show()
        }
    }
    fn cancelled(&self) -> bool {
        self.desk.is_stopped(self.number) || self.beyond()
    }
    fn session(&mut self, chat: &Chat) {
        self.desk
            .with(self.number, |m| m.chat.id.clone_from(&chat.id));
    }
    fn take_direction(&mut self) -> Option<String> {
        if self.sent.is_some() || self.held.is_some() || self.beyond() {
            return None;
        }
        self.sent = self.desk.next(self.number);
        self.sent.clone()
    }
    fn steering(&mut self, state: Steering) {
        match state {
            Steering::Ready => (),
            Steering::Accepted => self.sent = None,
            Steering::Unconfirmed => self.held = self.sent.take(),
        }
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        if !ask.permission() {
            return Answer::Deny;
        }
        let (desk, number) = (self.desk, self.number);
        let mode = self.mode;
        // What is allowed now would count in a turn that has too many rights.
        let holds = || !desk.is_stopped(number) && !mode.exceeds(desk.mode());
        let answer = desk.ask(number, ask, &mut || alive() && holds());
        if holds() { answer } else { Answer::Deny }
    }
    /// The card of the chat shows it, and that has all the room of a window.
    fn room(&self) -> usize {
        crate::stream::ask::ROOM
    }
    fn patience(&self) -> Option<Duration> {
        None
    }
    fn event(&mut self, e: Event) {
        if let Event::Failure(failure) = e {
            self.trouble = Some(failure.message())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connection::Connection, hands::By};
    use std::sync::mpsc;

    #[test]
    fn a_turn_that_has_more_rights_than_the_chat_is_over() {
        let mut lead = Chat::at(Connection::Claude, std::env::temp_dir(), None).unwrap();
        (lead.hands.by, lead.mode) = (By::Codex, Mode::Full);
        let desk = Arc::new(Desk::new(&lead, mpsc::channel().0, |_, _| ()));
        let chat = Chat {
            mode: Mode::Edits,
            ..lead
        };
        let mut seat = Seat::new(&desk, 1, &chat);
        assert!(!seat.cancelled());
        desk.rule(Mode::Edits);
        assert!(!seat.cancelled(), "it has no more than that");
        desk.rule(Mode::Ask);
        assert!(seat.cancelled() && seat.take_direction().is_none());
        // Nobody can allow it something for the rest of that turn.
        let ask = Ask::new("Komut", "ls");
        assert_eq!(seat.ask(&ask, &mut || true), Answer::Deny);
        // While a card is open the user only narrows it.
        desk.rule(Mode::Edits);
        for (picked, left) in [
            (Mode::Full, Mode::Edits),
            (Mode::Ask, Mode::Ask),
            (Mode::Full, Mode::Ask),
        ] {
            desk.narrow(picked);
            assert_eq!(desk.mode(), left);
        }
        desk.rule(Mode::Full);
        desk.narrow(Mode::Provider);
        assert_eq!(desk.mode(), Mode::Ask, "nobody knows what that allows");
    }
}
