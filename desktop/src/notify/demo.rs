//! Notes to try by hand, in test builds only. `HUDDLEMUX_NOTIFY=ready,failed,waiting`
//! shows one of each kind while Huddlemux opens as usual, and prints clicks and what
//! `Notifier::state` says. With `HUDDLEMUX_NOTIFY=app` Huddlemux itself sends its notes,
//! as it does in a release. More in scripts/README.md.
use super::{Click, Kind, Note, Notifier, Offer};
use std::{
    sync::{Arc, Weak},
    thread,
    time::Duration,
};

/// Between two steps, long enough to see what the first one did.
const PAUSE: Duration = Duration::from_secs(4);

/// None without the variable. The notes go when the result is dropped.
pub fn start() -> Option<Arc<Notifier>> {
    let steps = crate::visual::setting("NOTIFY").ok().filter(|_| !app())?;
    let clicked = |click: Click| println!("notify: clicked {} {:?}", click.chat, click.act);
    let notifier = Arc::new(Notifier::start(clicked));
    let watched = Arc::downgrade(&notifier);
    let thread = thread::Builder::new().name("notify-demo".into());
    if let Err(e) = thread.spawn(move || run(&steps, &watched)) {
        println!("notify: {e}")
    }
    Some(notifier)
}
/// Whether the notes of the app itself are wanted.
pub fn app() -> bool {
    crate::visual::setting("NOTIFY").is_ok_and(|v| v == "app")
}
fn run(steps: &str, notifier: &Weak<Notifier>) {
    let mut steps = steps.split(',');
    let mut known = None;
    while let Some(notifier) = notifier.upgrade() {
        let state = notifier.state();
        if known.as_ref() != Some(&state) {
            println!("notify: {state:?}");
            known = Some(state)
        }
        if let Some(step) = steps.next() {
            take(&notifier, step.trim())
        }
        drop(notifier);
        thread::sleep(PAUSE)
    }
}
fn take(notifier: &Notifier, step: &str) {
    let (chat, kind, title) = match step {
        "ready" => (1, Kind::Ready, "Yanıt hazır"),
        "failed" => (2, Kind::Failed, "Yanıt alınamadı"),
        "waiting" => (3, Kind::Waiting, "İznin gerekiyor"),
        "clear" => return (1..=3).for_each(|chat| notifier.clear(chat)),
        other => return println!("notify: unknown step {other:?}"),
    };
    println!("notify: {step} is note {chat}");
    notifier.show(Note {
        offer: match kind {
            Kind::Ready => Offer::Reply,
            Kind::Failed => Offer::Nothing,
            Kind::Waiting => Offer::Decide,
        },
        ..Note::new(
            chat,
            kind,
            title,
            "Deneme: <b>kalın</b> & \"tırnak\"\nikinci satır",
        )
    })
}
