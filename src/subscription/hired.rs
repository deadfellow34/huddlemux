//! The sub-agents that Huddlemux runs for a chat of Claude Code (`hands`), as its connection
//! sees them: they answer over the same pipe, and what they ask goes to the user of the chat.
use super::{Backend, CLOSED, Own, Pipe, claude_mode::Modes, claude_steer::Mail};
use crate::{
    agents::Roster,
    chat::Chat,
    hands::{Ear, Hands, Wish},
    refusal,
    stream::{Answer, Sink, Tool},
};
use std::{
    io::Write,
    sync::{Arc, Mutex, TryLockError},
    time::Instant,
};

type Input = Box<dyn Write + Send>;
/// The input of a program. The thread that answers for the sub-agents writes there as well.
#[derive(Clone)]
pub(super) struct Mouth(Arc<Mutex<Option<Input>>>);
impl Mouth {
    pub(super) fn new(input: Option<Input>) -> Self {
        Self(Arc::new(Mutex::new(input)))
    }
    pub(super) fn say(&self, line: &str) -> Result<(), String> {
        let mut input = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let input = input.as_mut().ok_or("Abonelik süreci kapandı.")?;
        writeln!(input, "{line}")
            .and_then(|()| input.flush())
            .map_err(|_| CLOSED.into())
    }
    /// Does nothing while somebody writes. That can last for ever when the program does not
    /// read any more, and ends with the program.
    pub(super) fn close(&self) {
        let input = match self.0.try_lock() {
            Ok(input) => input,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        drop({ input }.take())
    }
}
/// `lead`: the chat, when it wants such sub-agents.
pub(super) fn open(
    lead: Option<&Chat>,
    input: &Mouth,
) -> Result<(Option<Hands>, Option<Ear>), String> {
    let Some(chat) = lead else {
        return Ok((None, None));
    };
    let input = input.clone();
    // A pipe that is broken is noticed by the turn.
    let say = move |line: &str| _ = input.say(line);
    let (hands, ear) = Hands::open(chat, say).map_err(|e| e.to_string())?;
    Ok((Some(hands), Some(ear)))
}
/// A permission that was refused because nobody could answer it.
fn refused(wish: &Wish, why: refusal::Why) -> Tool {
    Tool {
        id: format!("huddlemux-wish-{}", wish.key),
        kind: wish.ask.action.clone(),
        status: "Reddedildi".into(),
        reason: why.into(),
        ..Default::default()
    }
}

impl Pipe {
    /// While somebody listens: brings the rows up to date and shows what one of them asks.
    pub(super) fn hear_hands(&mut self, rights: &Modes, out: &mut dyn Sink) {
        let Some(hands) = self.hands.take() else {
            return;
        };
        hands.rule(rights.reach(hands.mode()));
        if hands.report(&mut out.state().progress.agents) {
            out.agents()
        }
        if let Some(wish) = hands.wish() {
            let answer = if wish.ask.exceeds(out.room()) {
                out.event(crate::stream::Event::Tool(refused(&wish, refusal::LONG)));
                Answer::Deny
            } else {
                let look = hands.guard(out.picks());
                self.ask_while(out, &wish.ask, &|| {
                    look();
                    hands.waits(wish.key)
                })
            };
            hands.answer(wish.key, answer);
        }
        self.hands = Some(hands)
    }
}
impl Backend {
    pub(super) fn rule_hands(&self) {
        if let Some(hands) = &self.pipe.hands {
            hands.rule(self.rights.reach(hands.mode()))
        }
    }
    /// The same between two turns, where a permission waits for somebody who listens. When
    /// the last of them is done, the assistant gets to know that and goes on by itself.
    pub(super) fn look_at_hands(&mut self, crew: &mut Roster) -> bool {
        let Some(hands) = &self.pipe.hands else {
            return false;
        };
        hands.rule(self.rights.reach(hands.mode()));
        let changed = hands.report(crew);
        if self.own != Own::None {
            return changed;
        }
        if hands.wish().is_some() {
            if self.hears() {
                (self.own, self.helpers.since) = (Own::Asks, Instant::now());
                // It begins now, however long nothing was heard before.
                self.quiet = Instant::now();
                self.helpers.hired = true
            } else {
                self.turn_down_hands()
            }
        } else if self.heeded
            && let Some(news) = hands.news()
        {
            let id = self.id.as_deref().unwrap_or_default();
            // A pipe that is broken is noticed by the look that follows.
            if self.pipe.send(&Mail::aside(id, &news)).is_ok() {
                (self.own, self.quiet) = (Own::Waits, Instant::now())
            }
        }
        changed
    }
    /// Says no, so that nobody waits for ever.
    pub(super) fn turn_down_hands(&mut self) {
        let Some(hands) = &self.pipe.hands else {
            return;
        };
        if let Some(wish) = hands.wish() {
            hands.answer(wish.key, Answer::Deny);
            self.helpers.refuse(refused(&wish, refusal::UNHEARD))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{UNENDED, codex_stop::tests::scripted};
    use super::*;
    use crate::{
        agents::Status,
        hands::tests::{asks, echo, one, patient},
        model::Provider,
    };
    use std::{thread, time::Duration};

    const LIMIT: Duration = Duration::from_secs(20);

    fn until(b: &mut Backend, crew: &mut Roster, is: impl Fn(&Backend) -> bool) {
        let begun = Instant::now();
        while !is(b) {
            assert!(begun.elapsed() < LIMIT);
            b.idle(crew);
            thread::sleep(Duration::from_millis(5))
        }
    }

    #[test]
    fn what_a_sub_agent_brings_after_a_long_silence_is_heard() {
        for run in [echo, asks] {
            let mut b = scripted(Provider::Claude, "cat");
            b.pipe.hands = Some(one(run));
            let Some(long) = Instant::now().checked_sub(UNENDED) else {
                return;
            };
            b.quiet = long;
            until(&mut b, &mut Roster::default(), |b| b.own != Own::None);
            assert!(b.speaks() && b.talks());
        }
    }
    #[test]
    fn they_end_with_the_program_of_the_one_that_leads() {
        let mut b = scripted(Provider::Claude, "sleep .1");
        b.pipe.hands = Some(one(patient));
        let mut crew = Roster::default();
        until(&mut b, &mut crew, |b| b.gone);
        assert!(b.pipe.hands.is_none());
        assert_eq!(crew.rows[0].status, Status::Stopped);
    }
}
