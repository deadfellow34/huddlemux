//! The language in which Ortak writes to an assistant, and in which it wants the answer. The
//! texts of the interface are Turkish here; the window translates them when it draws them.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The field with which a window over SSH says "en" in its first message.
pub const FEATURE: &str = "lang";

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn choose(english: bool) {
    ENGLISH.store(english, Relaxed)
}
pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}
/// One of the two, in the chosen language.
pub fn pick<'a>(turkish: &'a str, english: &'a str) -> &'a str {
    if self::english() { english } else { turkish }
}
