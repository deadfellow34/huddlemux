//! When a job goes out: every day, on some days of the week, or once. The form says it in a
//! sentence, so that nobody has to work it out from the buttons.
use super::{Act, Form, file::Timed};
use crate::{
    kit::{chip, field, segmented},
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::{
    remote::bridge::keeper::Order,
    time,
    timetable::{ALL_DAYS, begin, minutes, moment},
};
use iced::{
    Alignment::Center,
    widget::{Row, column, row},
};

const DAYS: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
const WORKDAYS: u8 = 0b001_1111;
const WEEKEND: u8 = 0b110_0000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Daily,
    Workdays,
    /// On the days that are marked.
    Picked,
    Once,
}
impl How {
    const ALL: [Self; 4] = [Self::Daily, Self::Workdays, Self::Picked, Self::Once];
    fn title(self) -> &'static str {
        match self {
            Self::Daily => "Her gün",
            Self::Workdays => "Hafta içi",
            Self::Picked => "Günleri seç",
            Self::Once => "Bir kez",
        }
    }
    pub(super) fn of(days: u8, once: bool) -> Self {
        match days {
            _ if once => Self::Once,
            ALL_DAYS => Self::Daily,
            WORKDAYS => Self::Workdays,
            _ => Self::Picked,
        }
    }
}
impl Form {
    pub(super) fn repeats(&mut self, how: How) {
        self.how = how;
        self.days = match how {
            How::Daily => ALL_DAYS,
            How::Workdays => WORKDAYS,
            // Nobody takes six days away to get one. It begins with the one of today.
            How::Picked => moment(time::now()).1,
            How::Once => 0,
        }
    }
    /// What the buttons mean, or what is still missing.
    fn sentence(&self, now: i64) -> String {
        let Some(at) = minutes(&self.at) else {
            return "Saati 09:30 gibi yaz.".into();
        };
        let clock = at_clock(at);
        let when = match self.how {
            How::Once => format!("Bir kez, {}", day(begin(now, at) + 1, now)),
            _ if self.days == 0 => return "En az bir gün seç.".into(),
            _ => match self.days {
                ALL_DAYS => "Her gün".into(),
                WORKDAYS => "Hafta içi her gün".into(),
                WEEKEND => "Hafta sonu".into(),
                some => format!("{} günleri", names(some)),
            },
        };
        format!("{when} {clock} çalışır")
    }
    pub(super) fn when<'a>(&'a self, c: Ink) -> El<'a> {
        let clock = field("09:00", &self.at)
            .width(84)
            .on_input(|s| Act::At(s).into())
            .on_submit(Act::Keep.into());
        let ways = How::ALL.map(|how| (how.title(), how == self.how, Act::How(how).into()));
        let days = (self.how == How::Picked).then(|| {
            let days = DAYS.iter().enumerate().map(|(i, name)| {
                let on = self.days & (1 << i) != 0;
                chip(*name, on, Act::Day(1 << i).into(), c)
            });
            Row::with_children(days).spacing(5).wrap()
        });
        let line = row![clock, segmented(ways, c)].spacing(12).align_y(Center);
        let says = small(self.sentence(time::now()), c.fg);
        column![line, days, says].spacing(10).into()
    }
}
/// "Pzt, Çar"
fn names(days: u8) -> String {
    let names = DAYS.iter().enumerate();
    let names = names.filter(|(i, _)| days & (1 << i) != 0).map(|(_, n)| *n);
    names.collect::<Vec<_>>().join(", ")
}
/// "Her gün", "Hafta içi", "Pzt, Çar"
pub(super) fn days(days: u8) -> String {
    match days {
        ALL_DAYS => "Her gün".into(),
        WORKDAYS => "Hafta içi".into(),
        WEEKEND => "Hafta sonu".into(),
        some => names(some),
    }
}
/// The day of one that goes out once.
fn day(day: i64, now: i64) -> &'static str {
    match day - time::day(now) {
        0 => "bugün",
        1 => "yarın",
        _ => "",
    }
}
/// The same for a row of the list, with the hour.
fn told(row: (u8, bool, bool, i64), at: u32) -> String {
    let (some, once, on, last) = row;
    let clock = format!("{:02}:{:02}", at / 60, at % 60);
    if !once {
        return format!("{} {clock}", days(some));
    }
    match day(last + 1, time::now()) {
        // It went out, or nobody could send it on its day.
        "" => format!("Bir kez {clock}"),
        _ if !on => format!("Bir kez {clock}"),
        day => format!("Bir kez, {day} {clock}"),
    }
}
pub(super) fn here(t: &Timed) -> String {
    told((t.days, t.once, t.on, t.last), t.at)
}
pub(super) fn there(o: &Order) -> String {
    told((o.days, o.once, o.on, o.last), o.at)
}
/// "09:00’da", "08:05’te": the ending follows the number that is said last.
fn at_clock(at: u32) -> String {
    let (hour, minute) = (at / 60, at % 60);
    let said = if minute > 0 { minute } else { hour };
    let end = match (said % 10, said) {
        (_, 40) => "ta",
        (0, 20 | 50) => "de",
        (0, _) => "da",
        (3..=5, _) => "te",
        (6 | 9, _) => "da",
        _ => "de",
    };
    format!("{hour:02}:{minute:02}’{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hour_ends_as_it_is_said() {
        for (at, words) in [
            ("09:00", "09:00’da"),
            ("08:00", "08:00’de"),
            ("8:30", "08:30’da"),
            ("7:40", "07:40’ta"),
            ("7:45", "07:45’te"),
            ("7:20", "07:20’de"),
            ("10:00", "10:00’da"),
            ("20:00", "20:00’de"),
            ("0:00", "00:00’da"),
            ("6:06", "06:06’da"),
            ("13:00", "13:00’te"),
        ] {
            assert_eq!(at_clock(minutes(at).unwrap()), words);
        }
    }
    #[test]
    fn a_row_says_the_day_of_one_that_goes_out_once() {
        let today = time::day(time::now());
        let row = |last, on| told((0, true, on, last), 540);
        assert_eq!(row(today - 1, true), "Bir kez, bugün 09:00");
        assert_eq!(row(today, true), "Bir kez, yarın 09:00");
        assert_eq!(row(today, false), "Bir kez 09:00");
        assert_eq!(row(today - 5, true), "Bir kez 09:00");
        assert_eq!(told((0b11111, false, true, 0), 540), "Hafta içi 09:00");
    }
}
