//! Quotas and a history that nobody really used, for pictures and tests.
use huddlemux_core::{
    allowance::{self, Card, Dashboard},
    connection::Profile,
    json::{Value, parse},
    model::Provider,
    time,
};

/// Codex, Claude and Antigravity quota cards measured at `now`. Layout tests only.
pub(crate) fn sample_cards(now: i64) -> Vec<Card> {
    let codex = br#"{"rateLimits":{"primary":{"usedPercent":91,"windowDurationMins":10080},"secondary":{"usedPercent":26,"windowDurationMins":300}}}"#;
    let claude = br#"{"rate_limits":{"limits":[{"kind":"weekly_all","percent":87},{"kind":"session","percent":1}]}}"#;
    let agy = br#"{"groups":[{"name":"active","models":["b1"],"buckets":[{"window":"5h","remaining_fraction":1},{"window":"weekly","remaining_fraction":0.2}]}]}"#;
    [
        parse(codex).map(|v| allowance::codex(&v, now)),
        parse(claude).map(|v| allowance::claude_report(&v, now)),
        parse(agy).map(|v| allowance::agy(&v, now)),
    ]
    .into_iter()
    .flat_map(|cards| cards.expect("fixture JSON"))
    .collect()
}
/// A month of work with three assistants, of which so many days are counted,
/// for pictures and tests.
pub(crate) fn sample_report(now: i64, days: u32) -> Dashboard {
    const HOUR: i64 = 3600;
    let codex = format!(
        r#"{{"rateLimits":{{"primary":{{"usedPercent":42,"windowDurationMins":10080,"resetsAt":{}}},"planType":"pro"}}}}"#,
        now + 4 * time::DAY + 5 * HOUR,
    );
    let claude = format!(
        r#"{{"rate_limits":{{"limits":[{{"kind":"weekly_all","percent":93,"resets_at":{0}}},{{"kind":"session","percent":18,"window_minutes":300,"resets_at":{1}}},{{"kind":"weekly_scoped","percent":31,"resets_at":{0},"scope":{{"model":{{"display_name":"Fable"}}}}}}]}}}}"#,
        now + time::DAY + 3 * HOUR,
        now + 3 * HOUR
    );
    let agy = format!(
        r#"{{"groups":[{{"name":"Gemini Models","buckets":[{{"window":"weekly","remaining_fraction":0.996,"reset_time":{0}}},{{"window":"5h","remaining_fraction":1,"reset_time":{1}}}]}},{{"name":"Claude and GPT models","buckets":[{{"window":"weekly","remaining_fraction":0,"reset_time":{0}}},{{"window":"5h","remaining_fraction":1}}]}}]}}"#,
        now + 5 * time::DAY + 20 * HOUR,
        now + 5 * HOUR - 60
    );
    let read = |text: &str, at, reader: fn(&Value<'_>, i64) -> Vec<Card>| {
        reader(&parse(text.as_bytes()).expect("sample JSON"), at)
    };
    let cards = [
        read(&codex, now - 40, allowance::codex),
        read(&claude, now - 200, allowance::claude_report),
        read(&agy, now - 40, allowance::agy),
    ]
    .concat();
    let mut daily = Vec::new();
    for back in 0..30_u64 {
        // Weekends are quiet, and no two days are alike.
        let at = time::since(now, back as u32 + 1);
        let quiet = matches!(time::day(at).rem_euclid(7), 2 | 3);
        let work = (back * 7919 + 3) % 97 + 12;
        let scale = if quiet { 6_000 } else { 61_000 };
        daily.push((at, Provider::Codex, work * scale));
        if !quiet {
            daily.push((at, Provider::Claude, (work * 31) % 83 * 46_000))
        }
        if back % 6 == 1 {
            daily.push((at, Provider::Acp(Profile::Antigravity), work * 9_000))
        }
    }
    let agy = Provider::Acp(Profile::Antigravity);
    let sum = |provider| -> u64 {
        let counted = |d: &&(i64, Provider, u64)| d.0 >= time::since(now, days) && d.1 == provider;
        daily.iter().filter(counted).map(|d| d.2).sum()
    };
    let part = |provider: Provider, name: &str, percent: u64| {
        let total = sum(provider) / 100 * percent;
        let input = total / 100 * 93;
        let counts = [
            input,
            total - input,
            input / 100 * 81,
            input / 100 * 6,
            total,
        ];
        (format!("{provider} · {name}"), counts)
    };
    let models = vec![
        part(Provider::Codex, "gpt-6.2-sol", 84),
        part(Provider::Claude, "claude-opus-5-6", 71),
        part(Provider::Claude, "claude-haiku-5-5", 29),
        part(Provider::Codex, "gpt-6-luna", 16),
        part(agy, "gemini-4-pro", 100),
    ];
    let total: u64 = models.iter().map(|(_, counts)| counts[4]).sum();
    let part = |name: &str, provider, share: f64| allowance::Part {
        name: name.into(),
        place: String::new(),
        provider,
        tokens: (total as f64 * share) as u64,
        cost: total as f64 * share / 1e6 * 1.15,
        unpriced: false,
    };
    let (codex, claude) = (Some(Provider::Codex), Some(Provider::Claude));
    let parts = [
        vec![
            part("web-sitesi", None, 0.52),
            part("kargo-takip", None, 0.31),
            part("notlar", None, 0.11),
        ],
        vec![
            part("gpt-6.2-sol", codex, 0.55),
            part("claude-opus-5-6", claude, 0.3),
        ],
        vec![
            part("Ödeme ekranındaki gecikme", claude, 0.4),
            part("Kargo takip hatasını düzelt", codex, 0.24),
            part("Haftalık rapor taslağı", codex, 0.08),
        ],
    ];
    Dashboard {
        at: now,
        parts,
        cards,
        split: [Some(total), Some(total - sum(agy)), None, Some(sum(agy))],
        models,
        daily,
        warning: String::new(),
        cost: total as f64 / 1e6 * 1.15,
        unpriced: vec!["gemini-4-pro".into()],
        chats: 0,
    }
}
