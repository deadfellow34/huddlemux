//! The orders and when each of them went out last. One file for all windows, so that an
//! order goes out once, however many of them are open.
use crate::{platform::keeps, shared};
pub use huddlemux_core::timetable::{ALL_DAYS, minutes};
use huddlemux_core::{
    connection::{Connection, Profile},
    json::{self, quote},
    system, timetable,
};
use std::path::Path;

const FILE: &str = "desktop-timed.json";
/// So many can be kept.
pub(super) const KEPT: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    pub id: u64,
    pub dir: String,
    /// The project over SSH, and the name of its computer.
    pub far: Option<(String, String)>,
    pub connection: Connection,
    pub text: String,
    /// Minutes after midnight.
    pub at: u32,
    /// A bit for each day, Monday first.
    pub days: u8,
    /// It goes out on one day only, the one after `last`. It has no days of the week, so an
    /// older window never sends it.
    pub once: bool,
    pub on: bool,
    /// The day on which it went out last, or on which it no longer has to.
    pub last: i64,
}
impl Timed {
    pub fn due(&self, now: i64) -> bool {
        self.slot(now).is_some()
    }
    /// The day whose message has to go out.
    fn slot(&self, now: i64) -> Option<i64> {
        match self.once {
            _ if !self.on => None,
            true => timetable::due_once(now, self.at, self.last),
            false => timetable::due(now, self.at, self.days, self.last),
        }
    }
    /// It goes out now. One that does so once is over then, and also when its hour has gone
    /// by without anybody who could send it.
    fn goes(&mut self, now: i64) -> Option<()> {
        let day = self.slot(now);
        if self.once && (day.is_some() || timetable::missed(now, self.at, self.last)) {
            self.on = false
        }
        self.last = day?;
        Some(())
    }
    /// A time that has gone by today is meant for the next day.
    pub fn begin(&mut self, now: i64) {
        self.last = timetable::begin(now, self.at)
    }
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.at / 60, self.at % 60)
    }
    fn write(&self) -> String {
        let far = self.far.as_ref().map_or(String::new(), |(space, name)| {
            format!(r#""far":{},"computer":{},"#, quote(space), quote(name))
        });
        format!(
            r#"{{"id":{},"dir":{},{far}"assistant":{},"text":{},"at":{},"days":{},"once":{},"on":{},"last":{}}}"#,
            self.id,
            quote(&self.dir),
            quote(&self.connection.command()),
            quote(&self.text),
            self.at,
            self.days,
            self.once,
            self.on,
            self.last
        )
    }
}
fn encode(all: &[Timed]) -> String {
    let all: Vec<_> = all.iter().map(Timed::write).collect();
    format!(r#"{{"timed":[{}]}}"#, all.join(","))
}
/// The assistants that the form offers.
pub(super) const WHOM: [Connection; 3] = [
    Connection::Codex,
    Connection::Claude,
    Connection::LocalAcp(Profile::Antigravity),
];
/// An order is only for an assistant that costs nothing beyond its account.
pub(super) fn sends(c: Connection) -> bool {
    WHOM.contains(&c)
}
fn parse(data: &[u8]) -> Vec<Timed> {
    let Some(v) = json::parse(data) else {
        return Vec::new();
    };
    let all = v["timed"].items().iter().filter_map(|v| {
        let name = v["assistant"].text();
        let mut known = Connection::ALL.iter().copied();
        Some(Timed {
            id: v["id"].number()?,
            dir: v["dir"].text().into(),
            far: Some((v["far"].text().into(), v["computer"].text().into()))
                .filter(|(space, _): &(String, String)| !space.is_empty()),
            connection: known.find(|c| c.command() == name && sends(*c))?,
            text: v["text"].text().into(),
            at: v["at"].number().filter(|n| *n < 24 * 60)?,
            days: v["days"].number::<u8>()? & ALL_DAYS,
            once: v["once"].yes(),
            on: v["on"].yes(),
            last: v["last"].number().unwrap_or(0),
        })
    });
    all.filter(|t| {
        (t.far.is_some() || Path::new(&t.dir).is_absolute()) && !t.text.trim().is_empty()
    })
    .take(KEPT)
    .collect()
}
/// What a window can send: something on this computer, and in these projects over SSH.
#[derive(Clone, Debug)]
pub struct Reach {
    pub here: bool,
    pub far: Vec<String>,
}
impl Reach {
    fn has(&self, t: &Timed) -> bool {
        match &t.far {
            Some((space, _)) => self.far.contains(space),
            None => self.here,
        }
    }
}
/// What is changed in the file.
#[derive(Clone, Debug)]
pub enum Edit {
    /// Nothing, it is only read.
    Look,
    Put(Timed),
    Drop(u64),
    /// Takes what is due at this time, so that no other window sends it.
    Take(i64, Reach),
}
/// Changes the orders and gives back those that were taken.
pub(super) fn change(all: &mut Vec<Timed>, edit: &Edit) -> Vec<Timed> {
    match edit {
        Edit::Look => {}
        Edit::Put(new) => match all.iter().position(|t| t.id == new.id) {
            Some(i) => all[i] = new.clone(),
            None if all.len() < KEPT => all.push(new.clone()),
            None => {}
        },
        Edit::Drop(id) => all.retain(|t| t.id != *id),
        Edit::Take(now, reach) => {
            let due = all.iter_mut().filter(|t| reach.has(t));
            let taken = due.filter_map(|t| {
                t.goes(*now)?;
                Some(t.clone())
            });
            return taken.collect();
        }
    }
    Vec::new()
}
pub(super) fn store_in(home: &Path, edit: &Edit) -> Result<(Vec<Timed>, Vec<Timed>), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-timed")?;
    let file = home.join(FILE);
    let text = shared::text(&file).map_err(|e| format!("Zamanlanmış işler okunamadı. {e}"))?;
    let old = text.map_or_else(Vec::new, |text| parse(&text));
    let mut all = old.clone();
    let taken = change(&mut all, edit);
    if all != old {
        system::atomic(&file, encode(&all).as_bytes()).map_err(|e| e.to_string())?
    }
    Ok((all, taken))
}
/// All of them, and those whose time has come.
type Kept = (Vec<Timed>, Vec<Timed>);
/// None in a run that must not write into the home folder of Ortak.
pub(super) fn store(edit: &Edit) -> Result<Option<Kept>, String> {
    if !keeps() {
        return Ok(None);
    }
    store_in(&system::own()?, edit).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::time;

    /// 10:40 in Turkey on Monday, 21 December 2026.
    const NOW: i64 = 1_797_838_800;
    const HERE: Reach = Reach {
        here: true,
        far: Vec::new(),
    };
    fn order(at: &str) -> Timed {
        Timed {
            id: 1,
            dir: std::env::temp_dir().to_string_lossy().into_owned(),
            far: None,
            connection: Connection::Codex,
            text: "Testleri \"çalıştır\"\nve yaz".into(),
            at: minutes(at).unwrap(),
            days: ALL_DAYS,
            once: false,
            on: true,
            last: 0,
        }
    }
    #[test]
    fn one_that_goes_out_once_is_switched_off_after_that() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let mut one = Timed {
            days: 0,
            once: true,
            ..order("10:50")
        };
        one.begin(NOW);
        let mut all = parse(encode(&[one.clone()]).as_bytes());
        assert_eq!(all, [one.clone()]);
        assert!(change(&mut all, &Edit::Take(NOW, HERE)).is_empty() && all[0].on);
        assert_eq!(change(&mut all, &Edit::Take(NOW + 900, HERE)).len(), 1);
        assert!(!all[0].on);
        // It never comes back by itself, not even on the same day of the next week.
        for day in [1, 7] {
            let later = NOW + 900 + day * time::DAY;
            assert!(change(&mut all, &Edit::Take(later, HERE)).is_empty());
        }
        // The program was closed on that day.
        let mut all = vec![one];
        assert!(change(&mut all, &Edit::Take(NOW + time::DAY, HERE)).is_empty());
        assert!(!all[0].on);
    }
    #[test]
    fn an_order_goes_out_once_a_day_and_not_much_too_late() {
        let _clock = time::pin(|_| time::ISTANBUL);
        assert!(order("10:40").due(NOW) && order("09:50").due(NOW));
        assert!(!order("10:41").due(NOW) && !order("09:30").due(NOW));
        let monday = |days| Timed {
            days,
            ..order("10:40")
        };
        assert!(monday(1).due(NOW) && !monday(0b10).due(NOW));
        assert!(
            !Timed {
                on: false,
                ..order("10:40")
            }
            .due(NOW)
        );
        let mut new = order("10:30");
        new.begin(NOW);
        assert!(!new.due(NOW) && new.due(NOW + time::DAY));
        let mut all = vec![order("10:40")];
        assert_eq!(change(&mut all, &Edit::Take(NOW, HERE)).len(), 1);
        assert!(change(&mut all, &Edit::Take(NOW + 60, HERE)).is_empty());
        assert_eq!(
            change(&mut all, &Edit::Take(NOW + time::DAY, HERE)).len(),
            1
        );
    }
    #[test]
    fn one_for_another_computer_waits_for_a_window_that_is_connected() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let far = Timed {
            dir: r"E:\proje".into(),
            far: Some(("ben@ofis:22#a".into(), "Ofis".into())),
            ..order("10:40")
        };
        let mut all = parse(encode(&[far.clone(), order("10:40")]).as_bytes());
        assert_eq!(all, [far.clone(), order("10:40")]);
        let mut take = |here, space: &str| {
            let far = vec![space.to_owned()];
            change(&mut all, &Edit::Take(NOW, Reach { here, far })).len()
        };
        assert_eq!(take(false, "ben@ev:22#a"), 0);
        assert_eq!(take(false, "ben@ofis:22#a"), 1);
        assert_eq!((take(true, "ben@ofis:22#a"), take(true, "")), (1, 0));
    }
    #[test]
    fn whoever_the_form_offers_is_still_there_after_a_restart() {
        for connection in WHOM {
            let order = Timed {
                connection,
                ..order("10:40")
            };
            let text = encode(std::slice::from_ref(&order));
            assert_eq!(parse(text.as_bytes()), [order]);
        }
    }
    #[test]
    fn two_windows_share_one_file() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let home = crate::shared::tests::Home::new("timed");
        let put = Edit::Put(order("10:40"));
        assert_eq!(store_in(&home.0, &put).unwrap().0, [order("10:40")]);
        let take = || store_in(&home.0, &Edit::Take(NOW, HERE)).unwrap().1.len();
        assert_eq!((take(), take()), (1, 0));
        store_in(&home.0, &Edit::Drop(1)).unwrap();
        assert!(store_in(&home.0, &Edit::Look).unwrap().0.is_empty());
        assert!(parse(b"bozuk").is_empty());
    }
    #[test]
    fn a_time_is_read_as_people_write_it() {
        assert_eq!(minutes("9:05"), Some(545));
        assert_eq!(minutes(" 09.30 "), Some(570));
        for wrong in ["", "9", "24:00", "9:60", "-1:00", "009:00"] {
            assert_eq!(minutes(wrong), None, "{wrong}");
        }
    }
}
