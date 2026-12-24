use crate::{
    index::{Filter, Report, Session, Stats},
    model::{Provider, clean},
    time,
};
use huddlemux_core::{allowance::kept, quota::Quota};

pub fn clip(text: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    if text.chars().count() > n {
        format!("{}…", text.chars().take(n - 1).collect::<String>())
    } else {
        text.to_owned()
    }
}

pub use crate::hud::amount;
pub fn compact(n: u64) -> String {
    for (scale, label) in [(1_000_000_000, "Mr"), (1_000_000, "Mn"), (1000, "B")] {
        if n >= scale {
            return format!("{:.1}{label}", n as f64 / scale as f64);
        }
    }
    n.to_string()
}
pub fn model<'a>(s: &Session<'a>) -> &'a str {
    if s.log.model.is_empty() {
        "—"
    } else {
        &s.log.model
    }
}
pub fn count(s: &Session<'_>) -> String {
    if s.usage.count == 0 {
        "—".into()
    } else {
        compact(s.usage.tokens.total)
    }
}
pub fn period(days: u32) -> String {
    match days {
        0 => "Tüm kayıtlar".into(),
        1 => "Bugün".into(),
        n => format!("Son {n} gün"),
    }
}

pub fn list(r: &Report<'_>, limit: usize, now: i64, filter: &Filter) -> String {
    if r.sessions.is_empty() {
        return if filter.all {
            "Bu makinedeki tüm konuşmalar · Eşleşen oturum yok.".into()
        } else {
            format!(
                "{}\nBu klasörde eşleşen oturum yok. Tümü için huddlemux list --all yaz.",
                filter.scope()
            )
        };
    }
    let items: Vec<_> = r
        .sessions
        .iter()
        .take(limit)
        .map(|s| (s, r.short_id(&s.log.id)))
        .collect();
    let w = items
        .iter()
        .map(|(_, id)| id.len())
        .max()
        .unwrap_or(8)
        .max(8);
    let mut out = vec![
        format!(
            "HUDDLEMUX   {}   ·   {} oturum",
            filter.scope(),
            r.sessions.len()
        ),
        format!(
            "{:<w$}   ARAÇ     SON     {:<20}  {:<18}  {:>8}   KONU",
            "KİMLİK", "MODEL", "PROJE", "TOKEN"
        ),
    ];
    for (s, id) in items {
        out.push(format!(
            "{id:<w$}   {:<7}  {:<6}  {:<20}  {:<18}  {:>8}   {}",
            s.log.label(),
            time::age(now - s.last),
            clip(model(s), 20),
            clip(&clean(s.log.project()), 18),
            count(s),
            clip(s.label, 80)
        ));
    }
    out.join("\n")
}

pub fn detail(s: &Session<'_>, now: i64) -> String {
    let mut lines = vec![
        s.label.to_string(),
        format!("{}   ·   {}   ·   {}", s.log.label(), model(s), s.log.id),
        format!("Dizin    {}", clean(&s.log.cwd.to_string_lossy())),
        format!(
            "Son kayıt {}  ·  {} alt ajan",
            time::age(now - s.last),
            s.agents
        ),
    ];
    if s.usage.count > 0 {
        let t = s.usage.tokens;
        lines.push(format!(
            "Girdi {}  ·  Çıktı {}  ·  Toplam {}",
            amount(t.input),
            amount(t.output),
            amount(t.total)
        ));
        lines.push(format!(
            "Önbellekten okuma {}  ·  Yazma {}  ·  Alt ajan payı {}",
            amount(t.read),
            amount(t.write),
            amount(s.usage.sub)
        ));
    } else {
        lines.push("Token kaydı yok.".into())
    }
    lines.join("\n")
}

pub fn quotas(r: &Report<'_>, now: i64, filter: Option<Provider>) -> Vec<String> {
    let mut lines = Vec::new();
    for p in Provider::ALL {
        if filter.is_some_and(|f| p != f) {
            continue;
        }
        let q = match p {
            Provider::Acp(_) => continue,
            Provider::Codex => r.codex,
            Provider::Claude => r.claude,
        };
        let q = Quota::newest(q, &kept::read(p));
        let info = q.map_or_else(|| "Kota verisi yok".to_string(), |q| q.summary(now));
        lines.push(format!("{p:<7}  {info}"));
    }
    lines
}

pub fn usage(r: &Report<'_>, days: u32, now: i64, filter: &Filter) -> String {
    let mut out = vec![
        format!("HUDDLEMUX   Kullanım   ·   {}", period(days)),
        filter.scope(),
        String::new(),
    ];
    let row = |name: &str, s: &Stats| {
        let t = s.tokens;
        format!(
            "{:<28} {:>16} {:>14} {:>16} {:>16} {:>16} {:>16}",
            clip(name, 28),
            amount(t.input),
            amount(t.output),
            amount(t.read),
            amount(t.write),
            amount(s.sub),
            amount(t.total)
        )
    };
    if r.total.count > 0 {
        out.push(format!(
            "{:<28} {:>16} {:>14} {:>16} {:>16} {:>16} {:>16}",
            "ARAÇ / MODEL", "GİRDİ", "ÇIKTI", "ÖNB. OKUMA", "ÖNB. YAZMA", "ALT AJAN", "TOPLAM"
        ));
        for (p, stats) in &r.by_provider {
            out.push(row(&p.to_string(), stats));
            for ((_, model), s) in r.by_model.iter().filter(|((kind, _), _)| kind == p) {
                out.push(row(&format!("  {model}"), s));
            }
        }
        out.push(row("Toplam", &r.total));
        out.push(format!(
            "\nSağlayıcı kayıtları {}  ·  Huddlemux API {}",
            amount(r.subscription.tokens.total),
            amount(r.api.tokens.total)
        ));
        out.push("Girdi önbelleği içerir. Alt ajan payı toplama dahildir.".into());
    } else {
        out.push("Bu dönemde eşleşen token kaydı yok.".into())
    }
    if r.sessions
        .iter()
        .any(|s| s.log.connection.profile().is_some())
    {
        out.push(format!(
            "Yerel ACP · {} · yalnızca bildirilen kullanım",
            if r.local.count == 0 {
                "—".into()
            } else {
                amount(r.local.tokens.total)
            }
        ));
    }
    if r.incomplete_split() {
        out.push("Bazı kayıtlarda yalnızca toplam var. Girdi ve çıktı dökümü eksik.".into());
    }
    if filter.api != Some(true) {
        out.push("\nSon bildirilen hesap kotası".into());
        out.extend(quotas(r, now, filter.provider));
    }
    out.join("\n")
}

/// Compact interactive report. The plain CLI report retains all numeric columns.
pub fn chat_usage(r: &Report<'_>, filter: &Filter, now: i64) {
    use crate::{hud::count, paint::*};
    let w = cols();
    let t = r.total.tokens;
    let mut out = vec![
        String::new(),
        format!(
            "  {}   {}    {}",
            style(MINT, "Kullanım"),
            style(BOLD, "Son 7 gün"),
            style(DIM, filter.scope())
        ),
    ];
    let fields = [
        ("IN", t.input, MINT),
        ("OUT", t.output, SKY),
        ("Cache", t.read, LILAC),
        ("Toplam", t.total, BOLD),
    ];
    let mut line = "  ".to_string();
    for (label, n, color) in fields {
        let fragment = format!("{} {}    ", style(DIM, label), style(color, amount(n)));
        if width(&line) + width(&fragment) > w && line.len() > 2 {
            out.push(line);
            line = "  ".into()
        }
        line.push_str(&fragment);
    }
    out.push(line);
    if t.total > 0 {
        out.push(rule(w));
        let size = w.saturating_sub(49).min(28);
        let label = w.saturating_sub(size + 25).min(30);
        let mut models: Vec<_> = r.by_model.iter().collect();
        models.sort_by_key(|(_, s)| std::cmp::Reverse(s.tokens.total));
        for ((p, m), s) in models {
            let pct = s.tokens.total as f64 / t.total as f64;
            let n = ((size as f64 * pct).round() as usize).min(size);
            let color = if *p == Provider::Codex { MINT } else { GOLD };
            out.push(format!(
                "  {} {}  {}{} {:5.1}%  {:>8}",
                style(color, "●"),
                pad(m, label),
                style(color, "━".repeat(n)),
                style(EDGE, "·".repeat(size - n)),
                100. * pct,
                count(s.tokens.total)
            ));
        }
        out.push(style(
            DIM,
            format!(
                "  Asistan {}  ·  Huddlemux API {}  ·  Alt ajan {}",
                count(r.subscription.tokens.total),
                count(r.api.tokens.total),
                count(r.total.sub)
            ),
        ))
    } else {
        out.push(style(DIM, "  Bu dönemde kullanım kaydı yok."))
    }
    if filter.api != Some(true) {
        out.push(rule(w));
        out.extend(
            quotas(r, now, filter.provider)
                .into_iter()
                .map(|s| style(DIM, format!("  {s}"))),
        )
    }
    if let Some(s) = r.warning() {
        out.push(style(GOLD, s))
    }
    print(&out);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn human_numbers() {
        assert_eq!(amount(1002003), "1.002.003");
        assert_eq!(compact(3350000), "3.4Mn");
        assert_eq!(clip("şirket", 4), "şir…");
    }
}
