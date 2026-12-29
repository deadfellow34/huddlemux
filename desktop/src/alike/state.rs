//! What this computer remembers of the settings that it shares: which computer keeps them,
//! and how each one was when both sides were the same. It stands in a file of its own, so
//! it never goes along with the settings.
use crate::shared;
use huddlemux_core::system;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, path::Path};

const FILE: &str = "desktop-sync.json";
const KEPT: &str = "desktop-before-sync.json";
pub type Items = BTreeMap<String, Value>;

/// A setting that both sides know.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// The number of the change over there that was seen last.
    pub n: u64,
    /// How it stood here then. As long as it stands so, nobody has changed it here.
    pub own: Value,
    /// What stands over there, if that is not the same: a later version writes more.
    pub there: Option<Value>,
}
impl Known {
    pub fn new(n: u64, own: Value, there: Value) -> Self {
        let there = (there != own).then_some(there);
        Self { n, own, there }
    }
    pub fn there(&self) -> &Value {
        self.there.as_ref().unwrap_or(&self.own)
    }
}
/// When something was changed here that the other side has not heard of, and a mark of what
/// it was changed to.
#[derive(Clone, Debug, PartialEq)]
pub struct Since {
    pub at: i64,
    pub mark: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub on: bool,
    /// The computer that keeps the file, by its id.
    pub place: String,
    /// The file over there. Empty until it was decided which side counts.
    pub doc: String,
    pub rev: u64,
    /// When it last went well.
    pub last: i64,
    pub items: BTreeMap<String, Known>,
    pub since: BTreeMap<String, Since>,
    /// News of a setting that somebody was changing here at that moment.
    pub waits: BTreeMap<String, (u64, Value)>,
}
fn object(v: &Value, key: &str) -> Map<String, Value> {
    v[key].as_object().cloned().unwrap_or_default()
}
impl State {
    /// Another computer, or another time: who counts is decided anew.
    pub fn fresh(on: bool, place: String) -> Self {
        Self {
            on,
            place,
            ..Self::default()
        }
    }
    fn parse(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let known = |v: &Value| {
            Some(Known {
                n: v["n"].as_u64()?,
                own: v.get("own")?.clone(),
                there: v.get("there").cloned(),
            })
        };
        let since = |v: &Value| {
            let mark = v[1].as_str()?.to_owned();
            Some(Since {
                at: v[0].as_i64()?,
                mark,
            })
        };
        let waits = |v: &Value| Some((v[0].as_u64()?, v.get(1)?.clone()));
        Self {
            on: v["on"] == true,
            place: text("place"),
            doc: text("doc"),
            rev: v["rev"].as_u64().unwrap_or(0),
            last: v["last"].as_i64().unwrap_or(0),
            items: all(object(v, "items"), known),
            since: all(object(v, "since"), since),
            waits: all(object(v, "waits"), waits),
        }
    }
    fn encode(&self) -> Value {
        let items = self.items.iter().map(|(key, known)| {
            let mut v = json!({"n":known.n,"own":known.own});
            if let Some(there) = &known.there {
                v["there"] = there.clone()
            }
            (key.clone(), v)
        });
        let since = self.since.iter();
        let since = since.map(|(key, one)| (key.clone(), json!([one.at, one.mark])));
        let waits = self.waits.iter();
        let waits = waits.map(|(key, (n, v))| (key.clone(), json!([n, v])));
        json!({
            "on":self.on,"place":self.place,"doc":self.doc,"rev":self.rev,"last":self.last,
            "items":Value::Object(items.collect()),
            "since":Value::Object(since.collect()),
            "waits":Value::Object(waits.collect()),
        })
    }
    /// A file that nobody can read any more says that nothing is shared.
    pub fn read(home: &Path) -> Result<Self, String> {
        let text = shared::text(&home.join(FILE));
        let text = text.map_err(|_| "Eşitleme bilgisi okunamadı.")?;
        let v = text.and_then(|text| serde_json::from_slice(&text).ok());
        Ok(v.map(|v| Self::parse(&v)).unwrap_or_default())
    }
    /// Changes what the file says at this moment, for every window writes it.
    pub fn change(home: &Path, does: impl FnOnce(&mut Self)) -> Result<Self, String> {
        let wrong = "Eşitleme bilgisi kaydedilemedi.";
        system::private(home).map_err(|_| wrong)?;
        let _lock = shared::hold(home, "desktop-sync")?;
        let mut state = Self::read(home)?;
        let before = state.clone();
        does(&mut state);
        if state != before {
            let text = state.encode().to_string();
            system::atomic(&home.join(FILE), text.as_bytes()).map_err(|_| wrong)?
        }
        Ok(state)
    }
}
fn all<T>(from: Map<String, Value>, read: impl Fn(&Value) -> Option<T>) -> BTreeMap<String, T> {
    let one = |(key, v): (String, Value)| Some((key, read(&v)?));
    from.into_iter().filter_map(one).collect()
}

/// The settings that lost when it was decided which side counts. The user can have them
/// back.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub at: i64,
    /// They were those of this computer.
    pub here: bool,
    pub items: Items,
}
impl Kept {
    pub fn read(home: &Path) -> Option<Self> {
        let text = shared::text(&home.join(KEPT)).ok()??;
        let v: Value = serde_json::from_slice(&text).ok()?;
        Some(Self {
            at: v["at"].as_i64()?,
            here: v["here"].as_bool()?,
            items: object(&v, "items").into_iter().collect(),
        })
    }
    pub fn write(&self, home: &Path) -> Result<(), String> {
        let v = json!({"at":self.at,"here":self.here,"items":self.items});
        let done = system::atomic(&home.join(KEPT), v.to_string().as_bytes());
        done.map_err(|_| "Önceki ayarların kopyası saklanamadı.".into())
    }
}
