//! What the user has chosen for old chats. The days stand in the settings of Claude Code,
//! the rest in a file of Huddlemux.
use super::{Places, place::Look, run, settings, sweep::Done};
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
        let number = |key: &str| match v[key].exists() {
            true => v[key].number::<u64>().map(Some),
            false => Some(None),
        };
        let days = number("days")?.map(u32::try_from).transpose().ok()?;
        Some(Self {
            days: days.map(|days| Some(days).filter(|n| *n > 0)),
            limit: number("limit")?,
            archive: v["archive"].exists().then(|| v["archive"].yes()),
        })
    }
}

impl Policy {
    /// One that cannot be read is none: then nothing is deleted.
    pub fn read(places: &Places) -> Self {
        let data = fs::read(file(places)).unwrap_or_default();
        let Some(v) = json::parse(&data) else {
            return Self::default();
        };
        Self {
            limit: v["limit"].number().filter(|n| *n <= MOST).unwrap_or(0),
            archive: v["archive"].yes(),
            wish: v["wish"].number().filter(|n| *n <= settings::NEVER),
            swept: v["swept"].number().unwrap_or(0),
            last: Done::parse(&v["last"]),
        }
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
        let failed = |e: io::Error| format!("Ayar kaydedilemedi. {}", super::told(&e));
        let locks = places.own.join("locks");
        system::private(&locks).map_err(failed)?;
        let _lock = system::lock(&locks.join("storage.lock"), true)?;
        let file = file(places);
        match fs::read(&file) {
            Ok(data) => system::keep_damaged(&file, &data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(failed(e)),
        }
        let old = Self::read(places);
        let mut new = old.clone();
        change(&mut new);
        if new != old {
            system::atomic(&file, new.encode().as_bytes()).map_err(failed)?
        }
        Ok(new)
    }
}

/// Does what the user has chosen. Chats that a shorter time would cost are packed first if
/// they are to be kept, and only then Claude Code gets to know of it.
pub fn apply(places: &Places, change: Change, keep: HashSet<String>) -> Result<(), String> {
    if change
        .limit
        .is_some_and(|n| n != 0 && !(GB..=MOST).contains(&n))
    {
        return Err("Boyut sınırı en az 1 GB olmalı.".into());
    }
    let now = places.period();
    if let Some(days) = change.days {
        if days.is_some_and(|n| n > settings::MOST && n != settings::NEVER) {
            return Err("Gün sayısı 1 ile 3650 arasında olmalı.".into());
        }
        if now.source == settings::Source::Managed {
            return Err(settings::MANAGED.into());
        }
    }
    let archive = change
        .archive
        .unwrap_or_else(|| Policy::read(places).archive);
    let shorter = |days: Option<u32>| {
        let new = days.unwrap_or(settings::USUAL);
        now.ends().is_none_or(|old| new < old) && new <= settings::MOST
    };
    let waits = change.days.filter(|days| archive && shorter(*days));
    // Broken settings are told now, not when all is packed.
    if waits.is_some() && now.broken {
        return Err(settings::BROKEN.into());
    }
    if let Some(days) = change.days.filter(|_| waits.is_none()) {
        settings::write(&places.claude, &places.managed, days)?
    }
    Policy::change(places, |policy| {
        policy.limit = change.limit.unwrap_or(policy.limit);
        policy.archive = archive;
        if change.days.is_some() {
            policy.wish = waits.map(Option::unwrap_or_default)
        }
    })?;
    run::forget(places);
    run::begin(places, keep);
    Ok(())
}
/// How many chats Claude Code would delete with these days, the next time it starts.
pub(super) fn gone_after(look: &Look, days: u32, ahead: u32) -> (usize, u64) {
    let seconds = u64::from(days.saturating_sub(ahead)) * super::DAY;
    let since = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
    let old = look.chats.iter().filter(|chat| chat.log < since);
    old.fold((0, 0), |(n, bytes), chat| (n + 1, bytes + chat.bytes))
}
