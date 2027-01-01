//! When a message that repeats has to go out. The clock is the one of this computer.
use crate::time;

/// So late, in minutes, one still goes out: the computer slept or nobody could send it.
const LATE: u32 = 60;
/// A bit for each day, Monday first.
pub const ALL_DAYS: u8 = 0b111_1111;

/// The day, its bit and the minutes since midnight, as the clock on the wall has them.
pub fn moment(now: i64) -> (i64, u8, u32) {
    let clock = time::clock(now);
    let day = time::day(now);
    let week = (day + 3).rem_euclid(7) as u8;
    (day, 1 << week, minutes(&clock).unwrap_or(0))
}
/// "09:30" or "9.30" as minutes after midnight.
pub fn minutes(clock: &str) -> Option<u32> {
    let (hour, minute) = clock.trim().split_once([':', '.'])?;
    let read = |s: &str, below: u32| s.parse::<u32>().ok().filter(|n| *n < below && s.len() < 3);
    Some(read(hour, 24)? * 60 + read(minute, 60)?)
}
/// The day whose message has to go out now. `at` is in minutes after midnight, `last` the day
/// on which it went out last. A message of the evening can be late until after midnight, and
/// then it is still the one of yesterday.
pub fn due(now: i64, at: u32, days: u8, last: i64) -> Option<i64> {
    let (day, bit, minute) = moment(now);
    let late = |since: Option<u32>| since.is_some_and(|late| late <= LATE);
    if (last == 0 || last < day) && days & bit != 0 && late(minute.checked_sub(at)) {
        return Some(day);
    }
    let before = if bit == 1 { 1 << 6 } else { bit >> 1 };
    // One without a last day was never looked at, so nothing of yesterday is missing.
    let missed = last != 0 && last < day - 1 && days & before != 0;
    (missed && late((minute + 24 * 60).checked_sub(at))).then_some(day - 1)
}
/// The same for one that goes out only once: its day is the one after `last`, as `begin` has
/// set it.
pub fn due_once(now: i64, at: u32, last: i64) -> Option<i64> {
    let late = since(now, at, last);
    (0..=i64::from(LATE)).contains(&late).then(|| last + 1)
}
/// Its hour has gone by, and nobody could send it.
pub fn missed(now: i64, at: u32, last: i64) -> bool {
    since(now, at, last) > i64::from(LATE)
}
/// Minutes since the only time of such a one. Less than none: it is still to come.
fn since(now: i64, at: u32, last: i64) -> i64 {
    let (day, _, minute) = moment(now);
    day.saturating_sub(last)
        .saturating_sub(1)
        .saturating_mul(24 * 60)
        .saturating_add(i64::from(minute) - i64::from(at))
}
/// What counts as the last day of a new one: a time that has gone by is meant for the next
/// day.
pub fn begin(now: i64, at: u32) -> i64 {
    let (day, _, minute) = moment(now);
    if minute >= at { day } else { day - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_range_last_day_cannot_make_a_once_only_job_due() {
        let now = time::now();
        for last in [i64::MIN, i64::MAX] {
            assert_eq!(due_once(now, 0, last), None);
            assert_eq!(missed(now, 0, last), last < 0);
        }
    }

    #[test]
    fn a_clock_rollback_does_not_replay_a_daily_message() {
        let now = time::now();
        let (day, _, at) = moment(now);
        assert_eq!(due(now, at, ALL_DAYS, day + 1), None);
        assert_eq!(due(now, at, ALL_DAYS, day - 1), Some(day));
    }
    #[test]
    fn a_message_of_the_evening_is_still_sent_after_midnight() {
        let evening = 23 * 60 + 30;
        // Ten past midnight, wherever this runs.
        let now = time::now();
        let night = now - i64::from(moment(now).2) * 60 + 600;
        let (day, bit, minute) = moment(night);
        assert_eq!(minute, 10);
        let yesterday = if bit == 1 { 1 << 6 } else { bit >> 1 };
        assert_eq!(due(night, evening, ALL_DAYS, day - 2), Some(day - 1));
        assert_eq!(due(night, evening, yesterday, day - 2), Some(day - 1));
        assert_eq!(due(night, evening, ALL_DAYS & !yesterday, day - 2), None);
        // It went out, it is too late, or it was only written down now.
        assert_eq!(due(night, evening, ALL_DAYS, day - 1), None);
        assert_eq!(due(night, evening - 60, ALL_DAYS, day - 2), None);
        assert_eq!(due(night, evening, ALL_DAYS, begin(night, evening)), None);
        assert_eq!(due(night, evening, ALL_DAYS, 0), None);
        // What was sent late does not take the place of the one of today.
        let later = night + i64::from(evening - minute) * 60;
        if moment(later).2 == evening {
            assert_eq!(due(later, evening, ALL_DAYS, day - 1), Some(day));
        }
    }
    #[test]
    fn what_goes_out_once_has_one_day() {
        let now = time::now();
        let (day, _, minute) = moment(now);
        let noon = now + (12 * 60 - i64::from(minute)) * 60;
        let at = 12 * 60;
        // Its hour is still to come today, or has just gone by.
        assert_eq!(begin(noon - 3600, at), day - 1);
        let tomorrow = begin(noon + 60, at);
        assert_eq!(tomorrow, day);
        assert_eq!(due_once(noon - 60, at, day - 1), None);
        assert_eq!(due_once(noon, at, day - 1), Some(day));
        assert_eq!(due_once(noon + 1800, at, day - 1), Some(day));
        assert_eq!(due_once(noon + 1800, at, tomorrow), None);
        assert!(!missed(noon + 1800, at, day - 1) && missed(noon + 7200, at, day - 1));
        assert!(!missed(noon + 7200, at, tomorrow));
    }
}
