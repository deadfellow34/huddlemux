//! Moments are seconds since 1970 in UTC. Days and hours are those on the
//! clock of this computer.
use std::time::{SystemTime, UNIX_EPOCH};

mod zone;
pub(crate) use zone::ahead;
pub use zone::{ISTANBUL, Pinned, pin};

/// 24 hours. A day on the clock has 23 or 25 of them when summer time starts
/// or ends, so the next day is `day(at) + 1` and not `at + DAY`.
pub const DAY: i64 = 86_400;

pub fn seconds(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

pub fn now() -> i64 {
    seconds(SystemTime::now())
}
/// A time that has not come yet was written while the clock was wrong.
pub(crate) fn to_come(at: i64) -> bool {
    at > now() + 60
}

/// First midnight covered by a calendar period, including today.
pub fn since(now: i64, days: u32) -> i64 {
    if days == 0 {
        return 0;
    }
    midnight(day(now) - i64::from(days - 1))
}
/// The moment at which a day starts.
fn midnight(day: i64) -> i64 {
    let zero = day * DAY;
    // The clock before and after a change that may be near.
    let (old, new) = (ahead(zero - DAY), ahead(zero + DAY));
    let (early, late) = (zero - old, zero - new);
    if ahead(early) != old && ahead(late) == new {
        return late;
    }
    // Also where the clock jumps over midnight: the day starts with the jump.
    early
}

pub fn age(secs: i64) -> String {
    match secs {
        ..=59 => "şimdi".into(),
        60..=3599 => format!("{}dk", secs / 60),
        3600..=86399 => format!("{}sa", secs / 3600),
        _ => format!("{}g", secs / DAY),
    }
}

/// How long ago something was: "az önce", "3dk önce".
pub fn ago(secs: i64) -> String {
    match secs {
        ..=59 => "az önce".into(),
        _ => format!("{} önce", age(secs)),
    }
}

/// The same with whole words, for a sentence: "2 saat önce", "dün", "12 Aralık 2026".
pub fn told(at: i64, now: i64) -> String {
    let past = now - at;
    let days = day(now) - day(at);
    match days {
        _ if past < 60 => "az önce".into(),
        _ if past < 3600 => format!("{} dakika önce", past / 60),
        // Today can be longer than 24 hours.
        _ if past < DAY || days == 0 => format!("{} saat önce", past / 3600),
        1 => "dün".into(),
        ..=6 => format!("{days} gün önce"),
        _ => calendar(at),
    }
}

pub fn duration(secs: i64) -> String {
    match secs {
        ..=0 => "doldu".into(),
        1..=59 => format!("{secs}sn"),
        60..=3599 => format!("{}dk", secs / 60),
        3600..=86399 => format!("{}sa {}dk", secs / 3600, secs / 60 % 60),
        _ => format!("{}g {}sa", secs / DAY, secs / 3600 % 24),
    }
}

/// Length of a running or finished turn: "0sn", "1dk 12sn", "1sa 2dk",
/// "1g 2sa". Unlike `duration` (quota countdowns) zero is a length, and
/// seconds are kept below an hour.
pub fn elapsed(secs: u64) -> String {
    let (d, h) = (secs / DAY.unsigned_abs(), secs / 3600 % 24);
    let (m, s) = (secs / 60 % 60, secs % 60);
    match secs {
        0..=59 => format!("{s}sn"),
        60..=3599 if s == 0 => format!("{m}dk"),
        60..=3599 => format!("{m}dk {s}sn"),
        3600..=86_399 if m == 0 => format!("{h}sa"),
        3600..=86_399 => format!("{h}sa {m}dk"),
        _ if h == 0 => format!("{d}g"),
        _ => format!("{d}g {h}sa"),
    }
}

const MONTHS: [&str; 12] = [
    "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
    "Kasım", "Aralık",
];
/// 9999-12-31T23:59:59Z, the last second allowance::date shows as well.
const LATEST: i64 = 253_402_300_799;

/// A message time worth showing: after the epoch and before year 10000.
/// Anything else is treated as unknown, never repaired.
pub fn plausible(at: i64) -> bool {
    (1..=LATEST).contains(&at)
}

/// Number of the day on the calendar, counted from 1970-01-01.
pub fn day(at: i64) -> i64 {
    (at + ahead(at)).div_euclid(DAY)
}

/// Wall clock: "10:40".
pub fn clock(at: i64) -> String {
    let s = (at + ahead(at)).rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

/// Date: "21 Aralık 2026".
pub fn calendar(at: i64) -> String {
    let (y, m, d) = civil(day(at));
    format!("{d} {} {y}", MONTHS[m - 1])
}

/// Whether a dated message opens a new day after `previous`, the closest
/// earlier dated message. The first dated message only does when it is not
/// from today, so a fresh conversation gets no heading.
pub fn opens_day(previous: Option<i64>, at: i64, now: i64) -> bool {
    day(at) != day(previous.unwrap_or(now))
}

/// Days since 1970-01-01 to (year, month 1-12, day), H. Hinnant's
/// civil_from_days.
pub(crate) fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m as usize, d)
}

fn number(s: &str) -> Option<i64> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn start_of_year(year: i64) -> i64 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400
}

/// RFC 3339 to Unix seconds. Both providers write UTC but offsets are allowed.
pub fn parse(s: &str) -> Option<i64> {
    let prefix = s.get(..19)?;
    if !prefix.is_ascii()
        || &prefix[4..5] != "-"
        || &prefix[7..8] != "-"
        || !matches!(&prefix[10..11], "T" | "t" | " ")
        || &prefix[13..14] != ":"
        || &prefix[16..17] != ":"
    {
        return None;
    }
    let y = number(&s[..4])?;
    let m = number(&s[5..7])? as usize;
    let d = number(&s[8..10])?;
    let h = number(&s[11..13])?;
    let min = number(&s[14..16])?;
    let sec = number(&s[17..19])?;
    let feb = start_of_year(y + 1) - start_of_year(y) - 337;
    let lengths = [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&m) || d < 1 || d > lengths[m - 1] || h >= 24 || min >= 60 || sec >= 60 {
        return None;
    }
    let tail = &s[19..];
    let zone = if let Some(frac) = tail.strip_prefix('.') {
        if !frac.as_bytes().first()?.is_ascii_digit() {
            return None;
        }
        frac.trim_start_matches(|c: char| c.is_ascii_digit())
    } else {
        tail
    };
    let offset = match zone.as_bytes() {
        b"Z" | b"z" => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] if zone.is_ascii() => {
            let hh = number(&zone[1..3])?;
            let mm = number(&zone[4..])?;
            if hh > 23 || mm > 59 {
                return None;
            }
            (hh * 3600 + mm * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => return None,
    };
    let days =
        start_of_year(y) - start_of_year(1970) + lengths[..m - 1].iter().sum::<i64>() + d - 1;
    Some(days * DAY + h * 3600 + min * 60 + sec - offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn turkey() -> Pinned {
        pin(|_| ISTANBUL)
    }
    /// Summer time from 28 March 2027, 02:00 to 31 October 2027, 03:00.
    fn berlin() -> Pinned {
        pin(|at| match at {
            1_806_195_600..1_824_944_400 => 7200,
            _ => 3600,
        })
    }
    fn at(text: &str) -> i64 {
        parse(text).unwrap()
    }

    #[test]
    fn a_day_with_a_change_of_the_clock_has_23_or_25_hours() {
        let _clock = berlin();
        let (spring, autumn) = (
            at("2027-03-29T12:00:00+02:00"),
            at("2027-11-01T12:00:00+01:00"),
        );
        assert_eq!(since(spring, 1), at("2027-03-29T00:00:00+02:00"));
        assert_eq!(since(spring, 2), at("2027-03-28T00:00:00+01:00"));
        assert_eq!(since(spring, 7), at("2027-03-23T00:00:00+01:00"));
        assert_eq!(since(spring, 1) - since(spring, 2), 23 * 3600);
        assert_eq!(since(autumn, 1) - since(autumn, 2), 25 * 3600);
        for now in [spring, autumn] {
            for back in 1..40 {
                let start = since(now, back);
                assert_eq!(clock(start), "00:00");
                assert_eq!(day(start), day(now) - i64::from(back - 1));
                assert_eq!(day(start - 1), day(start) - 1);
                assert_eq!(since(start, 1), start);
            }
        }
        // An hour after 01:59 it is 03:59 in spring and 02:59 twice in autumn.
        assert_eq!(clock(at("2027-03-28T02:59:00+01:00")), "03:59");
        assert_eq!(clock(at("2027-10-31T02:59:00+02:00")), "02:59");
        assert_eq!(clock(at("2027-10-31T02:59:00+01:00")), "02:59");
        // The first and the last minutes of the long day are the same day.
        let (first, last) = (
            at("2027-10-31T00:05:00+02:00"),
            at("2027-10-31T23:55:00+01:00"),
        );
        assert!(last - first > DAY && !opens_day(Some(first), last, last));
        assert_eq!(told(first, last), "24 saat önce");
        // 23 hours and a half before, and still two days on the calendar.
        let (before, after) = (
            at("2027-03-27T23:55:00+01:00"),
            at("2027-03-29T00:05:00+02:00"),
        );
        assert_eq!(day(after) - day(before), 2);
        assert_eq!(told(before, after), "23 saat önce");
    }
    #[test]
    fn a_day_starts_where_the_clock_jumps_over_midnight() {
        // Cairo: 30 April 2027 starts at 01:00, summer time ends at midnight
        // between 28 and 29 October.
        let _clock = pin(|at| match at {
            1_809_036_000..1_824_757_200 => 10_800,
            _ => 7200,
        });
        let start = since(at("2027-04-30T15:00:00+03:00"), 1);
        assert_eq!((start, clock(start).as_str()), (1_809_036_000, "01:00"));
        assert_eq!(clock(start - 1), "23:59");
        let start = since(at("2027-10-29T15:00:00+02:00"), 1);
        assert_eq!(start, at("2027-10-29T00:00:00+02:00"));
        assert_eq!(day(start - 1), day(start) - 1);
    }
    #[test]
    fn a_past_moment_in_words() {
        let _clock = turkey();
        let words = [5, 190, 7200, 3 * DAY].map(ago);
        assert_eq!(words, ["az önce", "3dk önce", "2sa önce", "3g önce"]);
        // Noon in Turkey.
        let now = parse("2026-12-20T12:00:00+03:00").unwrap();
        let words = [-9, 190, 7200, 23 * 3600, 25 * 3600, 3 * DAY, 9 * DAY];
        assert_eq!(
            words.map(|past| told(now - past, now)),
            [
                "az önce",
                "3 dakika önce",
                "2 saat önce",
                "23 saat önce",
                "dün",
                "3 gün önce",
                "11 Aralık 2026"
            ]
        );
    }
    #[test]
    fn local_midnight_and_offsets() {
        let _clock = turkey();
        let t = parse("2026-12-19T21:00:00.123Z").unwrap();
        assert_eq!(t, parse("2026-12-20T00:00:00+03:00").unwrap());
        assert_eq!(since(t, 1), t);
        assert_eq!(since(t - 1, 1), t - DAY);
        assert_eq!(since(t, 7), t - 6 * DAY);
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2025-02-29T00:00:00Z"), None);
        assert_eq!(parse("2024-02-29T00:00:00Z"), Some(1709164800));
        assert_eq!(parse("2024-02-29T00:00:00+ä:00"), None);
    }
    #[test]
    fn elapsed_formats_live_and_finished_turns() {
        let cases = [
            (0, "0sn"),
            (59, "59sn"),
            (60, "1dk"),
            (72, "1dk 12sn"),
            (3599, "59dk 59sn"),
            (3600, "1sa"),
            (3720, "1sa 2dk"),
            (3725, "1sa 2dk"),
            (86_400, "1g"),
            (93_600, "1g 2sa"),
        ];
        for (secs, text) in cases {
            assert_eq!(elapsed(secs), text, "{secs}");
        }
        // Quota countdowns keep their own format.
        assert_eq!(duration(72), "1dk");
        assert_eq!(duration(0), "doldu");
    }
    #[test]
    fn clock_calendar_and_day_breaks_follow_the_clock() {
        let _clock = turkey();
        let t = parse("2026-12-21T07:40:00Z").unwrap();
        assert_eq!(clock(t), "10:40");
        assert_eq!(calendar(t), "21 Aralık 2026");
        assert_eq!(clock(parse("2026-12-20T21:05:09Z").unwrap()), "00:05");
        assert_eq!(
            calendar(parse("2024-02-28T21:00:00Z").unwrap()),
            "29 Şubat 2024"
        );
        assert_eq!(calendar(0), "1 Ocak 1970");
        // Local midnight is 21:00 UTC.
        let (before, after) = (
            parse("2026-12-20T20:59:59Z").unwrap(),
            parse("2026-12-20T21:00:00Z").unwrap(),
        );
        assert_eq!(day(after) - day(before), 1);
        assert_eq!(day(after) * DAY - ISTANBUL, since(after, 1));
        assert!(opens_day(Some(before), after, after));
        assert!(!opens_day(Some(after), after + 3600, after));
        // The first dated message gets a heading unless it is from today.
        assert!(!opens_day(None, after, after + 60));
        assert!(opens_day(None, before, after + 60));
    }
    #[test]
    fn calendar_matches_parse_across_years() {
        let _clock = turkey();
        let months = [
            "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül",
            "Ekim", "Kasım", "Aralık",
        ];
        // 7 h 13 min steps over 1970..2100 visit every month, leap days and
        // both sides of local midnight.
        let mut t = 1;
        while t < 4_102_444_800 {
            let date = calendar(t);
            let mut parts = date.split(' ');
            let (d, m, y) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            let m = months.iter().position(|x| *x == m).unwrap() + 1;
            let iso = format!("{y}-{m:02}-{:0>2}T{}:00+03:00", d, clock(t));
            assert_eq!(parse(&iso), Some(t - t % 60), "{date} {}", clock(t));
            t += 7 * 3600 + 13 * 60;
        }
    }
    #[test]
    fn plausible_rejects_unset_and_absurd_times() {
        assert!(plausible(1_798_000_000));
        assert!(!plausible(0));
        assert!(!plausible(-5));
        assert!(!plausible(99_999_999_999_999));
    }
}
