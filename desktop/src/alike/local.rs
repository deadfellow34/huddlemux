//! The settings of this computer as they stand in its files, and how those of the other one
//! get in there. Every window of Huddlemux follows its files, so nothing else has to know.
//! What comes from elsewhere is read the way the own files are read, and it counts only if
//! that leaves it as it was.
use super::{
    list::{
        self, CHAT, DESKTOP, LOOSE, PERSON, PROMPT, Part, TRAVELS, key, persona_keys, prompt_key,
    },
    state::Items,
};
use crate::{
    composer::taken,
    notes::{self, Mark},
    platform::Prefs,
    shared::{self, hold},
    shelf::file::{self, Edit, Kept, PROMPTS, Prompt, word},
};
use huddlemux_core::{
    alike::LARGE,
    connection::Connection,
    json,
    persona::{self, Persona},
    secrets, system,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::UNIX_EPOCH,
};

const SETTINGS: &str = "desktop.json";
const CHOICES: &str = "persona.json";
const SHELF: &str = "desktop-shelf.json";
const NOTES: &str = "desktop-chats.json";
/// More names of chats than this are not taken along.
const CHATS: usize = 2000;
/// Longest text of a setting that is one line, in letters.
const LINE: usize = 200;

/// Why something does not go along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// It looks like a key or a password.
    Secret,
    Large,
    /// There are as many as there may be.
    Full,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub items: Items,
    /// What stays here, by its key.
    pub left: BTreeMap<String, Why>,
    /// Kinds whose file is not there. That is no wish to take everything away.
    pub absent: BTreeSet<&'static str>,
    /// When the file of a kind was changed last.
    pub times: BTreeMap<&'static str, i64>,
}
impl Here {
    fn put(&mut self, key: String, value: Value, why: Option<Why>) {
        match why {
            Some(why) => drop(self.left.insert(key, why)),
            None => drop(self.items.insert(key, value)),
        }
    }
    pub fn get(&self, key: &str) -> &Value {
        self.items.get(key).unwrap_or(&Value::Null)
    }
}

fn unread(name: &str) -> String {
    format!("{name} okunamadı, ayarlar eşitlenmedi.")
}
/// The text of a file that can be read. Nobody knows what a broken one wants to say, and
/// the other computer must not hear "nothing" from it.
fn sound(home: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let text = shared::text(&home.join(name)).map_err(|_| unread(name))?;
    // The one that reads it for the window has its limits.
    let good = |text: &Vec<u8>| {
        json::parse(text).is_some() && serde_json::from_slice::<Map<String, Value>>(text).is_ok()
    };
    match text {
        Some(text) if !good(&text) => Err(unread(name)),
        text => Ok(text),
    }
}
/// A persona in which every choice says something, also when it is as usual.
fn told(persona: &Persona) -> Items {
    let v: Value = serde_json::from_str(&persona.encode()).unwrap_or_default();
    let usual = |name: &str| match name {
        "notes" => json!([]),
        "memory" => json!({}),
        _ => json!(""),
    };
    let one = |name| {
        (
            key(PERSON, name),
            v.get(name).cloned().unwrap_or(usual(name)),
        )
    };
    persona_keys().map(one).collect()
}
fn prompt(p: &Prompt) -> Value {
    json!({"name":p.name,"text":p.text})
}
/// The bytes of a value as the other side counts them.
pub fn size(value: &Value) -> usize {
    let text = value.to_string();
    let read = json::parse(text.as_bytes());
    read.map_or(usize::MAX, |read| read.encode().len())
}
/// Whether the value says something that nobody else may read.
fn secret(value: &Value) -> bool {
    match value {
        Value::String(text) => secrets::mask(text) != *text,
        Value::Array(all) => all.iter().any(secret),
        Value::Object(all) => all.values().any(secret),
        _ => false,
    }
}
/// The settings of a computer on which nobody has changed anything.
pub fn first() -> Items {
    let mut all = desktop(&Prefs::default());
    all.extend(told(&Persona::default()));
    all
}
fn desktop(prefs: &Prefs) -> Items {
    let own = prefs.map();
    let one = |part: &Part| (key(DESKTOP, part.name), list::read(part, &own));
    TRAVELS.iter().map(one).collect()
}
/// Everything here that the other computer may know. `place` is the computer in the middle:
/// both sides have its chats.
pub fn read(home: &Path, place: &str) -> Result<Here, String> {
    let mut here = Here::default();
    let mut text = |kind, name| {
        let text = sound(home, name)?;
        let time = fs::metadata(home.join(name)).and_then(|meta| meta.modified());
        let time = time.ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        match (&text, time) {
            (None, _) => drop(here.absent.insert(kind)),
            (_, Some(time)) => drop(here.times.insert(kind, time.as_secs() as i64)),
            _ => {}
        }
        Ok::<_, String>(text)
    };
    let settings = text(DESKTOP, SETTINGS)?;
    let person = text(PERSON, CHOICES)?;
    let shelf = text(PROMPT, SHELF)?;
    let notes = text(CHAT, NOTES)?.unwrap_or_default();
    let prefs = settings.map_or_else(Prefs::default, |text| Prefs::parse(&text));
    let person = person.map(|text| Persona::read(&String::from_utf8_lossy(&text)));
    let shelf = match shelf {
        Some(text) => Kept::parse(&text).ok_or_else(|| unread(SHELF))?,
        None => Kept::default(),
    };
    let mut all = desktop(&prefs);
    all.extend(told(&person.unwrap_or_default()));
    all.extend(
        shelf
            .prompts
            .iter()
            .map(|p| (prompt_key(&p.name), prompt(p))),
    );
    for (key, value) in all {
        let why = match size(&value) > LARGE {
            true => Some(Why::Large),
            false => secret(&value).then_some(Why::Secret),
        };
        here.put(key, value, why)
    }
    let chats = chats(&notes, place, &prefs.pinned);
    for (n, (key, value)) in chats.into_iter().enumerate() {
        let why = match n < CHATS {
            true => secret(&value).then_some(Why::Secret),
            false => Some(Why::Full),
        };
        here.put(key, value, why)
    }
    Ok(here)
}
/// Names, folders, labels and pins of the chats of the computer in the middle.
fn chats(notes: &[u8], place: &str, pins: &[String]) -> Items {
    let front = format!("{place}/");
    let mut marks: BTreeMap<String, Mark> = notes::marks_in(notes, &front);
    for pin in pins.iter().filter_map(|pin| pin.strip_prefix(&front)) {
        marks.entry(pin.to_owned()).or_default().pin = true
    }
    let good = marks.into_iter().filter(|(id, _)| chat(id));
    good.map(|(id, mark)| (key(CHAT, &id), mark.encode()))
        .collect()
}
/// "Claude Code:0f3a…", the way a chat is called in the notes.
fn chat(id: &str) -> bool {
    let known = Connection::ALL.iter().any(|conn| {
        let rest = id.strip_prefix(&conn.to_string());
        let rest = rest.and_then(|rest| rest.strip_prefix(':'));
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        rest.is_some_and(|rest| !rest.is_empty() && rest.chars().all(plain))
    });
    known && id.len() <= 160
}

/// Whether `there` says what this version reads in it. It may say more.
fn covers(there: &Value, read: &Value) -> bool {
    match (there, read) {
        (Value::Object(there), Value::Object(read)) => read
            .iter()
            .all(|(key, read)| there.get(key).is_some_and(|there| covers(there, read))),
        (Value::Array(there), Value::Array(read)) => {
            there.len() == read.len() && there.iter().zip(read).all(|(a, b)| covers(a, b))
        }
        _ => there == read,
    }
}
fn plain(value: &Value) -> bool {
    match value {
        Value::String(text) => text.chars().count() <= LINE && !text.chars().any(char::is_control),
        Value::Array(all) => all.iter().all(plain),
        Value::Object(all) => all.values().all(plain),
        _ => true,
    }
}
/// How a setting of the other computer stands in the files of this one. None: this version
/// cannot use it, or it is no such setting at all.
pub fn fits(name: &str, value: &Value) -> Option<Value> {
    if size(value) > LARGE {
        return None;
    }
    let (kind, own) = name.split_once('/')?;
    if value.is_null() {
        return LOOSE.contains(&kind).then_some(Value::Null);
    }
    let read = match kind {
        DESKTOP => {
            let part = list::part_of(own).filter(|_| plain(value))?;
            let mut all = Prefs::default().map();
            list::write(part, value, &mut all);
            let prefs = Prefs::parse(Value::Object(all).to_string().as_bytes());
            list::read(part, &prefs.map())
        }
        PERSON => {
            let own = persona_keys().find(|key| *key == own)?;
            let persona = Persona::read(&json!({own:value}).to_string());
            told(&persona).remove(name)?
        }
        PROMPT => {
            let name = value["name"].as_str().filter(|name| *name == word(name))?;
            let text = value["text"]
                .as_str()
                .filter(|text| !text.trim().is_empty())?;
            let odd = |c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t');
            // A later version may have a command of this name.
            let bad = name.is_empty() || taken(name) || text.contains(odd);
            if bad || prompt_key(name) != key(PROMPT, own) {
                return None;
            }
            json!({"name":name,"text":text})
        }
        CHAT if chat(own) => Mark::read(value)?.encode(),
        _ => return None,
    };
    covers(value, &read).then_some(read)
}
/// `own` with what a later version has written beside what this one knows of `there`.
pub fn with_more(own: &Value, there: &Value, known: &Value) -> Value {
    let (Value::Object(own), Value::Object(there), Value::Object(known)) = (own, there, known)
    else {
        return own.clone();
    };
    let mut all = own.clone();
    for (key, there) in there {
        match (known.get(key), all.get_mut(key)) {
            (Some(known), Some(own)) => *own = with_more(own, there, known),
            (None, None) => drop(all.insert(key.clone(), there.clone())),
            _ => {}
        }
    }
    Value::Object(all)
}

/// A setting that shall change: its name, how it stood when it was read, and the new one.
type Change<'a> = (&'a str, &'a Value, &'a Value);
/// What has become of them, by their keys.
#[derive(Debug, Default)]
pub struct Written {
    pub done: BTreeSet<String>,
    /// There was no room for these.
    pub full: Vec<String>,
}
/// Puts these settings into the files of this computer. One that does not stand as in
/// `before` any more stays: whatever was changed here since then is newer. That is looked
/// at while nobody else can write the file.
pub fn write<'n>(
    home: &Path,
    place: &str,
    before: &'n Here,
    new: &'n Items,
) -> Result<Written, String> {
    let of = |kind: &str| -> Vec<Change<'n>> {
        let free = new
            .iter()
            .filter(|(key, _)| !before.left.contains_key(*key));
        let own = |(key, value): (&'n String, &'n Value)| {
            let (own, name) = key.split_once('/')?;
            (own == kind).then_some((name, before.get(key), value))
        };
        free.filter_map(own).collect()
    };
    let mut told = Written::default();
    let mut done = |kind: &str, names: Vec<String>| {
        let keys = names.iter().map(|name| key(kind, name));
        told.done.extend(keys)
    };
    done(DESKTOP, settings(home, &of(DESKTOP))?);
    done(PERSON, choices(home, &of(PERSON))?);
    let (names, full) = prompts(home, &of(PROMPT))?;
    done(PROMPT, names);
    let known = before.items.keys().chain(before.left.keys());
    let known = known.filter(|key| key.starts_with(CHAT)).count();
    let (marks, over) = room(of(CHAT), CHATS.saturating_sub(known));
    done(CHAT, take_chats(home, place, &marks)?);
    told.full = full;
    told.full.extend(over);
    Ok(told)
}
/// The chats for which there is room, and the keys of the others.
fn room(all: Vec<Change<'_>>, mut free: usize) -> (Vec<Change<'_>>, Vec<String>) {
    let mut over = Vec::new();
    let fits = |(id, old, new): &Change<'_>| {
        let more = old.is_null() && !new.is_null();
        if more && free == 0 {
            over.push(key(CHAT, id));
            return false;
        }
        free -= usize::from(more);
        true
    };
    let kept = all.into_iter().filter(fits).collect();
    (kept, over)
}
const UNSAVED: &str = "Gelen ayarlar kaydedilemedi.";
/// Changes desktop.json for every window.
fn in_settings<T>(
    home: &Path,
    does: impl FnOnce(&mut Map<String, Value>) -> T,
) -> Result<T, String> {
    system::private(home).map_err(|_| UNSAVED)?;
    let _lock = hold(home, "desktop-settings")?;
    let text = sound(home, SETTINGS)?;
    let mut all: Map<String, Value> = text
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default();
    let before = all.clone();
    let done = does(&mut all);
    if all != before {
        let text = Value::Object(all).to_string();
        // Nobody could read a file that is too large.
        json::parse(text.as_bytes()).ok_or(UNSAVED)?;
        system::atomic(&home.join(SETTINGS), text.as_bytes()).map_err(|_| UNSAVED)?
    }
    Ok(done)
}
fn settings(home: &Path, new: &[Change<'_>]) -> Result<Vec<String>, String> {
    if new.is_empty() {
        return Ok(Vec::new());
    }
    in_settings(home, |all| {
        let now = desktop(&Prefs::parse(
            Value::Object(all.clone()).to_string().as_bytes(),
        ));
        let same = |(name, old, _): &&Change<'_>| now.get(&key(DESKTOP, name)) == Some(*old);
        let mut done = Vec::new();
        for (name, _, value) in new.iter().filter(same) {
            if let Some(part) = list::part_of(name) {
                list::write(part, value, all);
                done.push((*name).to_owned())
            }
        }
        done
    })
}
fn choices(home: &Path, new: &[Change<'_>]) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    if new.is_empty() {
        return Ok(done);
    }
    let does = |persona: &mut Persona| {
        let now = told(persona);
        let mut all: Value = serde_json::from_str(&persona.encode()).unwrap_or_default();
        for (name, old, value) in new {
            if now.get(&key(PERSON, name)) == Some(*old) {
                all[*name] = (*value).clone();
                done.push((*name).to_owned())
            }
        }
        *persona = Persona::read(&all.to_string());
        Ok(())
    };
    persona::change_in(home, does)?;
    Ok(done)
}
/// The names of those that are there now, and the keys of those for which there is no room.
fn prompts(home: &Path, new: &[Change<'_>]) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut done, mut full) = (Vec::new(), Vec::new());
    if new.is_empty() {
        return Ok((done, full));
    }
    // Those that go make room for the others.
    let (gone, come): (Vec<_>, Vec<_>) = new.iter().partition(|(.., value)| value.is_null());
    let does = |kept: &mut Kept| {
        for (name, old, value) in gone.into_iter().chain(come) {
            if kept.find(name).map_or(Value::Null, prompt) != *old {
                continue;
            }
            let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
            let edit = match value.is_null() {
                true => Edit::Drop((*name).to_owned()),
                false if old.is_null() && kept.prompts.len() >= PROMPTS => {
                    full.push(key(PROMPT, name));
                    continue;
                }
                false => {
                    let (name, text) = (text("name"), text("text"));
                    Edit::Keep(Prompt { name, text }, None)
                }
            };
            kept.apply(&edit);
            done.push((*name).to_owned())
        }
    };
    file::change_in(home, does)?;
    Ok((done, full))
}
fn take_chats(home: &Path, place: &str, new: &[Change<'_>]) -> Result<Vec<String>, String> {
    if new.is_empty() {
        return Ok(Vec::new());
    }
    let read = |value: &Value| Mark::read(value).unwrap_or_default();
    let marks = new.iter();
    let marks: BTreeMap<_, _> = marks
        .map(|(id, old, new)| ((*id).to_owned(), (read(old), read(new))))
        .collect();
    let front = format!("{place}/");
    let done = notes::take_marks(home, &front, marks.clone())?;
    in_settings(home, |all| {
        let pins = all.entry("pins").or_insert_with(|| json!([]));
        let Some(pins) = pins.as_array_mut() else {
            return;
        };
        for (id, (old, new)) in marks.iter().filter(|(id, _)| done.contains(*id)) {
            let pin = json!(format!("{front}{id}"));
            // Pinned or not since then: that is newer.
            match (pins.contains(&pin), new.pin) {
                (now, _) if now != old.pin => {}
                (false, true) => pins.push(pin),
                (true, false) => pins.retain(|own| *own != pin),
                _ => {}
            }
        }
    })?;
    Ok(done.into_iter().collect())
}
