//! Days and hours as seconds since 1970, without zones: a plan has none.

const HOUR: i64 = 3600;
pub const DAY: i64 = 24 * HOUR;

/// The number of a day, and back. After Howard Hinnant, "chrono-compatible low-level date
/// algorithms".
fn number(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}
fn date(number: i64) -> (i64, i64, i64) {
    let days = number + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, day)
}
/// The order of the parts of a date, as "YYYY-MM-DD HH:mm".
pub struct Format(Vec<Part>);
enum Part {
    /// Which of year, month, day, hour, minute and second, and its longest number.
    Number(usize, usize),
    Sign(char),
    Seconds,
}
impl Format {
    pub fn new(source: &str) -> Self {
        let mut rest: String = source.trim().chars().take(40).collect();
        let mut parts = Vec::new();
        let tokens = [
            ("YYYY", 0, 4),
            ("MM", 1, 2),
            ("DD", 2, 2),
            ("HH", 3, 2),
            ("mm", 4, 2),
        ];
        let short = [("ss", 5, 2), ("M", 1, 2), ("D", 2, 2), ("H", 3, 2)];
        while let Some(first) = rest.chars().next() {
            let mut all = tokens.iter().chain(&short);
            let len = match all.find(|(token, ..)| rest.starts_with(token)) {
                Some((token, which, len)) => {
                    parts.push(Part::Number(*which, *len));
                    token.len()
                }
                None if rest == "X" => {
                    parts.push(Part::Seconds);
                    1
                }
                None => {
                    parts.push(Part::Sign(first));
                    first.len_utf8()
                }
            };
            rest.drain(..len);
        }
        Self(parts)
    }
    pub fn read(&self, source: &str) -> Option<i64> {
        let mut rest = source.trim();
        let mut found = [1970, 1, 1, 0, 0, 0];
        for part in &self.0 {
            match part {
                Part::Sign(sign) => rest = rest.strip_prefix(*sign)?,
                Part::Seconds => return rest.parse().ok().filter(|n| (0..=1 << 38).contains(n)),
                Part::Number(which, most) => {
                    let digits = rest
                        .bytes()
                        .take(*most)
                        .take_while(u8::is_ascii_digit)
                        .count();
                    found[*which] = rest[..digits].parse().ok()?;
                    rest = &rest[digits..]
                }
            }
        }
        let [year, month, day, hour, minute, second] = found;
        let days = number(year, month, day);
        let sound = rest.is_empty()
            && year > 0
            && date(days) == (year, month, day)
            && hour < 24
            && minute < 60
            && second < 60;
        sound.then_some(days * DAY + hour * HOUR + minute * 60 + second)
    }
}
/// "3d", "1.5h", "2w"
pub fn lasts(source: &str) -> Option<i64> {
    let end = source.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let count: f64 = source[..end].parse().ok()?;
    let unit = match &source[end..] {
        "ms" => 0.001,
        "s" => 1.,
        "m" => 60.,
        "h" => HOUR as f64,
        "d" => DAY as f64,
        "w" => 7. * DAY as f64,
        "M" => 30. * DAY as f64,
        "y" => 365. * DAY as f64,
        _ => return None,
    };
    let seconds = count * unit;
    (seconds <= 200. * 365. * DAY as f64).then_some(seconds.round() as i64)
}
/// The end of so much work when nobody works at weekends.
pub fn working(from: i64, long: i64) -> Option<i64> {
    // The first day was a Thursday.
    let rests = |time: i64| matches!((time.div_euclid(DAY) + 3).rem_euclid(7), 5 | 6);
    let (mut now, mut left) = (from, long);
    for _ in 0..20_000 {
        let next = (now.div_euclid(DAY) + 1) * DAY;
        if !rests(now) {
            if left <= next - now {
                return Some(now + left);
            }
            left -= next - now
        }
        now = next
    }
    None
}
/// The time from the left to the right side, and the marks on it.
pub struct Axis {
    first: i64,
    last: i64,
}
impl Axis {
    pub fn new(first: i64, last: i64) -> Self {
        Self { first, last }
    }
    pub fn part(&self, time: i64) -> f32 {
        ((time - self.first) as f64 / (self.last - self.first).max(1) as f64) as f32
    }
    /// No more than eight, at times that a person would choose.
    pub fn marks(&self) -> Vec<(i64, String)> {
        let long = self.last - self.first;
        let inside = |time: &i64| (self.first..=self.last).contains(time);
        let steps = [
            60,
            300,
            900,
            1800,
            HOUR,
            2 * HOUR,
            3 * HOUR,
            6 * HOUR,
            12 * HOUR,
        ];
        let days = [DAY, 2 * DAY, 7 * DAY, 14 * DAY];
        if let Some(step) = steps.iter().chain(&days).find(|step| long / **step < 8) {
            // Weeks begin on a Monday.
            let by = if step % (7 * DAY) == 0 { 4 * DAY } else { 0 };
            let from = (self.first - by).div_euclid(*step) * step + by;
            let marks = (0..10).map(|n| from + n * step).filter(inside);
            return marks.map(|time| (time, said(time, *step))).collect();
        }
        let months = [1, 2, 3, 6, 12, 24, 60, 120, 240];
        let step = months
            .iter()
            .find(|step| long / (**step * 30 * DAY) < 8)
            .unwrap_or(&600);
        let (year, month, _) = date(self.first.div_euclid(DAY));
        let from = (year * 12 + month - 1).div_euclid(*step) * step;
        let marks = (0..11).map(|n| {
            let own = from + n * step;
            let (year, month) = (own.div_euclid(12), own.rem_euclid(12) + 1);
            (number(year, month, 1) * DAY, format!("{year}-{month:02}"))
        });
        marks.filter(|(time, _)| inside(time)).collect()
    }
}
fn said(time: i64, step: i64) -> String {
    let (_, month, day) = date(time.div_euclid(DAY));
    let minutes = time.rem_euclid(DAY) / 60;
    match step < DAY && minutes > 0 {
        true => format!("{:02}:{:02}", minutes / 60, minutes % 60),
        false => format!("{month:02}-{day:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_in_the_order_that_was_said() {
        let day = |year, month, day| number(year, month, day) * DAY;
        assert_eq!(number(1970, 1, 1), 0);
        assert_eq!(date(number(2024, 2, 29)), (2024, 2, 29));
        for (format, source, time) in [
            ("YYYY-MM-DD", "2026-12-31", Some(day(2026, 12, 31))),
            ("DD.MM.YYYY", "31.12.2026", Some(day(2026, 12, 31))),
            (
                "YYYY-MM-DD HH:mm",
                "2026-01-02 03:04",
                Some(day(2026, 1, 2) + 3 * HOUR + 240),
            ),
            ("HH:mm", "17:30", Some(17 * HOUR + 1800)),
            ("X", "60", Some(60)),
            ("YYYY-MM-DD", "2026-02-30", None),
            ("YYYY-MM-DD", "3d", None),
            ("YYYY-MM-DD", "2026-1", None),
            ("ş", "", None),
        ] {
            assert_eq!(Format::new(format).read(source), time, "{format} {source}");
        }
        for (source, long) in [
            ("3d", Some(3 * DAY)),
            ("1.5h", Some(5400)),
            ("d", None),
            ("3", None),
            ("9e9d", None),
        ] {
            assert_eq!(lasts(source), long, "{source}");
        }
    }
    #[test]
    fn an_axis_has_a_few_marks_for_every_length() {
        for long in [
            60,
            HOUR,
            DAY,
            9 * DAY,
            40 * DAY,
            200 * DAY,
            3000 * DAY,
            60_000 * DAY,
        ] {
            let axis = Axis::new(DAY * 20_000, DAY * 20_000 + long);
            let marks = axis.marks();
            assert!((1..=9).contains(&marks.len()), "{long}: {}", marks.len());
            assert!(
                marks
                    .iter()
                    .all(|(time, _)| (0. ..=1.).contains(&axis.part(*time)))
            );
        }
    }
}
