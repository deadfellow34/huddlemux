//! Cmd+Q, "Çık" in the Dock and the end of the session. macOS ends a program
//! at once then, unless the delegate of the application objects. The one of
//! winit does not know the question, so it learns the answer here: Ortak ends
//! by itself, after it has asked and saved.
use crate::app::Msg;
use iced::{Task, futures::channel::mpsc};
use objc2::{
    ffi, msg_send,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use std::{
    ffi::CStr,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// Name and size of NSApplicationTerminateReply.
type Reply = usize;
const CANCEL: Reply = 0;
const NOW: Reply = 1;
/// The reply, the delegate itself, the selector and the application.
const TYPES: &CStr = c"Q@:@";
/// kAEQuitReason. Only the end of a session gives a reason.
const REASON: u32 = u32::from_be_bytes(*b"why?");

static ASK: OnceLock<mpsc::UnboundedSender<()>> = OnceLock::new();
/// Something would stop with Ortak.
static RUNS: AtomicBool = AtomicBool::new(false);

pub(super) fn tell(runs: bool) {
    RUNS.store(runs, Relaxed)
}
/// `asked` takes the wish to end. It fails when nobody listens any more.
fn reply(session_ends: bool, runs: bool, asked: impl FnOnce() -> bool) -> Reply {
    // Whoever logs out does not want to be held up by an Ortak that rests.
    // What was written is saved whenever the user pauses.
    if session_ends && !runs || !asked() {
        NOW
    } else {
        CANCEL
    }
}
extern "C-unwind" fn should_terminate(
    _: *mut AnyObject,
    _: Sel,
    _application: *mut AnyObject,
) -> Reply {
    let asked = || ASK.get().is_some_and(|ask| ask.unbounded_send(()).is_ok());
    reply(session_ends(), RUNS.load(Relaxed), asked)
}
fn session_ends() -> bool {
    let Some(class) = AnyClass::get(c"NSAppleEventManager") else {
        return false;
    };
    // SAFETY: plain getters of Foundation with these types, on the main thread
    // that handles the event. Each of them may answer with nil, which takes
    // every message.
    unsafe {
        let manager: *mut AnyObject = msg_send![class, sharedAppleEventManager];
        if manager.is_null() {
            return false;
        }
        let event: *mut AnyObject = msg_send![manager, currentAppleEvent];
        if event.is_null() {
            return false;
        }
        let reason: *mut AnyObject = msg_send![event, attributeDescriptorForKeyword: REASON];
        !reason.is_null()
    }
}
/// Makes every wish to end Ortak a message. The event loop exists already.
pub(crate) fn listen() -> Task<Msg> {
    let (ask, asked) = mpsc::unbounded();
    if ASK.set(ask).is_err() || !install() {
        return Task::none();
    }
    Task::run(asked, |()| Msg::Quit)
}
/// Whether the delegate answers from now on.
fn install() -> bool {
    let (Some(delegate), Some(application)) = (
        AnyClass::get(c"WinitApplicationDelegate"),
        AnyClass::get(c"NSApplication"),
    ) else {
        return false;
    };
    let answer = sel!(applicationShouldTerminate:);
    // SAFETY: the function has the signature that `TYPES` describes, the one
    // AppKit calls this method with. Both classes live as long as the program.
    // A delegate that has such a method already keeps its own.
    unsafe {
        let function: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> Reply =
            should_terminate;
        let function = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> Reply,
            Imp,
        >(function);
        let class = ptr::from_ref(delegate).cast_mut();
        if !ffi::class_addMethod(class, answer, function, TYPES.as_ptr()).as_bool() {
            return false;
        }
        // AppKit asks a delegate only once what it can do: when it is set.
        let app: *mut AnyObject = msg_send![application, sharedApplication];
        let own: *mut AnyObject = msg_send![app, delegate];
        let _: () = msg_send![app, setDelegate: ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![app, setDelegate: own];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_to_end_is_asked_about_unless_the_session_ends_in_peace() {
        let mut asked = 0;
        let mut ask = |heard| {
            asked += 1;
            heard
        };
        assert_eq!(reply(false, false, || ask(true)), CANCEL);
        assert_eq!(reply(false, true, || ask(true)), CANCEL);
        assert_eq!(reply(true, true, || ask(true)), CANCEL);
        // Nobody listens: nothing may keep the program from ending.
        assert_eq!(reply(false, true, || ask(false)), NOW);
        assert_eq!(asked, 4);
        assert_eq!(reply(true, false, || panic!("asked for nothing")), NOW);
    }
}
