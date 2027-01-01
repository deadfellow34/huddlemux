//! What the user has chosen for old chats. The days stand in the settings of Claude Code,
//! the rest in a file of Huddlemux.
use super::{Places, Plan, place::Look, run, settings, sweep::Done};
use crate::{
    json::{self, Value},
    system,
};
use std::{collections::HashSet, fs, io};

/// Which file of Huddlemux that is. Another folder of Claude Code has its own.
pub(crate) fn file(places: &Places) -> std::path::PathBuf {
    let mark = super::mark(&places.claude);
    places.own.join(format!("storage{mark}.json"))
}
/// As the system counts it, and the rest of Huddlemux.
pub const GB: u64 = 1 << 30;
/// A limit above this is a mistake.
pub(super) const MOST: u64 = 100_000 * GB;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Policy {
    /// The bytes that Claude Code's folder may hold, 0 for any number.
    pub limit: u64,
    /// Chats are packed before they go.
    pub archive: bool,
    /// Days that go into Claude Code's settings as soon as all is packed that they concern,
    /// 0 for its own.
    pub wish: Option<u32>,
    /// When it was cleared up last, and how that went.
    pub swept: i64,
    pub last: Option<Done>,
}
/// What the user changes at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// None inside for what Claude Code does by itself, `settings::NEVER` for never.
    pub days: Option<Option<u32>>,
    pub limit: Option<u64>,
    pub archive: Option<bool>,
}
impl Change {
    pub fn encode(&self) -> String {
        let mut parts = Vec::new();
        match self.days {
            Some(Some(days)) => parts.push(format!(r#""days":{days}"#)),
            Some(None) => parts.push(r#""days":0"#.into()),
            None => {}
        }
        parts.extend(self.limit.map(|limit| format!(r#""limit":{limit}"#)));
        parts.extend(self.archive.map(|on| format!(r#""archive":{on}"#)));
        format!("{{{}}}", parts.join(","))
    }
    /// None where something in it cannot be meant.
    pub fn parse(v: &Value<'_>) -> Option<Self> {
        unique(v)?;
        let number = |key: &str| match v[key].exists() {
            true => v[key].number::<u64>().map(Some),
            false => Some(None),
        };
        let days = number("days")?.map(u32::try_from).transpose().ok()?;
        Some(Self {
            days: days.map(|days| Some(days).filter(|n| *n > 0)),
            limit: number("limit")?,
            archive: match v["archive"] {
                Value::Null => None,
                Value::Bool(on) => Some(on),
                _ => return None,
            },
        })
    }
}

fn unique(v: &Value<'_>) -> Option<()> {
    v.unique_object().then_some(())
}

impl Policy {
    /// One that cannot be read is none: then nothing is deleted.
    pub fn read(places: &Places) -> Self {
        fs::read(file(places))
            .ok()
            .and_then(|data| Self::decode(&data))
            .unwrap_or_default()
    }
    fn decode(data: &[u8]) -> Option<Self> {
        let v = json::parse(data)?;
        unique(&v)?;
        let limit = v["limit"]
            .number()
            .filter(|n| *n == 0 || (GB..=MOST).contains(n))?;
        let Value::Bool(archive) = v["archive"] else {
            return None;
        };
        let wish = match v["wish"] {
            Value::Null => None,
            _ => Some(
                v["wish"]
                    .number()
                    .filter(|n| *n <= settings::MOST || *n == settings::NEVER)?,
            ),
        };
        Some(Self {
            limit,
            archive,
            wish,
            swept: v["swept"].number().unwrap_or(0),
            last: Done::parse(&v["last"]),
        })
    }
    fn encode(&self) -> String {
        let last = self.last.as_ref().map_or("null".into(), Done::encode);
        let wish = self.wish.map_or("null".into(), |n| n.to_string());
        format!(
            r#"{{"limit":{},"archive":{},"wish":{wish},"swept":{},"last":{last}}}"#,
            self.limit, self.archive, self.swept
        )
    }
    /// Changes what is kept. Another window may do the same at this moment.
    pub fn change(places: &Places, change: impl FnOnce(&mut Self)) -> Result<Self, String> {
        Self::edit(places, |policy| {
            change(policy);
            Ok(())
        })
    }
    /// Serialize preference changes and the final decision to remove a chat.
    pub(super) fn lock(places: &Places) -> Result<system::Lock, String> {
        let locks = places.own.join("locks");
        system::private(&locks).map_err(|e| format!("Ayar kaydedilemedi. {}", super::told(&e)))?;
        system::lock(&locks.join("storage.lock"), true)
    }
    /// All writes to Claude's day setting and our pending choice share this lock.
    pub(super) fn edit(
        places: &Places,
        change: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<Self, String> {
        let failed = |e: io::Error| format!("Ayar kaydedilemedi. {}", super::told(&e));
        let _lock = Self::lock(places)?;
        let file = file(places);
        let old = match fs::read(&file) {
            Ok(data) => match Self::decode(&data) {
                Some(policy) => policy,
                None => {
                    // Preserve syntactically valid but unsafe settings too.
                    let backup =
                        file.with_extension(format!("damaged-{}", super::vault::fresh("policy")));
                    fs::copy(&file, backup).map_err(failed)?;
                    Self::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(failed(e)),
        };
        let mut new = old.clone();
        change(&mut new)?;
        if new != old {
            system::atomic(&file, new.encode().as_bytes()).map_err(failed)?
        }
        Ok(new)
    }
}

/// Does what the user has chosen. Chats that a shorter time would cost are packed first if
/// they are to be kept, and only then Claude Code gets to know of it.
pub fn apply(places: &Places, change: Change, keep: HashSet<String>) -> Result<(), String> {
    apply_checked(places, change, keep, None)
}

/// A confirmation cannot authorize a later, larger cleanup. Recheck inside
/// the same lock as the write so another preference change cannot slip in.
pub fn apply_checked(
    places: &Places,
    change: Change,
    keep: HashSet<String>,
    preview: Option<Plan>,
) -> Result<(), String> {
    if change
        .limit
        .is_some_and(|n| n != 0 && !(GB..=MOST).contains(&n))
    {
        return Err("Boyut sınırı en az 1 GB olmalı.".into());
    }
    if change
        .days
        .flatten()
        .is_some_and(|n| n > settings::MOST && n != settings::NEVER)
    {
        return Err("Gün sayısı 1 ile 3650 arasında olmalı.".into());
    }
    Policy::edit(places, |policy| {
        if let Some(seen) = preview {
            let live = super::plan(places, change, &keep)?;
            if live.chats > seen.chats || live.bytes > seen.bytes {
                return Err("Bu seçim sohbet siler, önce onaylaman gerekiyor.".into());
            }
        }
        policy.limit = change.limit.unwrap_or(policy.limit);
        policy.archive = change.archive.unwrap_or(policy.archive);
        let Some(days) = change.days else {
            return Ok(());
        };
        let now = places.period();
        if now.source == settings::Source::Managed {
            return Err(settings::MANAGED.into());
        }
        let new = days.unwrap_or(settings::USUAL);
        let shorter = now.ends().is_none_or(|old| new < old) && new <= settings::MOST;
        if policy.archive && shorter {
            if now.broken {
                return Err(settings::BROKEN.into());
            }
            policy.wish = Some(days.unwrap_or_default())
        } else {
            settings::write(&places.claude, &places.managed, days)?;
            policy.wish = None
        }
        Ok(())
    })?;
    run::forget(places);
    run::begin(places, keep);
    Ok(())
}
pub(super) fn cutoff(days: u32, ahead: u32) -> std::time::SystemTime {
    let seconds = u64::from(days.saturating_sub(ahead)) * super::DAY;
    std::time::SystemTime::now() - std::time::Duration::from_secs(seconds)
}
/// How many chats Claude Code would delete with these days, the next time it starts.
pub(super) fn gone_after(look: &Look, days: u32, ahead: u32) -> (usize, u64) {
    let since = cutoff(days, ahead);
    let old = look.chats.iter().filter(|chat| chat.log < since);
    old.fold((0, 0), |(n, bytes), chat| (n + 1, bytes + chat.bytes))
}
