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
/// `at` is in minutes after midnight, `last` the day on which it went out last.
pub fn due(now: i64, at: u32, days: u8, last: i64) -> bool {
    let (day, bit, minute) = moment(now);
    let late = minute.checked_sub(at).is_some_and(|late| late <= LATE);
    last != day && days & bit != 0 && late
}
/// What counts as the last day of a new one: a time that has gone by today is meant for the
/// next day.
pub fn begin(now: i64, at: u32) -> i64 {
    let (day, _, minute) = moment(now);
    if minute >= at { day } else { 0 }
}
