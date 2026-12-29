//! After an answer its owner keeps the assistant for a while, so that the next message does not
//! wait for a new one. The session stays free meanwhile: an assistant that rests lets go of it
//! as soon as somebody else asks for it.
use super::*;

/// The longest rest without a message. A window can only ask for a shorter one.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// The field of an order with the seconds that the assistant may rest.
pub(super) const REST: &str = "rest";
/// Nothing is said to an owner of an older version, which ends by itself soon.
pub(super) const RELEASE: &str = "release";

/// What an order says of it. Without a word the assistant goes with its owner.
pub(super) fn asked(order: &Value<'_>) -> Option<u32> {
    let seconds = order[REST].number::<u32>().filter(|n| *n > 0)?;
    Some(seconds.min(LONGEST.as_secs() as u32))
}
/// So long an owner stays when nothing works for it any more. Its assistant ends by itself
/// after the rest that the order has asked for.
pub(super) fn stays(slot: &Slot) -> Duration {
    if slot.has_assistant() {
        LONGEST
    } else {
        LINGER
    }
}
/// The answer is there, and its process can take the next message: something still works
/// there, or the assistant rests. One that has died meanwhile is noticed when it is asked.
pub(super) fn takes_next(owner: &Ticket) -> bool {
    owner.persistent && owner.path.join("active").is_file() && owner.answered()
}
/// The chat is closed here, so nobody sends another message to its assistant. What still
/// works there goes on. True when there was one to tell.
pub(in crate::remote::bridge) fn let_go(owner: &Ticket) -> bool {
    !owner.rests() && takes_next(owner) && tell(owner, RELEASE)
}
