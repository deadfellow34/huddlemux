//! The orders and when each of them went out last. One file for all windows, so that an
//! order goes out once, however many of them are open.
use crate::{platform::keeps, shared};
pub use huddlemux_core::timetable::{ALL_DAYS, minutes};
use huddlemux_core::{
    connection::{Connection, Profile},
    json::{Value, quote},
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
#[cfg(test)]
fn encode(all: &[Timed]) -> String {
    encode_book(all, 0)
}
fn encode_book(all: &[Timed], issued: u64) -> String {
    let all: Vec<_> = all.iter().map(Timed::write).collect();
    format!(r#"{{"timed":[{}],"issued":{issued}}}"#, all.join(","))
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
#[cfg(test)]
fn parse(data: &[u8]) -> Vec<Timed> {
    huddlemux_core::json::parse(data).map_or_else(Vec::new, |v| orders(&v))
}
fn orders(v: &Value<'_>) -> Vec<Timed> {
    let all = v["timed"].items().iter().filter_map(|v| {
        let name = v["assistant"].text();
        let mut known = Connection::ALL.iter().copied();
        // An invalid remote address must never fall through to local dispatch.
        let Value::Object(fields) = v else {
            return None;
        };
        let addresses = fields
            .iter()
            .filter(|(k, _)| k == "far" || k == "computer")
            .count();
        let far = match (addresses, &v["far"], &v["computer"]) {
            (0, _, _) => None,
            (2, Value::String(space), Value::String(name))
                if !space.trim().is_empty() && !name.trim().is_empty() =>
            {
                Some((space.to_string(), name.to_string()))
            }
            _ => return None,
        };
        Some(Timed {
            id: v["id"].number()?,
            dir: v["dir"].text().into(),
            far,
            connection: known.find(|c| c.command() == name && sends(*c))?,
            text: v["text"].text().into(),
            at: v["at"].number().filter(|n| *n < 24 * 60)?,
            days: v["days"].number::<u8>()? & ALL_DAYS,
            once: v["once"].yes(),
            on: v["on"].yes(),
            // A malformed day is not an order that has never been sent.
            last: v["last"].number()?,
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
    Add(Timed),
    Put(Box<Timed>, Timed),
    On(u64, bool, i64),
    /// Takes one out and gives it back.
    Drop(u64),
    /// Puts one back at its place.
    Bring(usize, Timed),
    /// Takes what is due at this time, so that no other window sends it.
    Take(i64, Reach),
}
/// Changes the orders and gives back those that were taken, or the one that was deleted.
pub(super) fn change(all: &mut Vec<Timed>, edit: &Edit) -> Vec<Timed> {
    match edit {
        Edit::Look => {}
        Edit::Add(new) => {
            // Choose the id against the list reloaded under the file lock.
            let mut new = new.clone();
            while all.iter().any(|t| t.id == new.id) {
                new.id = new.id.wrapping_add(1).max(1);
            }
            all.push(new);
        }
        Edit::Put(before, new) => {
            if let Some(old) = all.iter_mut().find(|t| **t == **before) {
                old.clone_from(new);
            }
        }
        Edit::On(id, on, now) => {
            if let Some(order) = all.iter_mut().find(|t| t.id == *id && t.on != *on) {
                order.on = *on;
                order.begin(*now);
            }
        }
        Edit::Drop(id) => {
            let place = all.iter().position(|t| t.id == *id);
            return place.map(|i| all.remove(i)).into_iter().collect();
        }
        Edit::Bring(place, order) => {
            if all.iter().all(|t| t.id != order.id) {
                all.insert((*place).min(all.len()), order.clone())
            }
        }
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
/// A single unreadable row must not be lost when another job is saved or sent.
fn read_book(file: &Path) -> Result<(Vec<Timed>, u64), String> {
    let mut old = Vec::new();
    let mut issued = 0;
    system::record(file, |v| {
        let Value::Array(rows) = &v["timed"] else {
            return false;
        };
        if !v.unique_object() || rows.len() > KEPT || !rows.iter().all(Value::unique_object) {
            return false;
        }
        if v["issued"].exists() {
            let Some(n) = v["issued"].number::<u64>() else {
                return false;
            };
            issued = n;
        }
        old = orders(v);
        let mut ids = std::collections::HashSet::new();
        old.len() == rows.len() && old.iter().all(|o| ids.insert(o.id))
    })?;
    // Migrate older files under the lock. Retain this watermark even
    // after the last row goes, so another window cannot reuse its ID.
    issued = old.iter().map(|o| o.id).fold(issued, u64::max);
    Ok((old, issued))
}
pub(super) fn store_in(home: &Path, edit: &Edit) -> Result<(Vec<Timed>, Vec<Timed>), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-timed")?;
    let file = home.join(FILE);
    let (old, mut issued) = read_book(&file)?;
    if matches!(edit, Edit::Add(_) | Edit::Bring(..)) && old.len() >= KEPT {
        return Err(format!("En çok {KEPT} iş tutulur."));
    }
    if let Edit::Put(before, _) = edit
        && !old.contains(before)
    {
        return Err(
            "Zamanlanmış iş başka bir pencerede değişti veya silindi. Listeyi yenile.".into(),
        );
    }
    let mut all = old.clone();
    let taken = if let Edit::Add(order) = edit {
        let mut order = order.clone();
        order.id = order.id.max(
            issued
                .checked_add(1)
                .ok_or("Zamanlanmış işler okunamadı.")?,
        );
        issued = order.id;
        change(&mut all, &Edit::Add(order))
    } else {
        change(&mut all, edit)
    };
    if all != old {
        system::atomic(&file, encode_book(&all, issued).as_bytes()).map_err(|e| e.to_string())?
    }
    Ok((all, taken))
}
/// All of them, and those whose time has come. After `Edit::Drop` the one that is gone.
pub(super) type Kept = (Vec<Timed>, Vec<Timed>);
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
    fn a_stale_local_action_cannot_touch_a_new_order_with_the_same_clock() {
        let home = crate::shared::tests::Home::new("timed-reused");
        let mut first = order("10:40");
        first.id = NOW.unsigned_abs();
        let old = store_in(&home.0, &Edit::Add(first)).unwrap().0.remove(0);
        store_in(&home.0, &Edit::Drop(old.id)).unwrap();
        let mut another = order("13:45");
        another.id = old.id;
        another.text = "independent".into();
        let added = store_in(&home.0, &Edit::Add(another)).unwrap().0;
        let _ = store_in(&home.0, &Edit::On(old.id, false, NOW));
        let _ = store_in(&home.0, &Edit::Drop(old.id));
        assert_eq!(store_in(&home.0, &Edit::Look).unwrap().0, added);
        assert_ne!(added[0].id, old.id);
    }

    #[test]
    fn a_deleted_order_goes_back_to_its_place_with_its_number() {
        let home = crate::shared::tests::Home::new("timed-back");
        for at in ["10:40", "11:40", "12:40"] {
            store_in(&home.0, &Edit::Add(order(at))).unwrap();
        }
        let all = store_in(&home.0, &Edit::Look).unwrap().0;
        let (_, mut gone) = store_in(&home.0, &Edit::Drop(all[1].id)).unwrap();
        assert_eq!(gone, all[1..2]);
        let bring = Edit::Bring(1, gone.remove(0));
        // A second press changes nothing.
        for _ in 0..2 {
            assert_eq!(store_in(&home.0, &bring).unwrap().0, all);
        }
    }

    #[test]
    fn an_invalid_run_date_cannot_resend_a_completed_job() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let h = crate::shared::tests::Home::new("timed-last");
        store_in(&h.0, &Edit::Look).unwrap();
        let file = h.0.join(FILE);
        let mut t = order("10:40");
        t.last = timetable::moment(NOW).0;
        let mut saved: serde_json::Value = serde_json::from_str(&encode(&[t])).unwrap();
        saved["timed"][0]["last"] = serde_json::json!("invalid");
        let bad = saved.to_string();
        std::fs::write(&file, &bad).unwrap();
        let taken = store_in(&h.0, &Edit::Take(NOW, HERE));
        assert!(taken.is_err(), "{taken:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
    }

    #[test]
    fn duplicate_schedule_fields_do_not_erase_or_replay_a_job() {
        let home = crate::shared::tests::Home::new("timed-duplicate-fields");
        store_in(&home.0, &Edit::Look).unwrap();
        let file = home.0.join(FILE);
        for broken in [
            r#"{"timed":[{}],"timed":[]}"#.to_owned(),
            encode(&[order("10:40")]).replace(r#""last":0"#, r#""last":50,"last":0"#),
        ] {
            std::fs::write(&file, &broken).unwrap();
            assert!(store_in(&home.0, &Edit::Add(order("10:42"))).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
        }
    }

    #[test]
    fn duplicate_order_ids_are_never_executed_or_deleted_together() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let home = crate::shared::tests::Home::new("timed-dupes");
        store_in(&home.0, &Edit::Look).unwrap();
        let file = home.0.join(FILE);
        let broken = encode(&[order("10:40"), order("10:40")]);
        std::fs::write(&file, &broken).unwrap();
        assert!(store_in(&home.0, &Edit::Take(NOW, HERE)).is_err());
        assert!(store_in(&home.0, &Edit::Drop(1)).is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), broken);
    }

    #[test]
    fn two_windows_can_add_independent_orders_in_the_same_second() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let home = crate::shared::tests::Home::new("timed-same-second");
        for text in ["first", "second"] {
            let mut new = order("10:40");
            new.id = NOW.unsigned_abs();
            new.text = text.into();
            store_in(&home.0, &Edit::Add(new)).unwrap();
        }
        let all = store_in(&home.0, &Edit::Look).unwrap().0;
        assert_eq!(all.len(), 2);
        assert_ne!(all[0].id, all[1].id);
        let take = || store_in(&home.0, &Edit::Take(NOW, HERE)).unwrap().1;
        assert_eq!(
            take().iter().map(|o| &*o.text).collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert!(take().is_empty());
    }
    #[test]
    fn switching_off_a_job_keeps_another_windows_edit() {
        let home = crate::shared::tests::Home::new("timed-stale");
        let initial = order("10:40");
        let mut newer = initial.clone();
        newer.text = "newer".into();
        store_in(&home.0, &Edit::Add(initial.clone())).unwrap();
        let edit = |job| Edit::Put(Box::new(initial.clone()), job);
        store_in(&home.0, &edit(newer)).unwrap();
        let all = store_in(&home.0, &Edit::On(initial.id, false, NOW))
            .unwrap()
            .0;
        assert!(!all[0].on && all[0].text == "newer");
        assert!(store_in(&home.0, &edit(order("11:00"))).is_err());
        assert_eq!(store_in(&home.0, &Edit::Look).unwrap().0, all);
    }
    #[test]
    fn two_windows_share_one_file() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let home = crate::shared::tests::Home::new("timed");
        let put = Edit::Add(order("10:40"));
        assert_eq!(store_in(&home.0, &put).unwrap().0, [order("10:40")]);
        let take = || store_in(&home.0, &Edit::Take(NOW, HERE)).unwrap().1.len();
        assert_eq!((take(), take()), (1, 0));
        store_in(&home.0, &Edit::Drop(1)).unwrap();
        assert!(
            store_in(
                &home.0,
                &Edit::Put(Box::new(order("10:40")), order("11:00"))
            )
            .is_err()
        );
        assert!(store_in(&home.0, &Edit::Look).unwrap().0.is_empty());
    }
    #[test]
    fn a_damaged_file_of_orders_is_left_alone() {
        let home = crate::shared::tests::Home::new("timed-damaged");
        store_in(&home.0, &Edit::Look).unwrap();
        let file = home.0.join(FILE);
        for text in [
            "",
            "bozuk",
            "[]",
            r#"{"timed":"x"}"#,
            r#"{"timed":[{"id":1}]}"#,
        ] {
            std::fs::write(&file, text).unwrap();
            assert!(store_in(&home.0, &Edit::Add(order("10:40"))).is_err());
            assert!(store_in(&home.0, &Edit::Look).is_err(), "{text}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }
    #[test]
    fn a_time_is_read_as_people_write_it() {
        assert_eq!(minutes("9:05"), Some(545));
        assert_eq!(minutes(" 09.30 "), Some(570));
        for wrong in ["", "9", "24:00", "9:60", "-1:00", "009:00"] {
            assert_eq!(minutes(wrong), None, "{wrong}");
        }
    }
    #[test]
    fn audit_wrong_destination_cannot_be_claimed_locally() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let home = crate::shared::tests::Home::new("timed-bad-destination");
        store_in(&home.0, &Edit::Look).unwrap();
        let path = home.0.join(FILE);
        let mut t = order("10:40");
        t.far = Some(("remote".into(), "Ofis".into()));
        let original = encode(&[t]);
        std::fs::write(&path, &original).unwrap();
        assert!(
            store_in(&home.0, &Edit::Take(NOW, HERE))
                .unwrap()
                .1
                .is_empty()
        );
        for bad in [
            original.replace("\"remote\"", "123"),
            original.replace("\"remote\"", "null"),
            original.replace("\"remote\"", "\"\""),
            original.replace("\"far\":\"remote\",", ""),
            original.replace("\"remote\"", "\"remote\",\"far\":\"other\""),
        ] {
            std::fs::write(&path, &bad).unwrap();
            assert!(store_in(&home.0, &Edit::Take(NOW, HERE)).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
    }
}
