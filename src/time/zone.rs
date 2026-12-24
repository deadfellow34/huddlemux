//! How far the clock of this computer is ahead of UTC, with its summer time.
use super::{DAY, LATEST, start_of_year};
use std::cell::Cell;

/// The clock of Turkey, for a system that does not tell its own.
pub const ISTANBUL: i64 = 3 * 3600;

/// Seconds that a clock is ahead of UTC at a moment.
type Zone = fn(i64) -> i64;
/// So many days are remembered in each thread.
const DAYS: usize = 128;
const EMPTY: (i64, i64) = (i64::MIN, 0);

thread_local! {
    static PINNED: Cell<Option<Zone>> = const { Cell::new(None) };
    static KNOWN: [Cell<(i64, i64)>; DAYS] = const { [const { Cell::new(EMPTY) }; DAYS] };
}

/// Another clock for this thread, until it is dropped. For tests and pictures,
/// which must not depend on the computer they run on.
#[must_use]
pub struct Pinned(Option<Zone>);
pub fn pin(zone: Zone) -> Pinned {
    Pinned(PINNED.replace(Some(zone)))
}
impl Drop for Pinned {
    fn drop(&mut self) {
        PINNED.set(self.0)
    }
}

/// Seconds that the clock of this computer is ahead of UTC at that moment.
pub(crate) fn ahead(at: i64) -> i64 {
    if let Some(zone) = PINNED.get() {
        return zone(at);
    }
    if !(0..=LATEST).contains(&at) {
        return ISTANBUL;
    }
    let ask = |at| system(at).unwrap_or(ISTANBUL);
    let day = at / DAY;
    KNOWN.with(|known| {
        let known = &known[day as usize % DAYS];
        let (of, ahead) = known.get();
        if of == day {
            return ahead;
        }
        // No zone changes twice in a day, so equal ends mean an equal day.
        let ahead = ask(day * DAY);
        if ahead != ask((day + 1) * DAY) {
            return ask(at);
        }
        known.set((day, ahead));
        ahead
    })
}

// The first nine fields follow struct tm on the supported 64-bit platforms.
// Unix libc also fills the GMT offset and zone suffix. Windows uses _time64.
#[repr(C)]
#[derive(Default)]
struct LocalTime {
    fields: [i32; 9],
    extra: [usize; 4],
}
fn system(at: i64) -> Option<i64> {
    let mut tm = LocalTime::default();
    if !ask(at, &mut tm) {
        return None;
    }
    let [sec, min, hour, _, _, year, _, day, _] = tm.fields.map(i64::from);
    let days = start_of_year(year + 1900) - start_of_year(1970) + day;
    let ahead = days * DAY + hour * 3600 + min * 60 + sec - at;
    // No clock on Earth is further away.
    (ahead.abs() <= 16 * 3600).then_some(ahead)
}
#[cfg(all(unix, target_pointer_width = "64"))]
fn ask(at: i64, tm: &mut LocalTime) -> bool {
    unsafe extern "C" {
        fn localtime_r(time: *const i64, out: *mut LocalTime) -> *mut LocalTime;
    }
    // SAFETY: both caller-owned buffers remain valid and aligned through this call.
    !unsafe { localtime_r(&at, tm) }.is_null()
}
#[cfg(windows)]
fn ask(at: i64, tm: &mut LocalTime) -> bool {
    unsafe extern "C" {
        fn _localtime64_s(out: *mut LocalTime, time: *const i64) -> i32;
    }
    // SAFETY: Windows writes nine ints to the caller-owned tm buffer.
    unsafe { _localtime64_s(tm, &at) == 0 }
}
#[cfg(not(any(windows, all(unix, target_pointer_width = "64"))))]
fn ask(_: i64, _: &mut LocalTime) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse;

    #[test]
    fn a_remembered_day_says_what_the_system_says() {
        // Steps of 7 h 13 min visit both sides of every change of three years.
        let from = parse("2025-01-01T00:00:00Z").unwrap();
        for _ in 0..2 {
            let mut at = from;
            while at < from + 3 * 366 * DAY {
                assert_eq!(ahead(at), system(at).unwrap(), "{at}");
                at += 7 * 3600 + 13 * 60;
            }
        }
        assert_eq!(ahead(-5), ISTANBUL);
        assert_eq!(ahead(i64::MAX), ISTANBUL);
    }

    #[test]
    fn a_pinned_clock_ends_with_its_guard() {
        let here = ahead(0);
        let outer = pin(|_| 3600);
        {
            let _inner = pin(|_| 7200);
            assert_eq!(ahead(0), 7200);
        }
        assert_eq!(ahead(0), 3600);
        drop(outer);
        assert_eq!(ahead(0), here);
    }
}
