//! Subscription allowances. Historical tokens never contribute to remaining entitlement.
use crate::{
    accounts::{Account, Shelf},
    agents::public,
    connection::{Connection, Profile},
    index::Index,
    json::{self, Value, quote},
    model::Provider,
    quota::Quota,
    time,
};
use std::path::Path;

pub mod kept;

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub minutes: u64,
    pub scope: String,
    pub source: String,
    pub measured: Option<i64>,
    pub period: String,
    pub remaining: Option<f64>,
    pub units: Option<u64>,
    pub reset: Option<i64>,
}
fn percentage(n: f64) -> Option<f64> {
    (0.0..=100.).contains(&n).then_some(n)
}
/// How much is used up. An assistant that lets its last answer end goes a little beyond the
/// whole. Nothing is left then, and that must not look like no quota at all.
pub(crate) fn spent(n: f64) -> Option<f64> {
    (0.0..=200.).contains(&n).then(|| n.min(100.))
}
pub(crate) fn reset(v: &Value<'_>) -> Option<i64> {
    v.number::<i64>()
        .or_else(|| time::parse(v.text()))
        .filter(|t| (1..=253402300799).contains(t))
}
pub fn period(minutes: u64) -> String {
    match minutes {
        0 => "Süre bildirilmedi".into(),
        10080 => "Haftalık".into(),
        300 => "5 saatlik".into(),
        m if m % 1440 == 0 => format!("{} gün", m / 1440),
        m if m % 60 == 0 => format!("{} saat", m / 60),
        m => format!("{m} dk"),
    }
}
impl Window {
    pub(crate) fn used(minutes: u64, n: f64, reset: Option<i64>) -> Option<Self> {
        Some(Self {
            measured: None,
            period: period(minutes),
            minutes,
            scope: String::new(),
            source: String::new(),
            remaining: Some(100. - spent(n)?),
            units: None,
            reset,
        })
    }
    pub fn stale(&self, at: i64, now: i64) -> bool {
        self.measured.unwrap_or(at) <= 0
            || self.measured.unwrap_or(at) > now + 60
            || self.reset.is_some_and(|r| r <= now)
            || self.reset.is_none() && now.saturating_sub(self.measured.unwrap_or(at)) > 3600
    }
    pub fn status(&self, at: i64, now: i64) -> String {
        if self.stale(at, now) {
            return "Yeni veri bekleniyor".into();
        }
        if let Some(n) = self.units {
            return format!("{n} kaldı");
        }
        self.remaining.map_or_else(
            || "Kota verisi yok".into(),
            |n| {
                format!(
                    "%{} kaldı{}",
                    pct(n),
                    if n <= 10. { " · Düşük" } else { "" }
                )
            },
        )
    }
    pub fn info(&self, at: i64, now: i64) -> String {
        let mut parts = vec![];
        if let Some(n) = self.remaining
            && !self.stale(at, now)
        {
            parts.push(format!("%{} kullanıldı", pct(100. - n)))
        }
        if let Some(t) = self.reset {
            if t > now {
                parts.push(format!("{} sonra", time::duration(t - now)))
            }
            parts.push(date(t))
        } else {
            parts.push("Yenilenme bildirilmedi".into())
        }
        if !self.source.is_empty() {
            parts.push(self.source.clone())
        }
        if let Some(measured) = self.measured.filter(|t| *t != at) {
            parts.push(date(measured))
        }
        parts.join(" · ")
    }
}
pub fn pct(n: f64) -> String {
    format!("{n:.1}").trim_end_matches(".0").replace(".", ",")
}
/// "21.12.2026 10:40 UTC+03:00" on the clock of this computer.
pub fn date(at: i64) -> String {
    if !time::plausible(at) {
        return "—".into();
    }
    let (y, m, d) = time::civil(time::day(at));
    let ahead = time::ahead(at);
    let sign = if ahead < 0 { '-' } else { '+' };
    let minutes = ahead.abs() / 60;
    format!(
        "{d:02}.{m:02}.{y} {} UTC{sign}{:02}:{:02}",
        time::clock(at),
        minutes / 60,
        minutes % 60
    )
}
#[derive(Debug, Clone)]
pub struct Card {
    pub(crate) account: Option<u64>,
    /// The account of this computer that it is of, and its name where there are several.
    pub whose: Account,
    pub who: String,
    pub(crate) complete: bool,
    pub models: Vec<String>,
    pub provider: Provider,
    pub group: String,
    pub source: String,
    pub at: i64,
    pub plan: String,
    pub windows: Vec<Window>,
    pub note: String,
}
/// Whose quota it is: an assistant, and one of its accounts.
pub type Owner = (Provider, Account);
impl Card {
    pub fn owner(&self) -> Owner {
        (self.provider, self.whose)
    }
    /// Whether this is the quota that a model uses up. agy names its groups after the makers
    /// of their models and lists no models: `claude-opus-5-5` is one of "Claude and GPT
    /// models".
    pub fn covers(&self, model: &str) -> bool {
        let same = |name: &str| !model.is_empty() && model.eq_ignore_ascii_case(name);
        let maker = model.split(['-', ' ']).next().unwrap_or_default();
        let makers = || {
            let mut words = self.group.split(' ');
            words.any(|word| !maker.is_empty() && word.eq_ignore_ascii_case(maker))
        };
        same(&self.group)
            || self.models.iter().any(|m| same(m))
            || self.provider == Provider::Acp(Profile::Antigravity) && makers()
    }
    pub(crate) fn new(provider: Provider, source: &str, at: i64) -> Self {
        Self {
            account: None,
            whose: Account::USUAL,
            who: String::new(),
            complete: false,
            models: vec![],
            provider,
            source: source.into(),
            at,
            group: String::new(),
            plan: String::new(),
            note: String::new(),
            windows: vec![],
        }
    }
    pub(crate) fn cleared((provider, whose): Owner, at: i64) -> Self {
        let mut c = Self::new(provider, "Tam rapor", at);
        c.whose = whose;
        c.complete = true;
        c
    }
    /// The clock was wrong when it was told, so nobody can say how old it is.
    fn ahead(&self) -> bool {
        time::to_come(self.at)
    }
    pub fn title(&self) -> String {
        let name = match self.provider {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Acp(p) => p.label(),
        };
        [name, &self.who, &self.group, &self.plan]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub fn encode(&self) -> String {
        let rows = self
            .windows
            .iter()
            .map(|w| {
                format!(
                    r#"{{"minutes":{},"scope":{},"source":{},"measured":{},"period":{},"remaining":{},"units":{},"reset":{}}}"#,
                    w.minutes,quote(&w.scope),quote(&w.source),w.measured.unwrap_or(self.at),
                    quote(&w.period),
                    w.remaining.map_or("null".into(), |x| x.to_string()),
                    w.units.map_or("null".into(), |x| x.to_string()),
                    w.reset.unwrap_or(0)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        // Whoever has only one account hears nothing of it, and neither does an older window.
        let whose = match self.whose.usual() && self.who.is_empty() {
            true => String::new(),
            false => format!(r#""whose":"{}","who":{},"#, self.whose, quote(&self.who)),
        };
        format!(
            r#"{{{whose}"complete":{},"models":[{}],"provider":{},"group":{},"source":{},"at":{},"plan":{},"note":{},"windows":[{rows}]}}"#,
            self.complete,
            self.models
                .iter()
                .map(|m| quote(m))
                .collect::<Vec<_>>()
                .join(","),
            quote(self.provider.bin()),
            quote(&self.group),
            quote(&self.source),
            self.at,
            quote(&self.plan),
            quote(&self.note)
        )
    }
    pub fn decode(v: &Value<'_>) -> Option<Self> {
        let mut c = Self::new(
            Provider::parse(v["provider"].text()).ok()?,
            &public(v["source"].text()),
            v["at"].number()?,
        );
        // One of an account that cannot be told apart would stand for another one.
        c.whose = Account::parse(v["whose"].text())?;
        c.who = public(v["who"].text());
        c.complete = v["complete"].yes();
        c.models = v["models"]
            .items()
            .iter()
            .take(64)
            .map(|m| public(m.text()))
            .collect();
        c.group = public(v["group"].text());
        c.plan = public(v["plan"].text());
        c.note = public(v["note"].text());
        for w in v["windows"].items().iter().take(32) {
            c.windows.push(Window {
                minutes: w["minutes"].number().unwrap_or(0),
                scope: public(w["scope"].text()),
                source: public(w["source"].text()),
                measured: w["measured"].number().filter(|t| *t > 0 && *t <= c.at),
                period: public(w["period"].text()),
                remaining: w["remaining"].number().and_then(percentage),
                units: w["units"].number(),
                reset: reset(&w["reset"]),
            })
        }
        Some(c)
    }
}
pub fn codex(v: &Value<'_>, at: i64) -> Vec<Card> {
    let mut out = vec![];
    let mut add = |id: &str, x: &Value<'_>| {
        let mut c = Card::new(Provider::Codex, "App Server", at);
        c.account = account(x).or_else(|| account(v));
        let id = if x["limitId"].text().is_empty() {
            id
        } else {
            x["limitId"].text()
        };
        if id != "codex" {
            c.group = public(id)
        }
        c.plan = public(x["planType"].text());
        if out.iter().any(|other: &Card| other.group == c.group) {
            return;
        }
        for field in ["primary", "secondary"] {
            let w = &x[field];
            if let Some(n) = w["usedPercent"].number()
                && let Some(row) = Window::used(
                    w["windowDurationMins"].number().unwrap_or(0),
                    n,
                    reset(&w["resetsAt"]),
                )
            {
                c.windows.push(row)
            }
        }
        if !c.windows.is_empty() {
            out.push(c)
        }
    };
    if let Value::Object(items) = &v["rateLimitsByLimitId"] {
        for (id, x) in items.iter().take(32) {
            add(id, x)
        }
    }
    add("codex", &v["rateLimits"]);
    out
}
pub fn claude_report(report: &Value<'_>, at: i64) -> Vec<Card> {
    let mut c = Card::new(Provider::Claude, "Claude usage_report", at);
    c.account = account(report);
    c.complete = true;
    for w in report["rate_limits"]["limits"].items().iter().take(32) {
        let mut label = match w["kind"].text() {
            "weekly_all" => "Haftalık · tüm modeller",
            "weekly_scoped" => "Haftalık",
            "session" => "Oturum",
            _ => continue,
        }
        .to_owned();
        // The group only repeats the period.
        let named = public(w["scope"]["model"]["display_name"].text());
        let scope = if named.is_empty() {
            public(w["scope"].text())
        } else {
            named
        };
        for s in [public(w["group"].text()), scope.clone()] {
            if !s.is_empty() && !matches!(&*s, "weekly" | "session") {
                label.push_str(" · ");
                label.push_str(&s)
            }
        }
        if let Some(n) = w["percent"].number().or_else(|| w["utilization"].number())
            && let Some(mut row) = Window::used(
                if w["kind"].text() == "session" {
                    w["window_minutes"].number().unwrap_or(0)
                } else {
                    10080
                },
                n,
                reset(&w["resets_at"]),
            )
        {
            if w["kind"].text() != "weekly_all" {
                row.scope = scope;
                if row.scope.is_empty() {
                    row.scope = public(w["group"].text())
                }
                if row.scope.is_empty() && w["kind"].text() == "weekly_scoped" {
                    row.scope = "scoped".into()
                }
            }
            if row.minutes == 300 {
                label = label.replacen("Oturum", "5 saatlik", 1)
            }
            row.period = label;
            c.windows.push(row)
        }
    }
    if c.windows.is_empty() {
        vec![]
    } else {
        vec![c]
    }
}
const AGY: Provider = Provider::Acp(Profile::Antigravity);
pub fn agy(v: &Value<'_>, at: i64) -> Vec<Card> {
    let mut cards = Vec::<Card>::new();
    if v["status"].exists() && v["status"].text() != "SUCCESS" {
        return vec![];
    }
    let groups = [
        &v["command"]["data"]["groups"],
        v,
        &v["groups"],
        &v["modelGroups"],
        &v["model_groups"],
        &v["quotas"],
        &v["limits"],
    ]
    .into_iter()
    .find(|g| !g.items().is_empty());
    for g in groups.into_iter().flat_map(Value::items).take(32) {
        let field = |w: &Value<'_>, keys: &[&str]| {
            keys.iter()
                .map(|k| public(w[*k].text()))
                .find(|s| !s.is_empty())
                .unwrap_or_default()
        };
        let group = field(
            g,
            &["group", "modelGroup", "model_group", "displayName", "name"],
        );
        let limits = if !g["buckets"].items().is_empty() {
            g["buckets"].items()
        } else if g["limits"].items().is_empty() {
            std::slice::from_ref(g)
        } else {
            g["limits"].items()
        };
        for w in limits.iter().take(16) {
            let remaining = [
                "remainingPercent",
                "remaining_percent",
                "remainingPercentage",
                "remaining_percentage",
            ]
            .iter()
            .find_map(|k| w[*k].number().and_then(percentage))
            .or_else(|| {
                ["remainingFraction", "remaining_fraction"]
                    .iter()
                    .find_map(|k| percentage(w[*k].number::<f64>()? * 100.))
            });
            let units = ["remainingCount", "remaining_count"]
                .iter()
                .find_map(|k| w[*k].number());
            if remaining.is_none() && units.is_none() {
                continue;
            }
            let mut period = field(w, &["limit", "label", "period", "limitName", "limit_name"]);
            match w["window"].text() {
                "weekly" => period = "Haftalık".into(),
                "5h" => period = "5 saatlik".into(),
                _ => {}
            }
            if period.is_empty() {
                period = "Grup kotası".into()
            }
            let row = Window {
                minutes: match w["window"].text() {
                    "weekly" => 10080,
                    "5h" => 300,
                    _ => w["window_minutes"].number().unwrap_or(0),
                },
                scope: String::new(),
                source: String::new(),
                measured: Some(at),
                period,
                remaining,
                units,
                reset: ["resetTime", "reset_time", "resetsAt", "resets_at"]
                    .iter()
                    .find_map(|k| reset(&w[*k])),
            };
            if let Some(c) = cards.iter_mut().find(|c| c.group == group) {
                if !c.windows.contains(&row) && c.windows.len() < 32 {
                    c.windows.push(row)
                }
            } else {
                let mut c = Card::new(AGY, "agy usage --json", at);
                c.account = account(&v["command"]["data"]).or_else(|| account(v));
                c.complete = true;
                c.models = ["models", "model_ids", "modelIds"]
                    .iter()
                    .flat_map(|k| g[*k].items())
                    .filter_map(|v| {
                        let s = if v.text().is_empty() {
                            v["id"].text()
                        } else {
                            v.text()
                        };
                        (!s.is_empty()).then(|| public(s))
                    })
                    .take(64)
                    .collect();
                c.group = group.clone();
                c.windows.push(row);
                cards.push(c)
            }
        }
    }
    cards
}
fn agy_read(cwd: &Path) -> Result<Vec<Card>, String> {
    let spec = crate::discovery::resolve(AGY, cwd)?;
    let version = crate::acp::remembered(&spec, cwd, &["--version"])?;
    let supported = version
        .split_whitespace()
        .filter_map(|s| {
            let mut n = s.trim_start_matches('v').split('.');
            Some((
                n.next()?.parse::<u32>().ok()?,
                n.next()?.parse::<u32>().ok()?,
                n.next()?.parse::<u32>().ok()?,
            ))
        })
        .any(|n| n >= (1, 5, 22));
    if !supported || !crate::acp::remembered(&spec, cwd, &["usage", "--help"])?.contains("--json") {
        return Err("agy 1.5.22+ ve usage --json desteği gerekiyor.".into());
    }
    let s = crate::acp::run_probe(&spec, cwd, &["usage", "--json"], true)?;
    let v = json::parse(s.as_bytes()).ok_or("Kota bildirimi okunamadı.")?;
    let rows = agy(&v, time::now());
    if rows.is_empty()
        && !(v["status"].text() == "SUCCESS"
            && matches!(&v["command"]["data"]["groups"],Value::Array(xs) if xs.is_empty()))
    {
        return Err("Geçerli grup raporu alınamadı.".into());
    }
    Ok(rows)
}
pub fn snapshot(p: Provider, q: Option<&Quota>) -> Card {
    let mut c = Card::new(
        p,
        match p {
            Provider::Claude => "statusLine",
            Provider::Codex => "Yerel kayıt",
            _ => "agy usage --json",
        },
        q.map_or(0, |q| q.at),
    );
    if let Some(q) = q {
        c.account = q.account;
        for w in &q.windows {
            if let Some(mut row) = Window::used(w.minutes, w.used, (w.reset > 0).then_some(w.reset))
            {
                row.measured = Some(w.measured);
                c.windows.push(row)
            }
        }
    }
    c
}
/// Merge eligible snapshots oldest first. The provider process is never started here.
pub fn combined(p: Provider, q: Option<&Quota>, sources: &[&[Card]]) -> Vec<Card> {
    combined_of((p, Account::USUAL), q, sources)
}
pub fn combined_of(owner: Owner, q: Option<&Quota>, sources: &[&[Card]]) -> Vec<Card> {
    let mut result = Vec::new();
    let cache = q.map(|q| {
        let mut card = snapshot(owner.0, Some(q));
        card.whose = owner.1;
        card
    });
    let mut sources = std::iter::once(cache.as_slice())
        .chain(sources.iter().copied())
        .collect::<Vec<_>>();
    let rank = |c: &Card| (!c.ahead(), c.at);
    sources.sort_by_key(|s| s.iter().filter(|c| c.owner() == owner).map(rank).max());
    for cards in sources {
        let incoming = cards
            .iter()
            .filter(|c| c.owner() == owner && (c.complete || !c.windows.is_empty()))
            .cloned()
            .collect();
        merge_group(&mut result, incoming);
    }
    result
}
/// What is known without asking anybody: the logs and the last answers.
pub fn cached(index: &Index) -> Vec<Card> {
    let all = owners();
    let known = |(owner, who): &(Owner, String)| {
        let (p, account) = *owner;
        let kept = kept::read_of(*owner);
        let mut cards = combined_of(*owner, index.quota_of(p, account), &[&kept]);
        if cards.is_empty() {
            cards.push(snapshot(p, None))
        }
        for card in &mut cards {
            card.whose = account;
            card.who.clone_from(who)
        }
        cards
    };
    all.iter().flat_map(known).collect()
}
/// Everybody who can be asked. A name stands there only where an assistant has several
/// accounts.
pub fn owners() -> Vec<(Owner, String)> {
    let shelf = Shelf::here().ok();
    let further = shelf
        .and_then(|shelf| shelf.list().ok())
        .unwrap_or_default();
    let of = |p: Provider| {
        let own: Vec<_> = further.iter().filter(|e| e.provider == p).collect();
        let usual = match own.is_empty() {
            true => String::new(),
            false => crate::accounts::USUAL.into(),
        };
        let further = own
            .into_iter()
            .map(|e| ((e.provider, e.id), e.name.clone()));
        std::iter::once(((p, Account::USUAL), usual))
            .chain(further)
            .collect::<Vec<_>>()
    };
    ASKED.into_iter().flat_map(of).collect()
}
/// The assistants that tell their quota without a message.
pub const ASKED: [Provider; 3] = [Provider::Codex, Provider::Claude, AGY];
/// Asks the program of one assistant what is left, or says in a sentence why it does
/// not tell. No message is sent and no session is kept.
pub fn ask(p: Provider, cwd: &Path) -> Result<Vec<Card>, String> {
    ask_of((p, Account::USUAL), cwd)
}
pub fn ask_of((p, account): Owner, cwd: &Path) -> Result<Vec<Card>, String> {
    if p == AGY {
        let note =
            "Bildirilmedi. CLI sürümünü ve hesap girişini kontrol et. API anahtarı desteklenmez.";
        return agy_read(cwd).map_err(|_| note.into());
    }
    let lost = "Canlı kota alınamadı. Bağlantıyı kontrol et.";
    crate::discovery::resolve(p, cwd).map_err(|_| lost)?;
    let claude = p == Provider::Claude;
    let connection = if claude {
        Connection::Claude
    } else {
        Connection::Codex
    };
    let mut chat = crate::chat::Chat::at(connection, cwd.to_owned(), None)?;
    // Without the hooks, the plug-ins and the servers of the user.
    chat.background = claude;
    chat.account = account;
    let mut cards =
        crate::subscription::limits(&chat).map_err(|why| if claude { why } else { lost.into() })?;
    cards.iter_mut().for_each(|card| card.whose = account);
    Ok(cards)
}
/// Puts an answer in the place of what was known. Without one the old numbers stay.
pub fn take(cards: &mut Vec<Card>, p: Provider, answer: Result<Vec<Card>, String>) {
    take_of(cards, (p, Account::USUAL), answer)
}
pub fn take_of(cards: &mut Vec<Card>, owner: Owner, answer: Result<Vec<Card>, String>) {
    match answer {
        Ok(mut data) => {
            if data.is_empty() {
                data.push(Card::cleared(owner, time::now()))
            }
            update(cards, data, true)
        }
        Err(note) => {
            for card in cards.iter_mut().filter(|c| c.owner() == owner) {
                card.note.clone_from(&note)
            }
        }
    }
    cards.sort_by_key(Card::owner);
}
/// Asks all of them at the same time.
pub fn refresh(cards: &mut Vec<Card>, cwd: &Path) {
    let answers: Vec<_> = std::thread::scope(|scope| {
        let all = owners().into_iter();
        let asked: Vec<_> = all
            .map(|(owner, _)| (owner, scope.spawn(move || ask_of(owner, cwd))))
            .collect();
        let told = asked.into_iter().map(|(owner, answer)| {
            let answer = answer.join();
            (
                owner,
                answer.unwrap_or_else(|_| Err("Kota okunamadı.".into())),
            )
        });
        told.collect()
    });
    for (owner, answer) in answers {
        let told = answer.is_ok();
        take_of(cards, owner, answer);
        if told {
            kept::keep(owner, cards)
        }
    }
}
pub fn report(index: &Index, cwd: &Path) -> String {
    report_with(index, cwd, &mut Vec::new(), None)
}
pub fn report_with(
    index: &Index,
    cwd: &Path,
    live: &mut Vec<Card>,
    active: Option<Provider>,
) -> String {
    let mut data = Dashboard {
        cards: cached(index),
        ..Default::default()
    };
    data.merge(live);
    let mut cards = data.cards;
    refresh(&mut cards, cwd);
    if let Some(p) = active {
        let current: Vec<_> = cards
            .iter()
            .filter(|c| c.provider == p && (c.complete || !c.windows.is_empty()))
            .cloned()
            .collect();
        if !current.is_empty() {
            *live = current;
        }
    }
    let now = time::now();
    let mut out = String::from("Abonelik kotaları\n");
    for c in cards {
        out.push_str(&format!(
            "\n{}\n  {} · {}\n",
            c.title(),
            c.source,
            date(c.at)
        ));
        if c.windows.is_empty() {
            out.push_str("  Kota verisi yok\n")
        }
        for w in c.windows {
            out.push_str(&format!("  {} · {}\n", w.period, w.status(c.at, now)));
            for part in w.info(c.at, now).split(" · ") {
                out.push_str(&format!("    {part}\n"))
            }
        }
        if !c.note.is_empty() {
            for line in c.note.split(". ").filter(|s| !s.is_empty()) {
                out.push_str("  ");
                out.push_str(line.trim_end_matches('.'));
                out.push_str(".\n");
            }
        }
    }
    out
}

#[derive(Default, Clone, Debug)]
pub struct Dashboard {
    pub at: i64,
    pub cards: Vec<Card>,
    pub split: [Option<u64>; 4],
    pub daily: Vec<(i64, Provider, u64)>,
    pub models: Vec<(String, [u64; 5])>,
    pub warning: String,
    pub cost: f64,
    /// Models that `cost` leaves out, because their price is not known.
    pub unpriced: Vec<String>,
    /// Where it went: by project, by model and by chat, the dearest first.
    pub parts: [Vec<Part>; 3],
    /// How many chats there were. `parts` does not name them all.
    pub chats: usize,
}
/// One project, model or chat in a report.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// The folder of a project or a chat, for a report of this computer.
    pub place: String,
    pub provider: Option<Provider>,
    pub tokens: u64,
    pub cost: f64,
    pub unpriced: bool,
}
/// So many of each kind are told.
const PARTS: usize = 40;
impl Part {
    fn add(&mut self, s: &crate::index::Stats) {
        self.tokens = self.tokens.saturating_add(s.tokens.total);
        self.cost += s.usd;
        self.unpriced |= s.unpriced
    }
    fn encode(&self) -> String {
        let provider = self.provider.map_or("", |p| p.bin());
        format!(
            "[{},{},{},{},{}]",
            quote(&self.name),
            quote(provider),
            self.tokens,
            self.cost,
            self.unpriced
        )
    }
    fn decode(v: &Value<'_>) -> Option<Self> {
        let [name, provider, tokens, cost, unpriced] = v.items() else {
            return None;
        };
        Some(Self {
            name: public(name.text()),
            place: String::new(),
            provider: Provider::parse(provider.text()).ok(),
            tokens: tokens.number()?,
            cost: cost.number::<f64>().filter(|n| n.is_finite() && *n >= 0.)?,
            unpriced: unpriced.yes(),
        })
    }
}
fn dearest(mut all: Vec<Part>) -> Vec<Part> {
    all.retain(|part| part.tokens > 0);
    all.sort_by(|a, b| b.cost.total_cmp(&a.cost).then(b.tokens.cmp(&a.tokens)));
    all.truncate(PARTS);
    all
}
/// Where the tokens of a report went.
fn parts(report: &crate::index::Report<'_>) -> [Vec<Part>; 3] {
    let mut projects = std::collections::BTreeMap::<&Path, Part>::new();
    let mut chats = Vec::new();
    for s in report.sessions.iter().filter(|s| s.period.tokens.total > 0) {
        let place = public(&s.log.cwd.to_string_lossy());
        let project = projects.entry(&s.log.cwd).or_insert_with(|| Part {
            name: s
                .log
                .cwd
                .file_name()
                .map_or_else(|| place.clone(), |name| public(&name.to_string_lossy())),
            place: place.clone(),
            ..Part::default()
        });
        project.add(&s.period);
        let mut chat = Part {
            name: public(s.label),
            place,
            provider: Some(s.log.connection.provider()),
            ..Part::default()
        };
        chat.add(&s.period);
        chats.push(chat)
    }
    let models = report.by_model.iter().map(|((provider, model), stats)| {
        let mut part = Part {
            name: public(model),
            provider: Some(*provider),
            ..Part::default()
        };
        part.add(stats);
        part
    });
    [projects.into_values().collect(), models.collect(), chats].map(dearest)
}
impl Dashboard {
    /// Hosts up to 0.23.1 do not tell the number.
    pub fn worked(&self) -> usize {
        self.chats.max(self.parts[2].len())
    }
    pub fn read(index: &Index, filter: &crate::index::Filter, days: u32) -> Self {
        let at = time::now();
        let report = index.snapshot(filter, days, at);
        Self {
            at,
            cards: cached(index),
            split: [report.total, report.subscription, report.api, report.local]
                .map(|s| (s.count != 0).then_some(s.tokens.total)),
            daily: report
                .daily
                .iter()
                .map(|(&(d, p), s)| (d, p, s.tokens.total))
                .collect(),
            models: report
                .by_model
                .iter()
                .take(256)
                .map(|((p, m), s)| {
                    let t = s.tokens;
                    (
                        format!("{p} · {}", public(m)),
                        [t.input, t.output, t.read, t.write, t.total],
                    )
                })
                .collect(),
            warning: report.warning().unwrap_or_default(),
            cost: report.total.usd,
            unpriced: report
                .by_model
                .iter()
                .filter(|(_, s)| s.unpriced && s.tokens.total > 0)
                .take(32)
                .map(|((_, m), _)| public(m))
                .collect(),
            parts: parts(&report),
            chats: {
                let all = report.sessions.iter();
                all.filter(|s| s.period.tokens.total > 0).count()
            },
        }
    }
    pub fn merge(&mut self, cards: &[Card]) {
        for owner in cards
            .iter()
            .map(Card::owner)
            .collect::<std::collections::BTreeSet<_>>()
        {
            let incoming = cards
                .iter()
                .filter(|c| c.owner() == owner && (c.complete || !c.windows.is_empty()))
                .cloned()
                .collect::<Vec<_>>();
            if !incoming.is_empty() {
                merge_group(&mut self.cards, incoming);
            }
        }
        self.cards.sort_by_key(Card::owner)
    }
    pub fn encode(&self) -> String {
        let cards = self
            .cards
            .iter()
            .map(Card::encode)
            .collect::<Vec<_>>()
            .join(",");
        let daily = self
            .daily
            .iter()
            .map(|(d, p, t)| format!("[{d},{},{t}]", quote(p.bin())))
            .collect::<Vec<_>>()
            .join(",");
        let models = self
            .models
            .iter()
            .map(|(m, t)| format!("[{},{t:?}]", quote(m)))
            .collect::<Vec<_>>()
            .join(",");
        let split = self
            .split
            .map(|n| n.map_or("null".into(), |n| n.to_string()))
            .join(",");
        let unpriced = self.unpriced.iter().map(|m| quote(m));
        let unpriced = unpriced.collect::<Vec<_>>().join(",");
        let parts = self.parts.iter().map(|all| {
            let all: Vec<_> = all.iter().map(Part::encode).collect();
            format!("[{}]", all.join(","))
        });
        let parts = parts.collect::<Vec<_>>().join(",");
        format!(
            r#"{{"cards":[{cards}],"at":{},"daily":[{daily}],"split":[{split}],"models":[{models}],"cost":{},"unpriced":[{unpriced}],"parts":[{parts}],"chats":{}}}"#,
            self.at, self.cost, self.chats
        )
    }
    pub fn decode(data: &[u8]) -> Option<Self> {
        let v = json::parse(data)?;
        let mut out = Self {
            at: v["at"].number()?,
            cost: v["cost"].number()?,
            chats: v["chats"].number().unwrap_or(0),
            ..Default::default()
        };
        out.cards = v["cards"]
            .items()
            .iter()
            .take(72)
            .filter_map(Card::decode)
            .collect();
        // Hosts up to 0.9.3 do not send this.
        let unpriced = v["unpriced"].items().iter().take(32);
        out.unpriced = unpriced.map(|m| public(m.text())).collect();
        // Hosts up to 0.15.0 do not send this.
        for (all, v) in out.parts.iter_mut().zip(v["parts"].items()) {
            *all = v
                .items()
                .iter()
                .take(PARTS)
                .filter_map(Part::decode)
                .collect()
        }
        for (n, v) in out.split.iter_mut().zip(v["split"].items()) {
            *n = v.number()
        }
        for row in v["daily"].items().iter().take(160) {
            if let [d, p, n] = row.items() {
                out.daily
                    .push((d.number()?, Provider::parse(p.text()).ok()?, n.number()?))
            }
        }
        for row in v["models"].items().iter().take(256) {
            if let [name, t] = row.items()
                && let [a, b, c, d, e] = t.items()
            {
                out.models.push((
                    public(name.text()),
                    [
                        a.number()?,
                        b.number()?,
                        c.number()?,
                        d.number()?,
                        e.number()?,
                    ],
                ))
            }
        }
        Some(out)
    }
}

/// Incremental events are scoped to one authenticated provider connection.
/// Only explicit provider identities can cross cache, tab and report boundaries.
/// Never serialize this local key to SSH or store the original account name.
pub(crate) fn account(v: &Value<'_>) -> Option<u64> {
    let id = ["account_id", "accountId"]
        .iter()
        .map(|k| v[*k].text())
        .find(|s| !s.is_empty() && s.len() <= 256)?;
    let org = if v["organization_id"].text().is_empty() {
        v["organizationId"].text()
    } else {
        v["organization_id"].text()
    };
    Some(crate::cache::hash((id, org)))
}

pub fn update(cards: &mut Vec<Card>, mut incoming: Vec<Card>, full: bool) {
    if full && incoming.is_empty() {
        cards.clear();
        return;
    }
    if full {
        for c in &mut incoming {
            c.complete = true
        }
    }
    merge_group(cards, incoming)
}

fn merge_group(cards: &mut Vec<Card>, incoming: Vec<Card>) {
    let Some(new) = incoming.iter().max_by_key(|c| c.at) else {
        return;
    };
    let (at, p, owner) = (new.at, new.owner(), new.account);
    // An answer from a time when the clock was wrong is not newer.
    let newer = |c: &Card| c.owner() == p && c.at > at && !c.ahead();
    if cards.iter().any(newer) {
        return;
    }
    let full = incoming.iter().any(|c| c.complete && c.account == owner);
    let plan_changed = !new.plan.is_empty()
        && cards
            .iter()
            .any(|c| c.owner() == p && !c.plan.is_empty() && new.plan != c.plan);
    // A live snapshot with no verified identity must not inherit another profile.
    cards.retain(|c| {
        c.owner() != p || (!full && !plan_changed && owner.is_some() && c.account == owner)
    });
    for mut c in incoming
        .into_iter()
        .filter(|c| c.owner() == p && c.account == owner)
        .take(32)
    {
        if let Some(i) = cards
            .iter()
            .position(|old| old.owner() == p && old.group == c.group)
        {
            let old = cards.remove(i);
            if c.who.is_empty() {
                c.who = old.who.clone()
            }
            if c.plan.is_empty() {
                c.plan = old.plan.clone()
            }
            if c.plan == old.plan && !c.complete {
                c.complete = old.complete;
                if c.models.is_empty() {
                    c.models = old.models
                }
                for mut w in old.windows {
                    if w.stale(old.at, c.at) || c.windows.len() >= 32 {
                        continue;
                    }
                    if let Some(next) = c.windows.iter_mut().find(|next| {
                        next.minutes == w.minutes
                            && next.scope == w.scope
                            && (w.minutes != 0 || next.period == w.period)
                    }) {
                        if next.measured.unwrap_or(c.at) < w.measured.unwrap_or(old.at) {
                            w.measured.get_or_insert(old.at);
                            if w.source.is_empty() {
                                w.source = old.source.clone()
                            }
                            *next = w;
                        }
                        continue;
                    }
                    w.measured.get_or_insert(old.at);
                    if w.source.is_empty() {
                        w.source = old.source.clone()
                    }
                    c.windows.push(w)
                }
            }
        }
        if cards.iter().filter(|card| card.owner() == p).count() < 32 {
            cards.push(c)
        }
    }
}
pub fn claude_event(v: &Value<'_>, at: i64) -> Vec<Card> {
    let mut c = Card::new(Provider::Claude, "Claude Code · rate_limit_event", at);
    c.account = account(v);
    let (minutes, family) = match v["rateLimitType"].text() {
        "five_hour" => (300, ""),
        "seven_day" => (10080, ""),
        "seven_day_opus" => (10080, "Opus"),
        "seven_day_sonnet" => (10080, "Sonnet"),
        _ => return vec![],
    };
    // A refusal means that it is used up, and does not always say how much was used.
    let refused = (v["status"].text() == "rejected").then_some(1.);
    if let Some(n) = refused.or_else(|| v["utilization"].number::<f64>())
        && let Some(mut w) = Window::used(minutes, n * 100., reset(&v["resetsAt"]))
    {
        if !family.is_empty() {
            w.period = format!("{} · {family}", w.period);
            w.scope = family.into()
        }
        c.windows.push(w);
        vec![c]
    } else {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refusal_says_when_the_quota_is_there_again() {
        for event in [
            r#"{"status":"rejected","rateLimitType":"five_hour","resetsAt":9000}"#,
            r#"{"status":"rejected","rateLimitType":"five_hour","resetsAt":9000,"utilization":1.04}"#,
        ] {
            let cards = claude_event(&json::parse(event.as_bytes()).unwrap(), 90);
            let window = &cards[0].windows[0];
            assert_eq!((window.remaining, window.reset), (Some(0.), Some(9000)));
        }
        let event = br#"{"status":"allowed","rateLimitType":"five_hour","resetsAt":9000}"#;
        assert!(claude_event(&json::parse(event).unwrap(), 90).is_empty());
        // The week of one family of models can be used up alone.
        let event = br#"{"status":"rejected","rateLimitType":"seven_day_opus","resetsAt":9000}"#;
        let cards = claude_event(&json::parse(event).unwrap(), 90);
        let window = &cards[0].windows[0];
        assert_eq!((window.minutes, &*window.scope), (10080, "Opus"));
        assert_eq!((window.remaining, window.reset), (Some(0.), Some(9000)));
        assert_eq!(window.period, "Haftalık · Opus");
    }
    #[test]
    fn named_limits_keep_units_expiration_and_source() {
        let v=json::parse(br#"{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":87,"windowDurationMins":10080,"resetsAt":101},"secondary":{"usedPercent":0,"windowDurationMins":300}},"fast":{"limitId":"fast","secondary":{"usedPercent":100,"windowDurationMins":30}}},"rateLimits":{"primary":{"usedPercent":87}}}"#).unwrap();
        let c = codex(&v, 90);
        assert_eq!(c.len(), 2);
        let w = &c[0].windows;
        assert_eq!(w[0].period, "Haftalık");
        assert_eq!(w[0].remaining, Some(13.));
        assert_eq!(w[0].status(90, 101), "Yeni veri bekleniyor");
        assert_eq!(w[1].remaining, Some(100.));
        assert!(w[1].stale(90, 3700));
        assert_eq!(c[1].windows[0].remaining, Some(0.));
        for over in [100.4, 101., 200.] {
            assert_eq!(Window::used(0, over, None).unwrap().remaining, Some(0.));
        }
        for odd in [-1., 200.5, 700., f64::NAN] {
            assert!(Window::used(0, odd, None).is_none(), "{odd}");
        }
        let report = Dashboard {
            at: 90,
            cards: c,
            chats: 57,
            ..Default::default()
        };
        let told = Dashboard::decode(report.encode().as_bytes()).unwrap();
        assert_eq!((told.worked(), told.parts[2].len()), (57, 0));
        assert_eq!(
            Dashboard::decode(report.encode().as_bytes()).unwrap().cards[0].windows[0].remaining,
            Some(13.)
        )
    }
    #[test]
    fn models_without_a_known_price_are_named() {
        use crate::model::{Call, Log, Tokens};
        let call = |model: &str| Call {
            at: time::now(),
            model: model.into(),
            key: None,
            tokens: Tokens {
                input: 1_000_000,
                output: 1_000_000,
                total: 2_000_000,
                ..Default::default()
            },
        };
        let mut log = Log::empty(Provider::Claude);
        log.calls = vec![call("claude-haiku-5-5"), call("claude-brandnew-9")];
        let index = Index::of(vec![log]);
        let all = crate::index::Filter {
            all: true,
            ..Default::default()
        };
        let report = Dashboard::read(&index, &all, 7);
        // Only the model with a price is in the sum.
        assert!(report.cost > 0.);
        assert_eq!(report.unpriced, ["claude-brandnew-9"]);
        // The parts say where it went, also after a way over SSH.
        let [_, models, chats] = &report.parts;
        assert_eq!(
            (models[0].name.as_str(), models.len()),
            ("claude-haiku-5-5", 2)
        );
        assert_eq!((chats.len(), chats[0].tokens), (1, 4_000_000));
        assert!(chats[0].unpriced && (chats[0].cost - report.cost).abs() < 1e-9);
        let told = Dashboard::decode(report.encode().as_bytes()).unwrap().parts;
        assert_eq!(told[1], report.parts[1]);
        let sent = report.encode();
        assert_eq!(
            Dashboard::decode(sent.as_bytes()).unwrap().unpriced,
            report.unpriced
        );
        // An older host does not send the names.
        let old = sent.replace(r#","unpriced":["claude-brandnew-9"]"#, "");
        assert_ne!(old, sent);
        let old = Dashboard::decode(old.as_bytes()).unwrap();
        assert!(old.unpriced.is_empty() && old.cost == report.cost);
    }
    #[test]
    fn verified_partial_survives_dashboard_merge() {
        let first = json::parse(
            br#"{"account_id":"a","rate_limits":{"limits":[{"kind":"weekly_all","percent":87}]}}"#,
        )
        .unwrap();
        let next =
            json::parse(br#"{"account_id":"a","rateLimitType":"five_hour","utilization":0}"#)
                .unwrap();
        let mut d = Dashboard {
            cards: claude_report(&first, 10),
            ..Default::default()
        };
        d.merge(&claude_event(&next, 20));
        assert_eq!(d.cards[0].windows.len(), 2);
        assert_eq!(d.cards[0].windows[1].measured, Some(10));
    }
    #[test]
    fn scope_expiry_and_withdrawals_are_authoritative() {
        let week = json::parse(
            br#"{"account_id":"a","rateLimitType":"seven_day","utilization":0.87,"resetsAt":40}"#,
        )
        .unwrap();
        let short =
            json::parse(br#"{"accountId":"a","rateLimitType":"five_hour","utilization":0}"#)
                .unwrap();
        let mut base = claude_event(&week, 10);
        base[0].source = "cache".into();
        let latest = claude_event(&short, 20);
        let pair = combined(Provider::Claude, None, &[&latest, &base]);
        assert_eq!(pair[0].windows[1].source, "cache");
        assert_eq!(pair[0].windows[1].measured, Some(10));
        for owner in [None, Some(42)] {
            let mut different = latest.clone();
            different[0].account = owner;
            assert_eq!(
                combined(Provider::Claude, None, &[&base, &different])[0]
                    .windows
                    .len(),
                1
            );
        }
        let mut rows = base.clone();
        update(&mut rows, claude_event(&short, 40), false);
        assert_eq!(rows[0].windows.len(), 1);
        rows = pair;
        update(&mut rows, claude_event(&week, 15), true);
        assert_eq!(rows[0].windows.len(), 2);
        update(&mut rows, claude_event(&short, 30), true);
        assert_eq!(rows[0].windows.len(), 1);
        update(&mut rows, vec![], false);
        assert_eq!(rows.len(), 1);
        update(&mut rows, vec![], true);
        assert!(rows.is_empty());
        let empty = Card::cleared((Provider::Claude, Account::USUAL), 31);
        assert!(
            combined(Provider::Claude, None, &[&base, &[empty]])[0]
                .windows
                .is_empty()
        );
    }
    #[test]
    fn a_log_from_a_clock_that_was_ahead_hides_no_answer() {
        let now = time::now();
        let line = format!(
            r#"{{"primary":{{"used_percent":90,"window_minutes":10080,"resets_at":{}}}}}"#,
            now + 9 * 86_400
        );
        let wrong = Quota::codex(&json::parse(line.as_bytes()).unwrap(), now + 86_400);
        let mut fresh = Card::cleared((Provider::Codex, Account::USUAL), now);
        let week = Window::used(10080, 20., Some(now + 99)).unwrap();
        fresh.windows.push(week.clone());
        let known = |cards: &[Card]| combined(Provider::Codex, wrong.as_ref(), &[cards]);
        let cards = known(&[fresh]);
        assert_eq!((cards.len(), &cards[0].windows), (1, &vec![week]));
        assert!(known(&[])[0].windows[0].stale(now, now));
    }
    #[test]
    fn late_plan_and_partial_events_preserve_the_active_window() {
        let mut weekly = Card::new(Provider::Claude, "report", 10);
        weekly.account = Some(1);
        weekly.plan = "active".into();
        weekly.windows.push(Window::used(10080, 87., None).unwrap());
        let mut fresh = vec![weekly.clone()];
        let mut partial = Card::new(Provider::Claude, "event", 11);
        partial.account = Some(1);
        partial.windows.push(Window::used(300, 0., None).unwrap());
        update(&mut fresh, vec![partial], false);
        weekly.plan = "previous".into();
        for full in [false, true] {
            update(&mut fresh, vec![weekly.clone()], full);
            assert_eq!(fresh.len(), 1);
            assert_eq!(fresh[0].plan, "active");
            assert_eq!(fresh[0].windows.len(), 2);
            assert_eq!(fresh[0].windows[1].measured, Some(10));
        }
        weekly.at = 12;
        update(&mut fresh, vec![weekly], false);
        assert_eq!(fresh[0].windows.len(), 1);
        assert_eq!(fresh[0].plan, "previous");
    }
    #[test]
    fn two_accounts_of_an_assistant_keep_their_quotas_apart() {
        let work = Account::parse("00000000000000aa").unwrap();
        let card = |whose, used, at| {
            let mut c = Card::cleared((Provider::Claude, whose), at);
            c.windows.push(Window::used(300, used, None).unwrap());
            c.who = if whose == work { "İş" } else { "Varsayılan" }.into();
            c
        };
        let mut cards = vec![card(Account::USUAL, 100., 10), card(work, 5., 10)];
        take_of(
            &mut cards,
            (Provider::Claude, work),
            Ok(vec![card(work, 7., 20)]),
        );
        let left = |cards: &[Card], whose| {
            let mut all = cards.iter().filter(|c| c.whose == whose);
            all.next().and_then(|c| c.windows[0].remaining)
        };
        let both = |cards: &[Card]| (left(cards, Account::USUAL), left(cards, work));
        assert_eq!((cards.len(), both(&cards)), (2, (Some(0.), Some(93.))));
        take_of(&mut cards, (Provider::Claude, work), Err("Kapalı".into()));
        assert_eq!(cards.iter().filter(|c| c.note.is_empty()).count(), 1);
        let mut all = Dashboard {
            cards,
            ..Default::default()
        };
        all.merge(&[card(Account::USUAL, 50., 30)]);
        let sent = Dashboard::decode(all.encode().as_bytes()).unwrap().cards;
        assert_eq!((sent.len(), both(&sent)), (2, (Some(50.), Some(93.))));
        assert_eq!(sent[1].title(), "Claude Code · İş");
        // Whoever has one account sees no name, and nothing new goes over the wire.
        let alone = Card::cleared((Provider::Claude, Account::USUAL), 1);
        assert_eq!(alone.title(), "Claude Code");
        assert!(!alone.encode().contains("whose"));
    }
    #[test]
    fn durations_are_not_inferred_from_order_or_session() {
        let v=json::parse(br#"{"rate_limits":{"limits":[{"kind":"weekly_all","percent":87,"resets_at":"2026-01-01T00:15:00+03:00"},{"kind":"weekly_scoped","scope":"model","percent":35},{"kind":"session","percent":1}]}}"#).unwrap();
        let c = claude_report(&v, 100);
        assert_eq!(c[0].windows.len(), 3);
        assert_eq!(
            c[0].windows[0].reset,
            crate::time::parse("2025-12-31T21:15:00Z")
        );
        let _clock = time::pin(|_| -12_600);
        let reset = date(c[0].windows[0].reset.unwrap());
        assert_eq!(reset, "31.12.2025 17:45 UTC-03:30");
        assert_eq!(c[0].windows[2].period, "Oturum");
        let v=json::parse(br#"{"groups":[{"name":"one","limits":[{"remainingFraction":0.13},{"remainingCount":13}]},{"name":"two","remainingPercent":13}]}"#).unwrap();
        let c = agy(&v, 100);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].windows[0].remaining, Some(13.));
        assert_eq!(c[0].windows[1].units, Some(13));
        assert_eq!(c[1].windows[0].remaining, Some(13.));
    }
}
