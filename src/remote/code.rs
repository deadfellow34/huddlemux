//! The short code of a share, and the brake that keeps anybody from guessing it.
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const DIGITS: usize = 6;
/// So long were the codes of older versions, in hex digits.
pub(super) const LONG: usize = 24;
/// Wrong codes without a wait.
const FREE: u32 = 6;
const FIRST: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// After so many wrong codes the share ends, however long it was to last.
const MOST: u32 = 100;
/// After this time without a wrong code all of them are forgotten.
const FORGET: Duration = Duration::from_secs(60 * 60);

pub(super) const WAIT: &str = "429 Too Many Requests";
pub(super) const SLOW: &str =
    "Çok fazla yanlış kod girildi. Bir süre bekle, sonra kodu yeniden gir.";

/// Six digits that can be typed on a phone.
pub(super) fn short() -> Result<String, String> {
    let raw = super::random_code()?;
    let n = u64::from_str_radix(&raw[..16], 16).map_err(|e| e.to_string())?;
    Ok(format!("{:06}", n % 1_000_000))
}
/// As it stands in the terminal.
pub(super) fn spaced(code: &str) -> String {
    let (a, b) = code.split_at_checked(DIGITS / 2).unwrap_or((code, ""));
    format!("{a} {b}").trim_end().to_owned()
}
/// Whether it can be a code at all. The other computer may have an older version.
pub(super) fn fits(code: &str) -> bool {
    let now = code.len() == DIGITS && code.bytes().all(|b| b.is_ascii_digit());
    now || code.len() == LONG && code.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Right,
    Wrong,
    /// There were too many wrong ones. Even the right one is not looked at now.
    Wait,
    /// Nobody mistypes that often.
    Over,
}
#[derive(Default)]
struct Misses {
    /// Those that were not forgotten.
    count: u32,
    all: u32,
    last: Option<Instant>,
}
impl Misses {
    fn pause(&self) -> Duration {
        match self.count.checked_sub(FREE) {
            None => Duration::ZERO,
            Some(n) => FIRST.saturating_mul(1 << n.min(10)).min(LONGEST),
        }
    }
}
/// Six digits are few, so wrong ones cost time. A right one does not make up for them:
/// an open page sends it all the time, and a guesser would go free with it.
#[derive(Default)]
pub(super) struct Brake(Mutex<Misses>);
impl Brake {
    pub(super) fn check(&self, headers: &HashMap<String, &str>, expected: &str) -> Verdict {
        self.at(headers, expected, Instant::now())
    }
    fn at(&self, headers: &HashMap<String, &str>, expected: &str, now: Instant) -> Verdict {
        // Treat both spellings as a single header, including duplicate rejection.
        let given = match (headers.get("x-huddlemux-code"), headers.get("x-ortak-code")) {
            (Some(value), None) | (None, Some(value)) => value,
            _ => return Verdict::Wrong,
        };
        let mut misses = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if misses.all >= MOST {
            return Verdict::Over;
        }
        let since = misses.last.map(|last| now.saturating_duration_since(last));
        if since.is_some_and(|since| since >= FORGET) {
            (misses.count, misses.last) = (0, None);
        } else if since.is_some_and(|since| since < misses.pause()) {
            return Verdict::Wait;
        }
        if same_code(given, expected) {
            return Verdict::Right;
        }
        misses.count += 1;
        misses.all += 1;
        misses.last = Some(now);
        Verdict::Wrong
    }
}
fn same_code(actual: &str, expected: &str) -> bool {
    !expected.is_empty()
        && actual.len() == expected.len()
        && actual
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(code: &str) -> HashMap<String, &str> {
        HashMap::from([("x-huddlemux-code".to_owned(), code)])
    }

    #[test]
    fn a_code_is_six_digits_and_older_ones_are_taken_too() {
        let codes: Vec<_> = (0..50).map(|_| short().unwrap()).collect();
        assert!(codes.iter().all(|c| c.len() == 6 && fits(c)));
        assert!(codes.iter().any(|c| *c != codes[0]));
        assert_eq!(spaced("048213"), "048 213");
        assert!(fits(&"0a".repeat(12)));
        for bad in ["", "12345", "1234567", "12a456", &"0g".repeat(12)] {
            assert!(!fits(bad), "{bad}")
        }
    }
    #[test]
    fn only_the_whole_code_is_right() {
        let brake = Brake::default();
        let is = |code: &str| brake.check(&given(code), "048213");
        assert_eq!(is("048213"), Verdict::Right);
        for bad in ["", "04821", "0482130", "048214"] {
            assert_eq!(is(bad), Verdict::Wrong)
        }
        assert_eq!(Brake::default().check(&given(""), ""), Verdict::Wrong);
        let mut both = given("048213");
        both.insert("x-ortak-code".into(), "048213");
        assert_eq!(brake.check(&both, "048213"), Verdict::Wrong);
    }
    #[test]
    fn guessing_costs_more_and_more_time() {
        let brake = Brake::default();
        let mut now = Instant::now();
        let mut tries = 0;
        let end = now + Duration::from_secs(20 * 3600);
        while now < end {
            // An open page sends the right one in between.
            let _ = brake.at(&given("048213"), "048213", now);
            match brake.at(&given("111111"), "048213", now) {
                Verdict::Wrong => tries += 1,
                Verdict::Wait => now += Duration::from_secs(5),
                other => panic!("{other:?} after {tries}"),
            }
        }
        assert!(
            (50..MOST).contains(&tries),
            "{tries} tries in most of a day"
        );
    }
    #[test]
    fn a_patient_guesser_ends_the_share() {
        let (brake, mut now) = (Brake::default(), Instant::now());
        for _ in 0..MOST {
            assert_eq!(brake.at(&given("111111"), "048213", now), Verdict::Wrong);
            now += FORGET;
        }
        assert_eq!(brake.at(&given("048213"), "048213", now), Verdict::Over);
    }
    #[test]
    fn the_right_code_waits_as_well_and_works_again_later() {
        let (brake, start) = (Brake::default(), Instant::now());
        let is = |code: &str, after: u64| {
            brake.at(&given(code), "048213", start + Duration::from_secs(after))
        };
        for _ in 0..FREE {
            assert_eq!(is("000000", 0), Verdict::Wrong)
        }
        assert_eq!(is("048213", 1), Verdict::Wait);
        assert_eq!(is("048213", 31), Verdict::Right);
        assert_eq!(is("000000", 32), Verdict::Wrong);
        assert_eq!(is("048213", 80), Verdict::Wait);
        assert_eq!(is("048213", 93), Verdict::Right);
        // Much later the first tries are free again.
        assert_eq!(is("000000", 4000), Verdict::Wrong);
        assert_eq!(is("048213", 4001), Verdict::Right);
    }
}
