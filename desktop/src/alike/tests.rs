//! Two computers and the one in the middle, each of them a folder with a clock of its own.
use super::{Act, list, round::*, state::*};
use crate::{
    platform::Prefs,
    preferences::PersonaAct,
    shared::tests::Home,
    shelf::file::{self, Edit, Prompt},
};
use huddlemux_core::{
    alike, json as core,
    persona::{self, Persona},
    time,
};
use serde_json::{Map, Value, json};
use std::{
    cell::Cell,
    collections::BTreeSet,
    fs,
    path::PathBuf,
    time::{Duration, UNIX_EPOCH},
};
mod guard;
mod meets;
mod strange;
mod window;

/// The computer in the middle.
struct Middle {
    home: Home,
    now: Cell<i64>,
    away: Cell<bool>,
}
impl Middle {
    fn new() -> Self {
        Self {
            home: Home::new("alike-middle"),
            now: Cell::new(time::now()),
            away: Cell::new(false),
        }
    }
    fn wait(&self, seconds: i64) {
        self.now.set(self.now.get() + seconds)
    }
    fn answer(&self, ask: Value) -> Result<Value, String> {
        if self.away.get() {
            return Err("Bağlantı yok.".into());
        }
        assert!(ask.to_string().len() <= 640 * 1024, "no request is larger");
        assert_eq!(ask["op"], alike::FEATURE);
        let ask = ask.to_string();
        let ask = core::parse(ask.as_bytes()).unwrap();
        let told = alike::answer_in(&self.home.0, self.now.get(), &ask)?;
        Ok(serde_json::from_str(&told).unwrap())
    }
    fn path(&self) -> PathBuf {
        self.home.0.join("shared-settings.json")
    }
    fn text(&self) -> String {
        fs::read_to_string(self.path()).unwrap_or_default()
    }
    fn file(&self) -> Value {
        serde_json::from_str(&self.text()).unwrap_or_default()
    }
    fn says(&self, key: &str) -> Value {
        self.file()["items"][key]["v"].clone()
    }
    /// A later version, or somebody who means no good, writes into the file.
    fn put(&self, key: &str, value: Value) {
        let mut file = self.file();
        let n = file["rev"].as_u64().unwrap() + 1;
        file["rev"] = json!(n);
        file["items"][key] = json!({"n":n,"at":self.now.get(),"v":value});
        fs::write(self.path(), file.to_string()).unwrap()
    }
}
/// A computer of the user.
struct Pc {
    home: Home,
    /// So many seconds its clock is ahead.
    ahead: i64,
    busy: BTreeSet<String>,
}
const PLACE: &str = "mac-1";
impl Pc {
    fn new(ahead: i64) -> Self {
        let home = Home::new("alike-pc");
        State::change(&home.0, |s| *s = State::fresh(true, PLACE.into())).unwrap();
        Self {
            home,
            ahead,
            busy: BTreeSet::new(),
        }
    }
    fn try_with(&self, m: &Middle, side: Option<Side>) -> Result<Done, String> {
        let ask = |v| m.answer(v);
        let round = Round {
            home: &self.home.0,
            place: PLACE,
            side,
            busy: &self.busy,
            now: m.now.get() + self.ahead,
            ask: &ask,
        };
        round.run().map(|done| done.expect("nobody else is at it"))
    }
    fn round(&self, m: &Middle) -> Done {
        let done = self.try_with(m, None).unwrap();
        assert_eq!(done.asks, None);
        done
    }
    fn state(&self) -> State {
        State::read(&self.home.0).unwrap()
    }
    /// The file is written at this moment by the clock of this computer.
    fn stamp(&self, m: &Middle, name: &str) {
        let at = UNIX_EPOCH + Duration::from_secs((m.now.get() + self.ahead) as u64);
        let file = fs::File::options().write(true).open(self.home.0.join(name));
        file.unwrap().set_modified(at).unwrap()
    }
    fn map(&self) -> Map<String, Value> {
        let text = fs::read(self.home.0.join("desktop.json"));
        text.map(|text| serde_json::from_slice(&text).unwrap())
            .unwrap_or_default()
    }
    fn prefs(&self) -> Prefs {
        Prefs::parse(Value::Object(self.map()).to_string().as_bytes())
    }
    fn change(&self, m: &Middle, does: impl FnOnce(&mut Prefs)) {
        let mut prefs = self.prefs();
        does(&mut prefs);
        let mut all = self.map();
        all.extend(prefs.map());
        self.write(m, "desktop.json", &Value::Object(all).to_string())
    }
    fn write(&self, m: &Middle, name: &str, text: &str) {
        fs::write(self.home.0.join(name), text).unwrap();
        self.stamp(m, name)
    }
    fn shelf(&self, m: &Middle, edit: Edit) {
        file::store_in(&self.home.0, &edit).unwrap();
        self.stamp(m, "desktop-shelf.json")
    }
    fn prompts(&self) -> Vec<(String, String)> {
        let kept = file::read_in(&self.home.0).unwrap();
        kept.prompts.into_iter().map(|p| (p.name, p.text)).collect()
    }
    fn person(&self) -> Persona {
        persona::load_in(&self.home.0)
    }
    fn personal(&self, m: &Middle, does: impl FnOnce(&mut Persona)) {
        let change = |persona: &mut Persona| {
            does(persona);
            Ok(())
        };
        persona::change_in(&self.home.0, change).unwrap();
        self.stamp(m, "persona.json")
    }
}
fn prompt(name: &str, text: &str) -> Edit {
    let (name, text) = (name.into(), text.into());
    Edit::Keep(Prompt { name, text }, None)
}
/// Two computers whose settings are the same.
fn two() -> (Middle, Pc, Pc) {
    two_with(0, 0)
}
fn two_with(a: i64, b: i64) -> (Middle, Pc, Pc) {
    let (m, a, b) = (Middle::new(), Pc::new(a), Pc::new(b));
    a.change(&m, |_| {});
    b.change(&m, |_| {});
    a.round(&m);
    b.round(&m);
    m.wait(60);
    (m, a, b)
}
