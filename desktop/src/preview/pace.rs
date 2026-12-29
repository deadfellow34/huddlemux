//! When a page is drawn again. The browser sends a photo of it after every change, which
//! is quick but a little soft. As soon as the page rests, one sharp picture takes its
//! place. A lone change, such as a blinking caret, goes straight to the sharp one, so that
//! nothing seems to pulse.
use std::time::{Duration, Instant};

/// So long nothing changed before the page rests.
const REST: Duration = Duration::from_millis(180);
/// A change after a longer time than this stands alone.
const ALONE: Duration = Duration::from_millis(320);
/// No more photos than this many in a second.
const GAP: Duration = Duration::from_millis(33);
/// The longest time between two sharp pictures of a page that did not change after all.
const LAZY: Duration = Duration::from_secs(4);

#[derive(Debug, PartialEq)]
pub enum Photo {
    /// The same as before.
    Skip,
    Show,
    /// A sharp picture comes at once in its place.
    Wait,
}
#[derive(Debug, Default)]
pub struct Pace {
    /// The last photo, to know a new one that looks the same.
    seen: u64,
    changed: Option<Instant>,
    /// Something is in view that is not sharp yet, or a photo was passed over.
    soft: bool,
    /// A sharp picture is on its way since then.
    asked: Option<Instant>,
    /// Sharp pictures in a row that showed nothing new.
    idle: u32,
    /// The browser waits for a sign before it sends the next photo.
    owed: Option<Instant>,
}
impl Pace {
    /// `sharp`: whether this page can have sharp pictures at all.
    pub fn photo(&mut self, print: u64, sharp: bool, now: Instant) -> Photo {
        self.owed = Some(now + GAP);
        if std::mem::replace(&mut self.seen, print) == print {
            return Photo::Skip;
        }
        let before = self.changed.replace(now);
        self.soft = sharp;
        let alone = before.is_none_or(|at| now.duration_since(at) >= ALONE);
        match sharp && alone && self.idle == 0 {
            true => Photo::Wait,
            false => Photo::Show,
        }
    }
    /// Whether the sign for the next photo is due.
    pub fn thanks(&mut self, now: Instant) -> bool {
        self.owed.take_if(|at| *at <= now).is_some()
    }
    fn due(&self) -> Option<Instant> {
        let changed = self.changed.filter(|_| self.soft)?;
        // One that was asked for while the page went away never comes.
        if let Some(asked) = self.asked {
            return Some(asked + LAZY);
        }
        let more = LAZY.min(REST * 2u32.pow(self.idle.min(5)));
        Some(changed + if self.idle == 0 { REST } else { more })
    }
    /// Whether to ask for a sharp picture now.
    pub fn rests(&mut self, now: Instant) -> bool {
        let due = self.due().is_some_and(|at| at <= now);
        if due {
            self.asked = Some(now)
        }
        due
    }
    /// It was asked for without waiting.
    pub fn asks(&mut self, now: Instant) {
        self.asked = Some(now)
    }
    /// The sharp picture has come. `new`: it shows something else than what was in view.
    pub fn sharp(&mut self, asked_at: Instant, new: bool) {
        self.asked = None;
        self.soft = self.changed.is_some_and(|at| at > asked_at);
        self.idle = if new { 0 } else { self.idle + 1 }
    }
    /// Another page or another size.
    pub fn again(&mut self) {
        let owed = self.owed;
        *self = Self {
            owed,
            ..Self::default()
        }
    }
    /// When something is to do next.
    pub fn next(&self) -> Option<Instant> {
        self.owed.into_iter().chain(self.due()).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_lone_change_is_sharp_at_once_and_movement_is_quick() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.photo(1, true, start), Photo::Wait);
        pace.asks(start);
        pace.sharp(start, true);
        // The sharp picture makes the browser send the same photo once more.
        assert_eq!(pace.photo(1, true, start + ms(20)), Photo::Skip);
        assert!(!pace.rests(start + ms(900)));
        assert_eq!(pace.photo(2, true, start + ms(1000)), Photo::Wait);
        for i in 0..5 {
            let now = start + ms(1030 + i * 30);
            assert_eq!(pace.photo(3 + i, true, now), Photo::Show);
            assert!(!pace.rests(now));
        }
        let end = start + ms(1030 + 4 * 30);
        assert!(!pace.rests(end + ms(100)));
        assert_eq!(pace.next(), Some(end + GAP));
        assert!(pace.thanks(end + GAP) && !pace.thanks(end + GAP));
        assert_eq!(pace.next(), Some(end + REST));
        assert!(pace.rests(end + REST) && !pace.rests(end + REST));
    }

    #[test]
    fn a_change_during_the_sharp_picture_gets_another_one() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.photo(1, true, start);
        pace.asks(start);
        pace.photo(2, true, start + ms(20));
        pace.sharp(start, true);
        assert!(pace.rests(start + ms(20) + REST));
        pace.sharp(start + ms(200), true);
        assert_eq!(
            pace.next().map(|at| at > start + ms(100)),
            Some(false),
            "only thanks"
        );
    }

    #[test]
    fn a_picture_that_never_comes_is_asked_for_again() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.photo(1, true, start);
        pace.asks(start);
        assert!(pace.thanks(start + GAP) && !pace.rests(start + ms(3000)));
        assert!(pace.rests(start + LAZY) && !pace.rests(start + LAZY));
    }

    /// Two photos of the same page may differ by a hair on some computers.
    #[test]
    fn it_does_not_ask_for_ever_when_nothing_is_new() {
        let start = Instant::now();
        let (mut pace, mut now, mut asked) = (Pace::default(), start, 0);
        let mut print = 0;
        while now < start + ms(20_000) {
            if pace.rests(now) {
                asked += 1;
                pace.sharp(now, false);
                print += 1;
                pace.photo(print, true, now + ms(10));
            }
            if print == 0 {
                print += 1;
                pace.photo(print, true, now);
            }
            now += ms(20)
        }
        assert!(asked < 14, "{asked}");
    }

    #[test]
    fn a_page_drawn_smaller_has_only_photos() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.photo(1, false, start), Photo::Show);
        assert!(pace.thanks(start + GAP) && pace.next().is_none());
    }
}
