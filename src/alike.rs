//! Settings that stay the same on the computers of one user. Their windows meet at a
//! computer that both reach over SSH, and that one keeps a small file. It does not know
//! what the settings mean. Every one of them has a number that grows with each change, so
//! nobody writes over what they have not seen. The time only decides between two changes
//! that did not know of each other. It is the time of this computer, because the clocks of
//! the others may differ: they tell how long ago a change was made.
use crate::{
    json::{self, Value, quote},
    remote::random_code,
    system::{self, Lock},
    time,
};
use std::{collections::BTreeMap, fs, io, path::Path, thread, time::Duration};
#[cfg(test)]
mod tests;

/// The abilities of this module, as a computer tells them to a window.
pub const FEATURE: &str = "settings-sync-v1";
/// The most bytes that one setting may take.
pub const LARGE: usize = 32 * 1024;
const FILE: &str = "shared-settings.json";
const LOCK: &str = "shared-settings.lock";
const VERSION: u32 = 1;
pub const NAME: usize = 200;
pub const MANY: usize = 4000;
/// The whole file, and what goes into one answer.
const ROOM: usize = 4 * 1024 * 1024;
const PAGE: usize = 1024 * 1024;
const YEAR: i64 = 365 * 86_400;
/// How often the file is tried while another connection has it, and the pause between.
const TRIES: u32 = 200;
const PAUSE: Duration = Duration::from_millis(10);

const BAD: &str = "Ayarlar için gelen istek geçersiz.";
const FULL: &str = "Eşitlenen ayarlar için ayrılan yer doldu.";
const HELD: &str = "Ayarları şu an başka bir bilgisayar yazıyor. Birazdan yeniden denenecek.";
const ODD: &str = "Eşitlenen ayarların dosyası kullanılamıyor.";
const NEWER: &str = "Eşitlenen ayarlar daha yeni bir Huddlemux’a ait. Önce Huddlemux’u güncelle.";

/// What this version does not know stays as it is.
type Rest = Vec<(String, String)>;
struct Item {
    /// The number of the change that made it so.
    n: u64,
    /// When that was, by the clock of this computer.
    at: i64,
    /// As JSON. "null" is one that was taken away.
    value: String,
    rest: Rest,
}
#[derive(Default)]
struct Shared {
    /// Another file has another one, so that nobody takes its numbers for those they know.
    id: String,
    rev: u64,
    items: BTreeMap<String, Item>,
    rest: Rest,
    broken: bool,
}
/// What a window has changed.
struct Change<'a> {
    key: &'a str,
    /// The number of the change that it has seen last.
    base: u64,
    at: i64,
    value: String,
}

fn rest(v: &Value<'_>, known: &[&str]) -> Rest {
    let Value::Object(all) = v else {
        return Rest::new();
    };
    let new = all.iter().filter(|(key, _)| !known.contains(&key.as_ref()));
    new.map(|(key, v)| (key.to_string(), v.encode())).collect()
}
fn more(rest: &Rest) -> String {
    let all = rest.iter().map(|(key, v)| format!(",{}:{v}", quote(key)));
    all.collect()
}
/// A name as this window or a later one gives it: "desktop/font".
fn name(key: &str) -> bool {
    let (kind, own) = key.split_once('/').unwrap_or_default();
    let plain = |c: char| c.is_ascii_lowercase() || c == '-';
    !kind.is_empty()
        && kind.chars().all(plain)
        && !own.is_empty()
        && key.len() <= NAME
        && !key.chars().any(char::is_control)
}

impl Item {
    fn read(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            n: v["n"].number()?,
            at: v["at"].number()?,
            value: v["v"].encode(),
            rest: rest(v, &["n", "at", "v"]),
        })
    }
    fn write(&self) -> String {
        let (n, at, value, more) = (self.n, self.at, &self.value, more(&self.rest));
        format!(r#"{{"n":{n},"at":{at},"v":{value}{more}}}"#)
    }
    fn gone(&self) -> bool {
        self.value == "null"
    }
}
impl Shared {
    fn parse(data: &[u8]) -> Result<Self, String> {
        let broken = || Self {
            broken: true,
            ..Self::default()
        };
        let Some(v) = json::parse(data) else {
            return Ok(broken());
        };
        if v["v"].number::<u32>().is_some_and(|n| n > VERSION) {
            return Err(NEWER.into());
        }
        let (Value::Object(all), Some(rev)) = (&v["items"], v["rev"].number()) else {
            return Ok(broken());
        };
        let items = all.iter().filter(|(key, _)| name(key));
        let items = items.filter_map(|(key, v)| Some((key.to_string(), Item::read(v)?)));
        let items: BTreeMap<_, _> = items.filter(|(_, item)| item.n <= rev).collect();
        let id = v["id"].text().to_owned();
        if id.is_empty() {
            return Ok(broken());
        }
        Ok(Self {
            id,
            rev,
            items,
            rest: rest(&v, &["v", "id", "rev", "items"]),
            broken: false,
        })
    }
    fn read(home: &Path) -> Result<Self, String> {
        let file = home.join(FILE);
        match fs::symlink_metadata(&file) {
            // A link could lead to a file of somebody else.
            Ok(meta) if !meta.is_file() || meta.len() > ROOM as u64 => Err(ODD.into()),
            Ok(_) => Self::parse(&fs::read(&file).map_err(|_| ODD)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(ODD.into()),
        }
    }
    fn encode(&self) -> String {
        let items = self.items.iter();
        let items = items.map(|(key, item)| format!("{}:{}", quote(key), item.write()));
        format!(
            r#"{{"v":{VERSION},"id":{},"rev":{},"items":{{{}}}{}}}"#,
            quote(&self.id),
            self.rev,
            items.collect::<Vec<_>>().join(","),
            more(&self.rest)
        )
    }
    fn write(&self, home: &Path) -> Result<(), String> {
        let text = self.encode();
        // What nobody could read again is not written either.
        if text.len() > ROOM || self.items.len() > MANY || json::parse(text.as_bytes()).is_none() {
            return Err(FULL.into());
        }
        let file = home.join(FILE);
        if self.broken {
            let old = fs::read(&file).map_err(|_| ODD)?;
            system::keep_damaged(&file, &old)?;
            // That leaves alone what is JSON, even if it is no such file.
            if json::parse(&old).is_some() {
                let beside = file.with_extension(format!("damaged-{}", time::now()));
                fs::copy(&file, beside).map_err(|_| ODD)?;
            }
        }
        let done = system::atomic(&file, text.as_bytes());
        done.map_err(|_| "Eşitlenen ayarlar oraya yazılamadı.".into())
    }
    /// Whether the change counts.
    fn take(&mut self, new: Change<'_>) -> bool {
        let next = self.rev + 1;
        match self.items.get_mut(new.key) {
            Some(old) if old.value == new.value => return false,
            // Somebody else has changed it meanwhile, and later.
            Some(old) if old.n != new.base && new.at <= old.at => return false,
            Some(old) => (old.n, old.at, old.value) = (next, new.at, new.value),
            None if new.value == "null" => return false,
            None => {
                let item = Item {
                    n: next,
                    at: new.at,
                    value: new.value,
                    rest: Rest::new(),
                };
                self.items.insert(new.key.into(), item);
            }
        }
        self.rev = next;
        true
    }
    /// Everything after the change with this number, the oldest first.
    fn told(&self, since: u64) -> String {
        let mut all: Vec<_> = self.items.iter().filter(|(_, i)| i.n > since).collect();
        all.sort_by_key(|(_, item)| item.n);
        let (mut said, mut room) = (Vec::new(), PAGE);
        for (key, item) in &all {
            let one = format!(
                r#"{{"key":{},"n":{},"v":{}}}"#,
                quote(key),
                item.n,
                item.value
            );
            if one.len() > room {
                break;
            }
            room -= one.len();
            said.push(one)
        }
        format!(
            r#"{{"id":{},"rev":{},"more":{},"items":[{}]}}"#,
            quote(&self.id),
            self.rev,
            said.len() < all.len(),
            said.join(",")
        )
    }
}

fn changes<'a>(v: &'a Value<'_>, now: i64) -> Result<Vec<Change<'a>>, String> {
    let read = |v: &'a Value<'_>| {
        let key = v["key"].text();
        let age = v["age"].number::<i64>().filter(|age| *age >= 0)?;
        let value = v["v"].encode();
        (name(key) && value.len() <= LARGE).then_some(Change {
            key,
            base: v["base"].number()?,
            at: now - age.min(10 * YEAR),
            value,
        })
    };
    let all = v["items"].items();
    let good: Option<Vec<_>> = all.iter().map(read).collect();
    good.filter(|all| all.len() <= MANY)
        .ok_or_else(|| BAD.into())
}
/// Keeps other programs from a file for a moment. None: somebody has it all the time.
pub(crate) fn hold(home: &Path, name: &str) -> Option<Lock> {
    let locks = home.join("locks");
    system::private(&locks).ok()?;
    for _ in 0..TRIES {
        if let Ok(lock) = system::lock(&locks.join(name), false) {
            return Some(lock);
        }
        thread::sleep(PAUSE)
    }
    None
}
/// The answer to a window, out of the file in this folder.
pub fn answer_in(home: &Path, now: i64, v: &Value<'_>) -> Result<String, String> {
    let since = |shared: &Shared| match shared.id == v["doc"].text() {
        true => v["since"].number().unwrap_or(0),
        false => 0,
    };
    match v["action"].text() {
        "look" => {
            let shared = Shared::read(home)?;
            Ok(shared.told(since(&shared)))
        }
        "put" => {
            let all = changes(v, now)?;
            let _lock = hold(home, LOCK).ok_or(HELD)?;
            let mut shared = Shared::read(home)?;
            // Whoever knows another file has to look at this one first.
            if shared.id != v["doc"].text() {
                return Ok(shared.told(0));
            }
            let mut any = false;
            for one in all {
                any |= shared.take(one)
            }
            if any {
                if shared.id.is_empty() {
                    shared.id = random_code()?
                }
                // Everybody has heard of it by now.
                shared
                    .items
                    .retain(|_, item| !item.gone() || now - item.at < YEAR);
                shared.write(home)?
            }
            Ok(shared.told(since(&shared)))
        }
        _ => Err(BAD.into()),
    }
}
/// The answer to a window over SSH.
pub(crate) fn answer(v: &Value<'_>) -> Result<String, String> {
    answer_in(&system::own()?, time::now(), v)
}
