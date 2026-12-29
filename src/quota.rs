//! Quota snapshots are independent of token accounting.
use crate::{
    accounts::{self, Account},
    allowance::Card,
    json::{self, Value},
    model::Provider,
    time,
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::PathBuf,
};

#[derive(Clone, Debug)]
pub struct Quota {
    pub(crate) account: Option<u64>,
    pub at: i64,
    pub(crate) windows: Vec<Window>,
}
#[derive(Clone, Debug)]
pub(crate) struct Window {
    pub measured: i64,
    pub minutes: u64,
    pub used: f64,
    pub reset: i64,
}

impl Quota {
    fn read(v: &Value<'_>, at: i64, claude: bool) -> Option<Self> {
        let (fields, pct) = if claude {
            (
                [("five_hour", 300), ("seven_day", 10080)],
                "used_percentage",
            )
        } else {
            if !matches!(v["limit_id"].text(), "" | "codex") {
                return None;
            }
            ([("primary", 0), ("secondary", 0)], "used_percent")
        };
        let mut windows = Vec::new();
        for (key, default) in fields {
            let w = &v[key];
            let Some(used) = w[pct].number::<f64>() else {
                continue;
            };
            if !(0.0..=100.0).contains(&used) {
                continue;
            }
            windows.push(Window {
                measured: w["measured"]
                    .number::<i64>()
                    .filter(|n| *n > 0 && *n <= at)
                    .unwrap_or(at),
                minutes: w["window_minutes"].number().unwrap_or(default),
                reset: w["resets_at"].number().unwrap_or(0),
                used,
            });
        }
        (!windows.is_empty()).then_some(Self {
            at,
            windows,
            account: crate::allowance::account(v),
        })
    }

    pub fn codex(v: &Value<'_>, at: i64) -> Option<Self> {
        Self::read(v, at, false)
    }
    /// The newest one has the greatest. A time that has not come yet counts least.
    pub fn rank(&self) -> (bool, i64) {
        (!time::to_come(self.at), self.at)
    }
    /// What an assistant answered, in the form that its logs have.
    pub fn told(cards: &[Card]) -> Option<Self> {
        let card = cards.iter().find(|card| card.group.is_empty())?;
        let every = card.windows.iter().filter(|w| w.scope.is_empty());
        let windows: Vec<_> = every
            .filter_map(|w| {
                Some(Window {
                    measured: w.measured.unwrap_or(card.at),
                    minutes: w.minutes,
                    used: 100. - w.remaining?,
                    reset: w.reset.unwrap_or(0),
                })
            })
            .collect();
        (!windows.is_empty()).then_some(Self {
            account: card.account,
            at: card.at,
            windows,
        })
    }

    /// The newer one of what was logged and what the assistant answered. An answer without a
    /// quota counts as well: the numbers before it belong to another sign-in.
    pub fn newest(logged: Option<&Self>, answer: &[Card]) -> Option<Self> {
        let told = Self::told(answer);
        let newest = logged.into_iter().chain(&told).max_by_key(|q| q.rank());
        let empty = answer.iter().all(|card| card.windows.is_empty());
        let since = answer.iter().map(|card| card.at).max().filter(|_| empty);
        newest
            .filter(|q| since.is_none_or(|at| q.rank() > (true, at)))
            .cloned()
    }

    pub fn window(&self, minutes: u64, now: i64) -> Option<(f64, i64)> {
        self.windows
            .iter()
            .find(|w| w.minutes == minutes && (w.reset == 0 || w.reset > now))
            .map(|w| (w.used, w.reset))
    }
    pub fn live(v: &Value<'_>) -> Option<Self> {
        if !matches!(v["limitId"].text(), "" | "codex") {
            return None;
        }
        let mut windows = Vec::new();
        for name in ["primary", "secondary"] {
            let w = &v[name];
            if let Some(used) = w["usedPercent"].number::<f64>()
                && (0.0..=100.0).contains(&used)
            {
                windows.push(Window {
                    measured: time::now(),
                    used,
                    minutes: w["windowDurationMins"].number().unwrap_or(0),
                    reset: w["resetsAt"].number().unwrap_or(0),
                });
            }
        }
        (!windows.is_empty()).then(|| Self {
            account: crate::allowance::account(v),
            at: time::now(),
            windows,
        })
    }
    pub fn summary(&self, now: i64) -> String {
        let mut parts = Vec::new();
        for w in &self.windows {
            let label = match w.minutes {
                0 => "kota".into(),
                m if m % 1440 == 0 => format!("{}g", m / 1440),
                m if m % 60 == 0 => format!("{}sa", m / 60),
                m => format!("{m}dk"),
            };
            let item = if w.reset > 0 && w.reset <= now {
                format!("{label} süre doldu")
            } else {
                let mut out = format!("{label} %{:.1} kullanıldı", w.used);
                if w.reset > 0 {
                    out.push_str(&format!(" ↻ {}", time::duration(w.reset - now)));
                }
                out
            };
            parts.push(item);
        }
        format!(
            "{} · kayıt {}",
            parts.join("  /  "),
            time::age(now - self.at)
        )
    }
}

/// Each account has its own numbers.
fn cache_file(account: Account) -> Option<PathBuf> {
    let name = match account.usual() {
        true => "claude-limits.json".into(),
        false => format!("claude-limits-{account}.json"),
    };
    Some(crate::system::cache_dir()?.join(name))
}

/// The account is gone, and nothing asks for its numbers any more.
pub(crate) fn forget(account: Account) {
    if let Some(file) = cache_file(account).filter(|_| !account.usual()) {
        let _ = fs::remove_file(file);
    }
}
pub fn load_claude(homes: Vec<(Account, PathBuf)>) -> HashMap<Account, Quota> {
    let known = homes.into_iter();
    known
        .filter_map(|(account, _)| Some((account, load(account)?)))
        .collect()
}
fn load(account: Account) -> Option<Quota> {
    let file = fs::File::open(cache_file(account)?).ok()?;
    let mut data = Vec::new();
    file.take(4096).read_to_end(&mut data).ok()?;
    let v = json::parse(&data)?;
    let mut q = Quota::read(&v, v["at"].number()?, true)?;
    q.account = v["account"].number();
    Some(q)
}

// A partial statusLine sample may only inherit another period within the
// same identified session. Neither the session id nor account text is kept.
fn save_claude(q: &mut Quota, v: &Value<'_>) -> io::Result<()> {
    // Claude Code runs this, in the account that it works for.
    let account = accounts::inherited(Provider::Claude);
    let path = cache_file(account).ok_or_else(|| io::Error::other("Önbellek dizini bulunamadı"))?;
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::other("Önbellek klasörü gerekli."))?;
    crate::system::private(folder)?;
    let _lock =
        crate::system::lock(&path.with_extension("lock"), true).map_err(io::Error::other)?;
    let session = v["session_id"].text();
    let mut data = format!(r#"{{"at":{}"#, q.at);
    if let Some(owner) = crate::allowance::account(v) {
        data.push_str(&format!(r#","account":{owner}"#))
    }
    if crate::model::safe_id(session)
        && let Some(owner) = crate::allowance::account(v)
    {
        let scope = crate::cache::hash((session, owner));
        data.push_str(&format!(r#","scope":{scope}"#));
        let mut buf = Vec::new();
        if let Ok(file) = fs::File::open(&path)
            && file.take(4096).read_to_end(&mut buf).is_ok()
            && let Some(old) = json::parse(&buf)
            && old["scope"].number::<u64>() == Some(scope)
            && let Some(prev) = old["at"]
                .number()
                .and_then(|at| Quota::read(&old, at, true))
            && prev.at <= q.at
        {
            for w in prev.windows {
                let field = if w.minutes == 300 {
                    "five_hour"
                } else {
                    "seven_day"
                };
                if !v["rate_limits"][field].exists()
                    && (w.reset > q.at || (w.reset == 0 && q.at.saturating_sub(w.measured) <= 3600))
                    && !q.windows.iter().any(|row| row.minutes == w.minutes)
                {
                    q.windows.push(w)
                }
            }
        }
    }
    for w in &q.windows {
        let key = if w.minutes == 300 {
            "five_hour"
        } else {
            "seven_day"
        };
        data.push_str(&format!(
            r#","{key}":{{"used_percentage":{},"resets_at":{},"measured":{}}}"#,
            w.used, w.reset, w.measured
        ));
    }
    data.push('}');
    crate::cache::atomic(&path, data.as_bytes())
}

/// Optional Claude Code statusLine receiver. Only numbers are saved, never the payload.
pub fn status(pass: bool, mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let mut data = Vec::new();

    const LIMIT: u64 = 4 * 1024 * 1024;
    input.by_ref().take(LIMIT).read_to_end(&mut data)?;
    if pass {
        output.write_all(&data)?;
        if data.len() as u64 == LIMIT {
            io::copy(&mut input, &mut output)?;
            return Ok(());
        }
    }
    let v = json::parse(&data)
        .ok_or_else(|| io::Error::other("Claude statusLine JSON verisi bekleniyor"))?;
    let now = time::now();
    if let Some(mut q) = Quota::read(&v["rate_limits"], now, true) {
        save_claude(&mut q, &v)?;
        if !pass {
            writeln!(output, "Claude · {}", q.summary(now))?;
        }
    } else if !pass {
        writeln!(output, "Claude · Kota verisi yok")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_sign_in_without_a_quota_takes_the_old_numbers_away() {
        let v = json::parse(br#"{"five_hour":{"used_percentage":40}}"#).unwrap();
        let logged = Quota::read(&v, 50, true);
        let used =
            |answer: &[Card]| Quota::newest(logged.as_ref(), answer).map(|q| q.windows[0].used);
        assert_eq!(used(&[]), Some(40.));
        let empty = |at| Card::cleared((Provider::Claude, Account::USUAL), at);
        assert_eq!(used(&[empty(60)]), None);
        // The account after it has a quota again, and told it to the statusLine.
        assert_eq!(used(&[empty(49)]), Some(40.));
        let mut told = empty(60);
        let row = crate::allowance::Window::used(300, 7., None);
        told.windows.extend(row);
        assert_eq!(used(&[told]), Some(7.));
    }
    #[test]
    fn expired_windows_never_show_old_percent() {
        let v=json::parse(br#"{"primary":{"used_percent":93.0,"window_minutes":300,"resets_at":101},"secondary":{"used_percent":25.5,"window_minutes":10080,"resets_at":9999}}"#).unwrap();
        let q = Quota::codex(&v, 90).unwrap();
        let s = q.summary(102);
        assert!(s.contains("süre doldu") && s.contains("7g %25.5") && !s.contains("93"));
    }
}
