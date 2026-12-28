//! What a run has said before the chat went on: with the next message, which one window has
//! sent, or with what the assistant says by itself, which one window was the first to listen
//! to. Every other window still asks about the old answer. It hears the end of that here, and
//! that nothing works for it any more. Then it reads the rest in the log.
use super::*;
use crate::remote::{Reply, bridge::worker::Shared};

/// In the folder of a run whose chat went on with another message.
const NEXT: &str = "next";
/// More than these are not kept, however fast the messages come.
const MOST: usize = 8;

/// An answer just before the chat goes on.
pub(super) struct Past {
    chat: Chat,
    progress: Shared,
    revision: u64,
}
impl Past {
    pub fn of(slot: &Slot) -> Self {
        Self {
            chat: slot.chat.clone(),
            progress: slot.progress.clone(),
            revision: slot.revision,
        }
    }
}
struct Told {
    run: String,
    slot: Slot,
    at: Instant,
}
#[derive(Default)]
pub(super) struct Former {
    told: Vec<Told>,
    /// The places of runs that went on with another message.
    doors: Vec<(Door, Instant)>,
}
impl Former {
    pub fn keep(&mut self, run: &str, past: Past) {
        let mut slot = Slot::new(past.chat);
        (slot.progress, slot.revision) = (past.progress, past.revision);
        self.told.push(Told {
            run: run.into(),
            slot,
            at: Instant::now(),
        });
        let extra = self.told.len().saturating_sub(MOST);
        self.told.drain(..extra);
    }
    /// The chat goes on at another place. Whoever does not know that still comes to this one.
    pub fn close(&mut self, door: Door) {
        self.doors.push((door, Instant::now()));
        let extra = self.doors.len().saturating_sub(MOST);
        self.doors.drain(..extra);
    }
    pub fn closed(&self, run: &str) -> bool {
        self.doors.iter().any(|(door, _)| door.ticket.id == run)
    }
    /// The answer that a window asks about, when it is not the last one any more.
    pub fn find(&mut self, run: &str, revision: Option<u64>) -> Option<&mut Slot> {
        let mut told = self.told.iter_mut();
        let past = told.find(|t| t.run == run && Some(t.slot.revision) == revision)?;
        past.slot.goes_on_elsewhere();
        Some(&mut past.slot)
    }
    /// Somebody who asks at one of the old places.
    pub fn next(&self) -> Option<(Ticket, UnixStream)> {
        let mut doors = self.doors.iter();
        doors.find_map(|(door, _)| Some((door.ticket.clone(), door.next().ok()??)))
    }
    pub fn expire(&mut self) {
        self.told.retain(|t| t.at.elapsed() < LINGER);
        self.doors.retain(|(_, at)| at.elapsed() < LINGER);
    }
}

/// For the other connections, also after this process has ended.
pub(super) fn mark(old: &Ticket, new: &Ticket) {
    // Without it they still find a run that works. Nothing is lost.
    let _ = system::atomic(&old.path.join(NEXT), new.id.as_bytes());
    let _ = fs::remove_file(old.path.join("active"));
}
/// The chat of the run that this slot looks at went on, and this connection was not the one
/// that did it.
pub(in crate::remote::bridge) fn went_on(slot: &Slot) -> bool {
    let Some(run) = &slot.detached else {
        return false;
    };
    let own = run.now().is_some_and(|now| now.revision > slot.revision);
    // The process of an older version leaves no mark.
    own || run.path.join(NEXT).exists() || run.successor(&slot.chat).is_some()
}
/// The end of an answer that the window has already, when nobody is left to tell it again.
pub(super) fn last(slot: &mut Slot, v: &Value<'_>) -> Result<String, String> {
    slot.goes_on_elsewhere();
    let reply = Reply {
        revision: slot.revision,
        offset: v["offset"].number().ok_or(BAD)?,
        ..Default::default()
    };
    let state = slot.progress.lock().map_err(|_| STALE)?;
    Ok(format!(
        r#"{{"reply":{},"session":{},"failure":"","agents":[{}],"permits":[]}}"#,
        reply.encode(),
        quote(slot.chat.id.as_deref().unwrap_or_default()),
        crate::agents::encode(&state.agents)
    ))
}
