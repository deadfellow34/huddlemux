//! Numeric presentation shared by the terminal, Desktop and SSH.
use crate::{
    allowance::{Card, date, pct},
    connection::{Connection, Profile},
    hud::amount,
    model::Provider,
};

#[derive(Default, Clone, Copy, Debug)]
pub struct Context {
    pub used: Option<u64>,
    pub capacity: Option<u64>,
    pub at: Option<i64>,
    pub estimated: bool,
}
impl Context {
    pub fn percent(self) -> Option<f64> {
        let (n, d) = self.used.zip(self.capacity)?;
        if d == 0 || n > d {
            return None;
        }
        Some(n as f64 * 100. / d as f64)
    }
    pub fn label(self, short: bool) -> String {
        let unit = |n: u64| {
            if short && n >= 10000 {
                format!("{:.1} bin", n as f64 / 1000.).replace('.', ",")
            } else {
                amount(n)
            }
        };
        let approx = if self.estimated && self.used.is_some() {
            "≈ "
        } else {
            ""
        };
        let label = match (self.used, self.capacity.filter(|n| *n > 0)) {
            (Some(n), Some(d)) if n > d => format!("{} / {} · Ölçüm tutarsız", unit(n), unit(d)),
            (Some(n), Some(d)) => format!("{} / {} token", unit(n), unit(d)),
            (Some(n), None) => format!("{} token · Kapasite bilinmiyor", unit(n)),
            (None, Some(d)) => format!("Veri bekleniyor · {} token kapasite", unit(d)),
            _ => "Veri bekleniyor".into(),
        };
        format!("{approx}{label}")
    }
    pub fn details(self, conn: Connection) -> String {
        let mut s = format!("{} · {}", conn.command(), self.label(false));
        if let (Some(p), Some(n), Some(d)) = (self.percent(), self.used, self.capacity) {
            s.push_str(&format!(" · %{} · {} boş", pct(p), amount(d - n)));
        }
        if let Some(at) = self.at {
            s.push_str(&format!(" · {}", date(at)))
        }
        if self.used.is_some() {
            s.push_str(match (self.estimated, conn) {
                (true, _) => " · Son ana model girdisi (yaklaşık)",
                (_, Connection::Claude) => " · Claude context_window",
                (_, Connection::Codex) => " · Codex tokenUsage.last",
                (_, Connection::LocalAcp(_)) => " · ACP usage_update",
                _ => " · API kullanım raporu",
            })
        }
        s
    }
}

#[derive(Debug)]
pub struct Indicator {
    pub name: String,
    pub used: Option<f64>,
    pub label: String,
    /// When it starts anew, for a reading that still holds.
    pub reset: Option<i64>,
    pub source: String,
}
pub fn rights(conn: Connection, cards: &[Card], now: i64) -> Vec<Indicator> {
    rights_for(conn, cards, "", now)
}
pub fn rights_for(conn: Connection, cards: &[Card], model: &str, now: i64) -> Vec<Indicator> {
    if conn.api() {
        return vec![];
    }
    let mut lines = Vec::new();
    let mut weekly = false;
    let matches = |name: &str| !model.is_empty() && model.eq_ignore_ascii_case(name);
    // Claude Code names a family of models, such as "Opus", and not the model.
    let family = |scope: &str| {
        let name = scope.split(' ').next().unwrap_or_default();
        let name = name.to_ascii_lowercase();
        let claude = conn.provider() == Provider::Claude;
        claude && !name.is_empty() && model.to_ascii_lowercase().contains(&name)
    };
    // The quota of a model that this chat does not use says nothing about it.
    let foreign = |scope: &str| {
        let named = !matches!(model, "" | "otomatik");
        let known = conn.provider() == Provider::Claude && named;
        known && !scope.is_empty() && !family(scope) && !matches(scope)
    };
    let owner = cards
        .iter()
        .filter(|c| c.provider == conn.provider())
        .max_by_key(|c| c.at)
        .and_then(|c| c.account);
    let own = |c: &Card| c.provider == conn.provider() && c.account == owner;
    // agy counts each group of models apart, and a chat uses up only its own.
    let grouped = conn == Connection::LocalAcp(Profile::Antigravity)
        && cards.iter().any(|c| own(c) && c.covers(model));
    let scoped = |c: &Card| own(c) && (!grouped || c.group.is_empty() || c.covers(model));
    let global_week = cards.iter().any(|c| {
        scoped(c)
            && c.group.is_empty()
            && c.windows
                .iter()
                .any(|w| w.minutes == 10080 && w.scope.is_empty() && !w.stale(c.at, now))
    });
    for card in cards.iter().filter(|c| scoped(c)) {
        for w in card.windows.iter().filter(|w| !foreign(&w.scope)) {
            let stale = w.stale(card.at, now);
            let used = w.remaining.filter(|_| !stale).map(|n| 100. - n);
            let mut label = if w.reset.is_some_and(|r| r <= now) {
                "Yenilenme zamanı geçti".to_string()
            } else if stale {
                "Yeni veri bekleniyor".into()
            } else if let Some(n) = w.remaining {
                format!("%{} kaldı", pct(n))
            } else {
                w.status(card.at, now)
            };
            if let Some(at) = w.reset.filter(|_| !stale) {
                label.push_str(&format!(" · {}", date(at)))
            }
            let mut name = w.period.clone();
            if !card.group.is_empty() && card.group != "Hesap belirtilmedi" {
                name = format!("{} · {name}", card.group)
            }
            let general = card.group.is_empty() && w.scope.is_empty();
            let named = matches(&w.scope) || family(&w.scope);
            let active = named || (w.scope.is_empty() && card.covers(model));
            let week = w.minutes == 10080;
            weekly |= week;
            let rank = match (week, general, active) {
                (true, true, _) => 0,
                (true, _, true) if !global_week => 1,
                (false, _, true) => 2,
                (false, true, _) => 3,
                (true, _, true) => 4,
                (true, _, _) => 5,
                _ => 6,
            };
            lines.push((
                (
                    stale || (w.remaining.is_none() && w.units.is_none()),
                    rank,
                    match w.minutes {
                        300 => 0,
                        0 => 1,
                        _ => 2,
                    },
                ),
                Indicator {
                    name,
                    used,
                    label,
                    reset: w.reset.filter(|_| !stale),
                    source: format!(
                        "{} · {} · {}",
                        card.title(),
                        if w.source.is_empty() {
                            &card.source
                        } else {
                            &w.source
                        },
                        date(w.measured.unwrap_or(card.at))
                    ),
                },
            ));
        }
    }
    lines.sort_by_key(|(key, _)| *key);
    let mut lines = lines.into_iter().map(|(_, line)| line).collect::<Vec<_>>();
    if !weekly {
        let label = match conn {
            Connection::LocalAcp(Profile::Antigravity) => "Bildirilmedi · Kullanım’dan yenile",
            Connection::LocalAcp(_) => "Bu bağlantıda sunulmuyor",
            _ => "Veri bekleniyor",
        };
        lines.push(Indicator {
            name: "Haftalık".into(),
            used: None,
            label: label.into(),
            reset: None,
            source: conn.command().to_string(),
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_or_unknown() {
        for (n, d, p) in [
            (106296, 258400, Some(41.13622291021672)),
            (468000, 1000000, Some(46.8)),
            (1, 0, None),
            (0, 1, Some(0.)),
            (1, 1, Some(100.)),
            (2, 1, None),
        ] {
            let mut c = Context {
                used: Some(n),
                ..Default::default()
            };
            assert_eq!(c.percent(), None);
            assert!(c.label(false).contains("Kapasite bilinmiyor"));
            c.capacity = Some(d);
            assert_eq!(
                c.percent().map(|x| (x * 100.).round()),
                p.map(|x: f64| (x * 100.).round())
            );
        }
    }
    #[test]
    fn buckets_and_units() {
        use crate::{allowance::*, json::parse};
        let c=agy(&parse(br#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"A","buckets":[{"window":"weekly","remaining_fraction":0.13,"reset_time":"bad"},{"window":"5h","remaining_fraction":1}]}]}}}"#).unwrap(),100);
        let rows = rights(Connection::LocalAcp(Profile::Antigravity), &c, 101);
        assert_eq!(rows[0].used, Some(87.));
        assert_eq!(c[0].windows[0].remaining, Some(13.));
        assert_eq!(rows[1].used, Some(0.));
        let a = claude_event(
            &parse(br#"{"rateLimitType":"seven_day","utilization":1}"#).unwrap(),
            100,
        );
        assert_eq!(a[0].windows[0].remaining, Some(0.));
        let b = claude_report(
            &parse(br#"{"rate_limits":{"limits":[{"kind":"weekly_all","utilization":1}]}}"#)
                .unwrap(),
            100,
        );
        assert_eq!(b[0].windows[0].remaining, Some(99.));
        assert!(rights(Connection::Anthropic, &a, 101).is_empty());
    }
    #[test]
    fn a_quota_for_another_model_of_claude_is_left_out() {
        use crate::allowance::{Card, Window};
        let mut card = Card::new(Provider::Claude, "Claude Code", 100);
        for (minutes, scope, used) in [
            (300, "", 20.),
            (10080, "", 40.),
            (10080, "Opus", 95.),
            (10080, "Fable", 7.),
        ] {
            let mut row = Window::used(minutes, used, Some(5_000)).unwrap();
            row.scope = scope.into();
            card.windows.push(row)
        }
        let used = |model| {
            let rows = rights_for(Connection::Claude, &[card.clone()], model, 101);
            rows.iter()
                .map(|r| r.used.unwrap().round() as i64)
                .collect::<Vec<_>>()
        };
        assert_eq!(used("claude-fable-5-2"), [40, 20, 7]);
        assert_eq!(used("claude-opus-5-6[1m]"), [40, 20, 95]);
        assert_eq!(used("claude-haiku-5-5"), [40, 20]);
        // Before the first answer the model is not known.
        assert_eq!([used("").len(), used("otomatik").len()], [4, 4]);
    }
    #[test]
    fn the_quota_of_an_agy_group_belongs_to_the_models_of_its_makers() {
        use crate::{allowance::agy, json::parse};
        // The groups as agy 1.6.4 names them. It does not list their models.
        let cards = agy(
            &parse(br#"{"status":"SUCCESS","command":{"data":{"groups":[
                {"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":0.0}]},
                {"name":"Claude and GPT models","buckets":[{"window":"5h","remaining_fraction":0.8}]}
            ]}}}"#)
            .unwrap(),
            100,
        );
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let used = |model| {
            let rows = rights_for(agy, &cards, model, 101);
            let used = rows.iter().filter_map(|r| r.used);
            used.map(|n| n.round() as i64).collect::<Vec<_>>()
        };
        assert_eq!(used("gemini-4-neon-high"), [100]);
        assert_eq!(used("claude-opus-5-5"), [20]);
        assert_eq!(used("gpt-oss-120b"), [20]);
        // Without a group of its own nobody knows which one counts.
        assert_eq!((used("").len(), used("grok-5").len()), (2, 2));
    }
}
