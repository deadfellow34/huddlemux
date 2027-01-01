//! How things stand on a computer, for its settings page and for a window elsewhere.
use super::{
    Places, Policy,
    place::Look,
    policy::{MOST, gone_after},
    safe::Safe,
    settings::{self, Source},
    sweep::{Done, due},
};
use crate::json::Value;
use std::collections::HashSet;

/// Chats that go within so many days are told.
const SOON: u32 = 7;
/// No computer has so much. A number like that from elsewhere is a mistake or a trick.
const LARGE: u64 = 1 << 60;
const UNSURE: &str =
    "Hangi sohbetlerin açık veya sabitlenmiş olduğu okunamadı. Birazdan yeniden dene.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Busy {
    pub done: usize,
    pub all: usize,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The days that Claude Code goes by, and who has said so.
    pub days: u32,
    pub source: Source,
    /// Its settings cannot be read, so it deletes nothing.
    pub broken: bool,
    /// Its folder: None while it is being counted.
    pub folder: Option<(u64, usize)>,
    /// So many chats go in the next days.
    pub soon: usize,
    pub limit: u64,
    pub archive: bool,
    /// Days that wait until all is packed, 0 for those of Claude Code.
    pub wish: Option<u32>,
    /// The chats that are only in the archive, and those that were packed and still are in
    /// their place. The room of both there, and what they take unpacked.
    pub packed: usize,
    pub early: usize,
    pub room: u64,
    pub raw: u64,
    pub busy: Option<Busy>,
    /// Why it did not work the last time.
    pub failure: String,
    pub last: Option<Done>,
}
impl State {
    pub(super) fn new(places: &Places, look: Option<&Look>) -> Self {
        let (period, policy) = (places.period(), Policy::read(places));
        let vault = places.vault();
        let live: HashSet<_> = look.iter().flat_map(|l| &l.chats).map(|c| &c.id).collect();
        let cards = vault
            .list()
            .into_iter()
            .filter_map(|(id, _)| vault.card(&id));
        // One that is packed before its time still is where it was.
        let (mut packed, mut early, mut room, mut raw) = (0, 0, 0, 0);
        for card in cards {
            match live.contains(&card.id) {
                true => early += 1,
                false => packed += 1,
            }
            room += card.packed;
            raw += card.bytes
        }
        let soon = |look: &Look| {
            let days = period.ends()?;
            Some(gone_after(look, days, SOON).0)
        };
        Self {
            days: period.days,
            source: period.source,
            broken: period.broken,
            folder: look.map(|look| (look.bytes, look.chats.len())),
            soon: look.and_then(soon).unwrap_or(0),
            limit: policy.limit,
            archive: policy.archive,
            wish: policy.wish,
            packed,
            early,
            room,
            raw,
            busy: None,
            failure: String::new(),
            last: policy.last,
        }
    }
    /// The days after which a chat goes. None when none does.
    pub fn ends(&self) -> Option<u32> {
        (self.days <= settings::MOST && !self.broken).then_some(self.days)
    }
    pub fn encode(&self) -> String {
        let source = match self.source {
            Source::Usual => "usual",
            Source::User => "user",
            Source::Managed => "managed",
        };
        let none = || "null".to_owned();
        let (bytes, chats) = self.folder.map_or((none(), none()), |(bytes, chats)| {
            (bytes.to_string(), chats.to_string())
        });
        let busy = self
            .busy
            .map_or_else(none, |b| format!("[{},{}]", b.done, b.all));
        let last = self.last.as_ref().map_or_else(none, Done::encode);
        let wish = self.wish.map_or_else(none, |n| n.to_string());
        format!(
            r#"{{"days":{},"source":"{source}","broken":{},"bytes":{bytes},"chats":{chats},"soon":{},"limit":{},"archive":{},"wish":{wish},"packed":{},"early":{},"room":{},"raw":{},"busy":{busy},"failure":{},"last":{last}}}"#,
            self.days,
            self.broken,
            self.soon,
            self.limit,
            self.archive,
            self.packed,
            self.early,
            self.room,
            self.raw,
            crate::json::quote(&self.failure),
        )
    }
    /// What another computer has told. None where it makes no sense.
    pub fn parse(v: &Value<'_>) -> Option<Self> {
        let source = match v["source"].text() {
            "usual" => Source::Usual,
            "user" => Source::User,
            "managed" => Source::Managed,
            _ => return None,
        };
        let busy = v["busy"].items();
        let busy = busy.first().zip(busy.get(1)).and_then(|(done, all)| {
            Some(Busy {
                done: done.number()?,
                all: all.number()?,
            })
        });
        let sane = |v: &Value<'_>| v.number::<u64>().filter(|n| *n < LARGE);
        let some = |key: &str| sane(&v[key]).map(|n| n as usize);
        Some(Self {
            days: v["days"].number().filter(|n| *n > 0)?,
            source,
            broken: v["broken"].yes(),
            folder: sane(&v["bytes"]).zip(some("chats")),
            soon: some("soon")?,
            limit: sane(&v["limit"]).filter(|n| *n <= MOST)?,
            archive: v["archive"].yes(),
            wish: v["wish"].number(),
            packed: some("packed")?,
            early: some("early")?,
            room: sane(&v["room"])?,
            raw: sane(&v["raw"])?,
            busy,
            failure: crate::model::title(v["failure"].text()),
            last: Done::parse(&v["last"]),
        })
    }
}

/// What a choice would cost, before it is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub chats: usize,
    pub bytes: u64,
    /// What the folder holds above the limit even then: the rest of it is not to go.
    pub over: u64,
}
impl Plan {
    /// Chats that Claude Code would delete with these days.
    pub fn days(look: &Look, days: u32) -> Self {
        let (chats, bytes) = match days > settings::MOST {
            true => (0, 0),
            false => gone_after(look, days, 0),
        };
        Self {
            chats,
            bytes,
            over: 0,
        }
    }
    /// Chats that would go with this limit. Nobody may agree to a number that is only so
    /// small because something could not be read.
    pub fn limit(
        places: &Places,
        look: &Look,
        limit: u64,
        keep: &HashSet<String>,
    ) -> Result<Self, String> {
        Self::combined(places, look, limit, keep, None)
    }
    pub(super) fn combined(
        places: &Places,
        look: &Look,
        limit: u64,
        keep: &HashSet<String>,
        days: Option<u32>,
    ) -> Result<Self, String> {
        let safe = Safe::new(places, keep);
        if safe.blind {
            return Err(UNSURE.into());
        }
        let mut all = due(look, limit, &safe);
        // Claude uses the main log's age. Our size limit skips pins and
        // considers newer side files too, so the two sets can overlap in part.
        if let Some(days) = days.filter(|d| *d <= settings::MOST) {
            let since = super::policy::cutoff(days, 0);
            let chosen: HashSet<_> = all.iter().map(|&c| (&c.project, &c.id)).collect();
            all.extend(
                look.chats
                    .iter()
                    .filter(|c| c.log < since && !chosen.contains(&(&c.project, &c.id))),
            );
        }
        let bytes = all.iter().map(|chat| chat.bytes).sum();
        Ok(Self {
            chats: all.len(),
            bytes,
            over: look.bytes.saturating_sub(bytes).saturating_sub(limit),
        })
    }
    pub fn encode(&self) -> String {
        format!(
            r#"{{"chats":{},"bytes":{},"over":{}}}"#,
            self.chats, self.bytes, self.over
        )
    }
    pub fn parse(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            chats: v["chats"].number::<u32>()? as usize,
            bytes: v["bytes"].number().filter(|n| *n < LARGE)?,
            over: v["over"].number().filter(|n| *n < LARGE)?,
        })
    }
}
/// Bytes in words of everyday.
pub fn amount(bytes: u64) -> String {
    let n = bytes as f64;
    let (n, unit) = match bytes {
        super::GB.. => (n / super::GB as f64, "GB"),
        0x10_0000.. => (n / f64::from(1 << 20), "MB"),
        _ => return format!("{} KB", bytes.div_ceil(1024)),
    };
    match n < 10. && unit == "GB" {
        true => format!("{n:.1} {unit}").replace('.', ","),
        false => format!("{n:.0} {unit}"),
    }
}
