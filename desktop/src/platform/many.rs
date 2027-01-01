//! The settings while more than one window of Ortak is open.
use super::{Prefs, keeps};
use crate::shared::{self, Changes, merged};
use huddlemux_core::system;
use serde_json::{Map, Value};
use std::path::Path;

const NAME: &str = "desktop.json";
/// Where a window stands is its own business. The file has it from the window that
/// changed it last.
const OWN: [&str; 10] = [
    "project", "recent", "scope", "usual", "aside", "left", "right", "beside", "panel", "bottom",
];
static SAID: Changes<Said> = Changes::new();

/// The settings of a window as they were when it last handed them over, and now.
struct Said {
    before: Map<String, Value>,
    now: Map<String, Value>,
}
/// What stands in the file, and the settings here when that was asked.
#[derive(Clone, Debug)]
pub(crate) struct News {
    asked: Map<String, Value>,
    file: Map<String, Value>,
}

/// What the file says about each setting of this version. One that it lacks is as
/// it is here.
pub(super) fn seen(data: &[u8], own: &Prefs) -> Map<String, Value> {
    let mut all = own.map();
    all.extend(serde_json::from_slice::<Map<_, _>>(data).unwrap_or_default());
    all
}
/// Only changed leaves of sparse preferences belong to this window. Missing
/// entries can be explicit resets, including the last key in a group.
fn apply_fields(file: &mut Value, before: &Value, now: &Value) {
    if before == now {
        return;
    }
    if !before.is_object() && !now.is_object() {
        file.clone_from(now);
        return;
    }
    let empty = Map::new();
    let was = before.as_object().unwrap_or(&empty);
    let new = now.as_object().unwrap_or(&empty);
    if !file.is_object() {
        *file = Value::Object(Map::new());
    }
    let out = file.as_object_mut().unwrap();
    for key in was
        .keys()
        .chain(new.keys().filter(|k| !was.contains_key(*k)))
    {
        if was.get(key) == new.get(key) {
            continue;
        }
        let entry = out.entry(key.clone()).or_insert(Value::Null);
        apply_fields(entry, &before[key], &now[key]);
        if !new.contains_key(key) && entry.as_object().is_none_or(Map::is_empty) {
            out.remove(key);
        }
    }
}
fn apply(file: Map<String, Value>, said: &Said) -> Map<String, Value> {
    let mut result = merged(file.clone(), &said.before, &said.now);
    for key in ["agent_limits", "context_sizes"] {
        if let (Some(before), Some(now)) = (said.before.get(key), said.now.get(key))
            && before != now
            && let Some(mut there) = file.get(key).cloned()
        {
            apply_fields(&mut there, before, now);
            result.insert(key.into(), there);
        }
    }
    result
}
fn store(home: &Path, all: &[Said]) -> Result<(), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-settings")?;
    let file = home.join(NAME);
    let text = shared::text(&file).map_err(|e| format!("Ayarlar okunamadı. {e}"))?;
    // Nobody has anything of a file that is broken.
    let there = text.and_then(|text| serde_json::from_slice(&text).ok());
    let there: Map<_, _> = there.unwrap_or_default();
    let new = all.iter().fold(there.clone(), apply);
    if new == there {
        return Ok(());
    }
    system::atomic(&file, Value::Object(new).to_string().as_bytes()).map_err(|e| e.to_string())
}
/// Writes what was handed over.
pub(crate) fn save() -> Result<(), String> {
    SAID.write(|all| store(&system::own()?, all)).map(drop)
}

impl Prefs {
    pub fn read() -> Self {
        let text = system::own().map(|home| shared::text(&home.join(NAME)));
        match text {
            Ok(Ok(Some(data))) => Self::parse(&data),
            _ => Self::default(),
        }
    }
    pub(crate) fn map(&self) -> Map<String, Value> {
        serde_json::from_str(&self.encode()).unwrap_or_default()
    }
    /// What this window knows to stand in the file.
    pub(crate) fn known(&self) -> Map<String, Value> {
        self.seen.clone().unwrap_or_else(|| Self::default().map())
    }
    fn said(&mut self) -> Said {
        let before = self.known();
        let now = self.map();
        self.seen = Some(now.clone());
        Said { before, now }
    }
    /// Hands over what was changed here since the last time. `save` writes it.
    pub(crate) fn hand_over(&mut self) {
        if !keeps() {
            return;
        }
        let said = self.said();
        if said.before != said.now {
            SAID.add(said)
        }
    }
    /// What a new chat starts with was chosen on another computer (alike.rs).
    pub(crate) fn begin_with(&mut self, usual: &Value) {
        let mut all = self.map();
        all.insert("usual".into(), usual.clone());
        self.usual = Self::parse(Value::Object(all).to_string().as_bytes()).usual;
        if let Some(seen) = &mut self.seen {
            seen.insert("usual".into(), usual.clone());
        }
    }
    /// Takes over what another window has changed.
    pub(crate) fn follow(&mut self, news: News) -> bool {
        let (mut own, mut seen) = (self.map(), self.known());
        let mut any = false;
        for (key, value) in news.file {
            let before = news.asked.get(&key).filter(|v| **v != value);
            // What was changed here meanwhile is newer.
            let rests = before == seen.get(&key) && before == own.get(&key);
            if before.is_none() || !rests || OWN.contains(&key.as_str()) {
                continue;
            }
            own.insert(key.clone(), value.clone());
            seen.insert(key, value);
            any = true
        }
        if any {
            *self = Self::parse(Value::Object(own).to_string().as_bytes());
            self.seen = Some(seen)
        }
        any
    }
}
impl News {
    /// Reads the file again, after everything that was changed here is in it.
    /// `asked` is what `Prefs::known` says.
    pub fn read(asked: Map<String, Value>) -> Result<Self, String> {
        save()?;
        Self::read_in(&system::own()?, asked)
    }
    pub(crate) fn read_in(home: &Path, asked: Map<String, Value>) -> Result<Self, String> {
        let text = shared::text(&home.join(NAME)).map_err(|e| e.to_string())?;
        let file = text.and_then(|text| serde_json::from_slice(&text).ok());
        let file = file.unwrap_or_default();
        Ok(Self { asked, file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Home;
    use serde_json::json;
    use std::{fs, path::PathBuf};

    fn file(home: &Home) -> Prefs {
        Prefs::parse(&fs::read(home.0.join(NAME)).unwrap())
    }
    fn write(home: &Home, prefs: &mut Prefs) {
        store(&home.0, &[prefs.said()]).unwrap()
    }

    #[test]
    fn windows_keep_independent_changes_to_local_and_remote_agent_limits() {
        use huddlemux_core::connection::Connection::Codex;
        let home = Home::new("agent-changes");
        let (mut a, mut b) = (Prefs::default(), Prefs::default());
        a.agent_limits.set_off(false, true);
        b.agent_limits.set(Codex, true, 3.try_into().ok());
        write(&home, &mut a);
        write(&home, &mut b);
        let on_disk = file(&home);
        assert!(on_disk.agent_limits.off(false));
        assert_eq!(on_disk.agent_limits.get(Codex, true).unwrap().get(), 3);
        b.agent_limits.set(Codex, true, None);
        write(&home, &mut b);
        let after = file(&home);
        assert!(after.agent_limits.off(false));
        assert_eq!(after.agent_limits.get(Codex, true), None);
    }

    #[test]
    fn two_windows_keep_what_the_other_one_has_changed() {
        let home = Home::new("settings");
        let mut one = Prefs {
            theme: 1,
            pinned: vec!["a".into()],
            ..Prefs::default()
        };
        write(&home, &mut one);
        let (mut one, mut two) = (file(&home), file(&home));
        one.font = 18;
        one.pinned.push("b".into());
        write(&home, &mut one);
        two.theme = 4;
        two.pinned = vec!["c".into()];
        write(&home, &mut two);
        let both = file(&home);
        assert_eq!((both.theme, both.font), (4, 18));
        assert_eq!(both.pinned, ["c", "b"], "“a” was taken away in one");
        // What was said once is not said again over a newer change.
        two.theme = 2;
        write(&home, &mut two);
        one.clock = false;
        write(&home, &mut one);
        let both = file(&home);
        assert_eq!((both.theme, both.clock), (2, false));
    }
    #[test]
    fn a_file_of_another_version_keeps_what_only_that_one_knows() {
        let home = Home::new("settings-versions");
        fs::create_dir_all(&home.0).unwrap();
        let old = r#"{"theme":2,"detail":"low","summary":true,"yarın":{"a":1}}"#;
        fs::write(home.0.join(NAME), old).unwrap();
        let mut one = file(&home);
        one.zoom = 110;
        write(&home, &mut one);
        let text = fs::read(home.0.join(NAME)).unwrap();
        let v: Value = serde_json::from_slice(&text).unwrap();
        assert_eq!((&v["yarın"], &v["theme"]), (&json!({"a":1}), &json!(2)));
        // What an old file means is written down with the first change.
        assert_eq!(
            (&v["detail"], &v["summary"]),
            (&json!("medium"), &json!(false))
        );
        assert_eq!((&v["zoom"], &v["clock"]), (&json!(110), &json!(true)));
    }
    #[test]
    fn settings_that_cannot_be_read_are_not_written_over() {
        let home = Home::new("settings-held");
        fs::create_dir_all(home.0.join(NAME)).unwrap();
        let mut one = Prefs {
            theme: 3,
            ..Prefs::default()
        };
        let why = store(&home.0, &[one.said()]).unwrap_err();
        assert!(why.starts_with("Ayarlar okunamadı."), "{why}");
        assert!(home.0.join(NAME).is_dir());
    }
    #[test]
    fn a_window_follows_the_settings_but_stays_where_it_is() {
        let home = Home::new("settings-follow");
        write(&home, &mut Prefs::default());
        let (mut one, mut two) = (file(&home), file(&home));
        two.theme = 5;
        two.font = 20;
        two.left = 300.;
        two.dir = PathBuf::from("/başka");
        write(&home, &mut two);
        let news = |one: &Prefs| News::read_in(&home.0, one.known()).unwrap();
        let read = news(&one);
        // Changed here after the file was read: that stays, and is still handed over.
        one.font = 15;
        assert!(one.follow(read));
        assert_eq!((one.theme, one.font), (5, 15));
        assert_eq!((one.left, one.dir.as_os_str().is_empty()), (256., true));
        write(&home, &mut one);
        let both = file(&home);
        assert_eq!((both.theme, both.font, both.left), (5, 15, 300.));
        let read = news(&one);
        assert!(!one.follow(read), "nothing new");
    }
}
