//! The chats that stand on top of the lists and those that were put away, for whoever looks
//! at this computer from elsewhere: the phone and a window over SSH see the same. The logs
//! belong to the assistants, so this stands in a file of Ortak's own.
use crate::{
    connection::Connection,
    json::{self, quote},
    system,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

/// What a host says about itself that knows this, and the name of the request.
pub const FEATURE: &str = "mark";
const FILE: &str = "chat-marks.json";
/// More are not kept. The oldest that were put away go first.
const MOST: usize = 4096;
/// Longer names of sessions are not from an assistant.
const NAME: usize = 200;
const TRIES: u32 = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub pin: bool,
    /// When it was put away, 0 for never. A message after that brings it back.
    pub away: i64,
    /// Colour label (0 = none, 1..=6).
    pub tint: u8,
    /// Optional folder name for grouping.
    pub folder: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Pin(bool),
    /// Put away at this time, or 0 to bring it back.
    Away(i64),
    /// Label colour (0..=6) and folder name.
    Label {
        tint: u8,
        folder: String,
    },
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks(BTreeMap<String, Mark>);

#[cfg(not(test))]
fn own() -> Result<PathBuf, String> {
    system::own()
}
/// Tests see and change no list of the user, only one that they have made.
#[cfg(test)]
fn own() -> Result<PathBuf, String> {
    let home = tests::HOME.with(|home| home.borrow().clone());
    home.ok_or_else(|| "Bu testte liste yok.".into())
}
fn key(connection: Connection, session: &str) -> String {
    format!("{connection}:{session}")
}
impl Marks {
    pub fn read() -> Self {
        own().map_or_else(|_| Self::default(), |home| Self::read_in(&home))
    }
    fn read_in(home: &Path) -> Self {
        fs::read(home.join(FILE)).map_or_else(|_| Self::default(), |data| Self::parse(&data))
    }
    /// The decision to delete must use the same snapshot that was validated.
    pub(crate) fn for_cleanup() -> Option<Self> {
        match own() {
            Ok(home) => Self::checked_in(&home).ok(),
            Err(_) if cfg!(test) => Some(Self::default()),
            Err(_) => None,
        }
    }
    fn checked_in(home: &Path) -> Result<Self, String> {
        let data = system::record(&home.join(FILE), |v| {
            let json::Value::Array(chats) = &v["chats"] else {
                return false;
            };
            chats
                .iter()
                .all(|c| !c["key"].text().is_empty() && matches!(c["pin"], json::Value::Bool(_)))
        })?;
        Ok(data.as_deref().map_or_else(Self::default, Self::parse))
    }
    fn parse(data: &[u8]) -> Self {
        let Some(v) = json::parse(data) else {
            return Self::default();
        };
        let marks = v["chats"].items().iter().filter_map(|v| {
            let mark = Mark {
                pin: v["pin"].yes(),
                away: v["away"].number().unwrap_or(0),
                tint: v["tint"].number::<u8>().unwrap_or(0).min(6),
                folder: v["folder"].text().trim().chars().take(80).collect(),
            };
            let key = v["key"].text();
            (!key.is_empty() && mark != Mark::default()).then(|| (key.to_owned(), mark))
        });
        Self(marks.collect())
    }
    fn encode(&self) -> String {
        let all = self.0.iter().map(|(key, mark)| {
            let (pin, away, tint) = (mark.pin, mark.away, mark.tint);
            let tint_part = if tint > 0 {
                format!(r#","tint":{tint}"#)
            } else {
                String::new()
            };
            let folder_part = if !mark.folder.is_empty() {
                format!(r#","folder":{}"#, quote(&mark.folder))
            } else {
                String::new()
            };
            format!(
                r#"{{"key":{},"pin":{pin},"away":{away}{tint_part}{folder_part}}}"#,
                quote(key)
            )
        });
        format!(r#"{{"chats":[{}]}}"#, all.collect::<Vec<_>>().join(","))
    }
    pub fn of(&self, connection: Connection, session: &str) -> Mark {
        let mark = self.0.get(&key(connection, session));
        mark.cloned().unwrap_or_default()
    }
    /// The same for a chat that was used last at this time. A new message brings one that
    /// was put away back.
    pub fn at(&self, connection: Connection, session: Option<&str>, last: i64) -> Mark {
        let mark = session.map_or_else(Mark::default, |id| self.of(connection, id));
        let away = if mark.away >= last { mark.away } else { 0 };
        Mark { away, ..mark }
    }
    fn change(&mut self, key: String, change: Change) {
        let mark = self.0.entry(key.clone()).or_default();
        match change {
            Change::Pin(on) => mark.pin = on,
            Change::Away(at) => mark.away = at,
            Change::Label { tint, folder } => {
                mark.tint = tint.min(6);
                mark.folder = folder.trim().chars().take(80).collect();
            }
        }
        if *mark == Mark::default() {
            self.0.remove(&key);
        }
        while self.0.len() > MOST {
            let oldest = self.0.iter().min_by_key(|(_, m)| (m.pin, m.away));
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                break;
            };
            self.0.remove(&oldest);
        }
    }
}
/// Notes it in the file. Other programs may do the same at this moment.
pub fn set(connection: Connection, session: &str, change: Change) -> Result<(), String> {
    set_in(&own()?, connection, session, change)
}
fn set_in(
    home: &Path,
    connection: Connection,
    session: &str,
    change: Change,
) -> Result<(), String> {
    if session.is_empty() || session.len() > NAME || session.chars().any(char::is_control) {
        return Err("Bu sohbet henüz işaretlenemez.".into());
    }
    let locks = home.join("locks");
    system::private(&locks).map_err(|e| e.to_string())?;
    let lock = locks.join("chat-marks.lock");
    let mut tries = 0;
    let _lock = loop {
        match system::lock(&lock, false) {
            Ok(lock) => break lock,
            Err(_) if tries < TRIES => tries += 1,
            Err(_) => return Err("Sohbet listesi şu an yazılıyor, yeniden dene.".into()),
        }
        thread::sleep(Duration::from_millis(5))
    };
    let file = home.join(FILE);
    // One that cannot be read is not written over.
    let mut marks = Marks::checked_in(home)?;
    marks.change(key(connection, session), change);
    system::atomic(&file, marks.encode().as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        /// Where the marks of this test are.
        pub static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }
    pub struct Home(pub PathBuf);
    impl Home {
        /// The rest of this test keeps its marks here.
        pub fn here(name: &str) -> Self {
            let home = Self::new(name);
            HOME.with(|own| *own.borrow_mut() = Some(home.0.clone()));
            home
        }
        fn new(name: &str) -> Self {
            let dir = format!("ortak-marks-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    const CLAUDE: Connection = Connection::Claude;

    #[test]
    fn what_was_marked_is_there_for_the_next_who_looks() {
        let home = Home::new("kept");
        assert_eq!(Marks::read_in(&home.0), Marks::default());
        let set = |id, change| set_in(&home.0, CLAUDE, id, change);
        set("a1", Change::Pin(true)).unwrap();
        set("a1", Change::Away(50)).unwrap();
        set("b1", Change::Away(70)).unwrap();
        let marks = Marks::read_in(&home.0);
        assert_eq!(
            marks.of(CLAUDE, "a1"),
            Mark {
                pin: true,
                away: 50,
                ..Default::default()
            }
        );
        assert_eq!(marks.of(Connection::Codex, "a1"), Mark::default());
        // A newer message brings it back, and the pin stays.
        assert_eq!(
            marks.at(CLAUDE, Some("a1"), 51),
            Mark {
                pin: true,
                away: 0,
                ..Default::default()
            }
        );
        assert_eq!(marks.at(CLAUDE, Some("b1"), 70).away, 70);
        assert_eq!(marks.at(CLAUDE, None, 1), Mark::default());
        set("a1", Change::Pin(false)).unwrap();
        set("a1", Change::Away(0)).unwrap();
        let text = fs::read_to_string(home.0.join(FILE)).unwrap();
        assert!(!text.contains("a1") && text.contains("b1"), "{text}");
    }
    #[test]
    fn no_file_that_cannot_be_read_is_lost_and_no_odd_name_is_kept() {
        let home = Home::new("odd");
        for id in ["", "a\nb", &"x".repeat(NAME + 1)] {
            assert!(set_in(&home.0, CLAUDE, id, Change::Pin(true)).is_err());
        }
        fs::create_dir_all(home.0.join(FILE)).unwrap();
        assert!(set_in(&home.0, CLAUDE, "a1", Change::Pin(true)).is_err());
        assert!(home.0.join(FILE).is_dir())
    }
    #[test]
    fn the_list_stays_small_and_keeps_the_pins() {
        let mut marks = Marks::default();
        marks.change("pinned".into(), Change::Pin(true));
        for i in 0..MOST as i64 {
            marks.change(format!("s{i}"), Change::Away(i + 1))
        }
        assert_eq!(marks.0.len(), MOST);
        assert!(marks.0.contains_key("pinned") && !marks.0.contains_key("s0"))
    }
}
