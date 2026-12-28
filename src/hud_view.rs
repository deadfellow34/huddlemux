#[cfg(test)]
use crate::{catalog::Catalog, chat::Chat, hud::estimate, model::Tokens};
use crate::{
    hud::{Hud, count},
    index::Stats,
    paint::*,
    time,
    view::amount,
};
fn money(s: Stats) -> String {
    if s.count == 0 || s.unpriced {
        "—".into()
    } else if s.usd > 0. && s.usd < 0.01 {
        "<$0.01".into()
    } else {
        format!("≈{}{:.2}", '$', s.usd)
    }
}
fn meter(label: &str, percent: Option<f64>, base: &str, n: usize) -> String {
    let Some(p) = percent.filter(|n| (0.0..=100.0).contains(n)) else {
        return style(BOLD, label);
    };
    let color = if label == "Cache" {
        base
    } else if p >= 90. {
        ROSE
    } else if p >= 75. {
        GOLD
    } else {
        base
    };
    let mut bar = String::new();
    if n > 0 {
        let ticks = ((p / 100. * (n * 8) as f64).round() as usize).max(usize::from(p > 0.));
        let mut fill = "█".repeat(ticks / 8);
        if !ticks.is_multiple_of(8) {
            fill.push([' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'][ticks % 8])
        }
        let rest = n.saturating_sub(width(&fill));
        bar = format!(
            "{}{} ",
            style(color, &fill),
            style(EDGE, if percent.is_some() { "░" } else { "·" }.repeat(rest))
        );
    }
    let pct = match percent {
        None => "—".to_owned(),
        Some(_) if p > 0. && p < 1. => "<1%".into(),
        Some(_) if p > 99. && p < 100. => ">99%".into(),
        _ => format!("{p:.0}%"),
    };
    format!(
        "{} {bar}{}",
        style(BOLD, format!("{label:<8}")),
        style(
            if percent.is_some() { color } else { DIM },
            format!("{pct:>4}")
        )
    )
}
pub trait HudView {
    fn chat_rows(&self, w: usize, h: usize) -> Vec<String>;
    fn rows(&self, w: usize) -> Vec<String>;
}
impl HudView for Hud {
    fn chat_rows(&self, w: usize, h: usize) -> Vec<String> {
        if !self.visible {
            return vec![];
        }
        let mut rows = self.rows(w);
        if h < 15 {
            rows.truncate(2);
        }
        rows
    }
    fn rows(&self, w: usize) -> Vec<String> {
        let t = self.stats.tokens;
        let ctx = self.snapshot();
        let bar = if w >= 80 {
            12
        } else if w >= 46 {
            6
        } else {
            3
        };
        let mut lines = vec![format!(
            " {}  {}",
            meter("Context", ctx.percent(), SKY, bar),
            ctx.label(w < 68)
        )];
        if w >= 96 {
            let left = &mut lines[0];
            let room = w.saturating_sub(width(left) + 4);
            left.push_str(&style(
                SKY,
                format!(
                    "   {}",
                    clip(
                        &format!("{} · {} · {}", self.model, self.effort, self.project),
                        room
                    )
                ),
            ));
        }
        for row in huddlemux_core::indicators::rights_for(
            self.connection,
            &self.cards(),
            &self.model,
            time::now(),
        )
        .iter()
        .take(2)
        {
            let detail = if w < 70 {
                row.label.split(" · ").next().unwrap_or("")
            } else {
                &row.label
            };
            let used = if row.used.is_some() && w >= 80 {
                " kullanıldı"
            } else {
                ""
            };
            lines.push(format!(
                " {}{used}  {detail}",
                meter(&row.name, row.used, MINT, bar)
            ));
        }
        let cache = (t.input > 0).then_some(100. * t.read as f64 / t.input as f64);
        let mut summary = format!(" {} {}", meter("Cache", cache, LILAC, bar), count(t.read));
        let n = |x| if w >= 85 { amount(x) } else { count(x) };
        let io = format!(
            " IN {}  OUT {}  Σ {}  API {}",
            n(t.input),
            n(t.output),
            n(t.total),
            money(self.stats)
        );
        if width(&summary) + width(&io) + 2 <= w {
            summary.push_str("  ");
            summary.push_str(&io);
            lines.push(summary)
        } else {
            lines.push(summary);
            lines.push(io)
        }
        if w < 96 {
            lines.push(format!(
                " {} · {} · {}",
                self.model, self.effort, self.project
            ))
        }
        lines.into_iter().map(|l| clip(&l, w)).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_window_before_placeholder_and_scoped_week() {
        let chat = Chat::new(crate::model::Provider::Claude, None).unwrap();
        let mut h = Hud::new(&chat, &Catalog::default());
        let now = time::now();
        let v = crate::json::parse(br#"{"rateLimitType":"five_hour","utilization":0}"#).unwrap();
        h.limits = huddlemux_core::allowance::claude_event(&v, now);
        assert!(h.chat_rows(70, 12)[1].contains("5 saatlik"));
        let v=crate::json::parse(br#"{"rate_limits":{"limits":[{"kind":"weekly_all","percent":87},{"kind":"weekly_scoped","scope":"other","percent":35},{"kind":"session","percent":1}]}}"#).unwrap();
        h.limits = huddlemux_core::allowance::claude_report(&v, now);
        assert!(h.rows(120)[2].contains("Oturum"));
        assert!(h.rows(120)[1].contains("87%"));
        h.connection = huddlemux_core::connection::Connection::LocalAcp(
            huddlemux_core::connection::Profile::Antigravity,
        );
        h.model = "b".into();
        let v=crate::json::parse(br#"{"groups":[{"name":"a","window":"weekly","remaining_fraction":0.2},{"name":"b","buckets":[{"window":"5h","remaining_fraction":1},{"window":"weekly","remaining_fraction":0}]}]}"#).unwrap();
        h.limits = huddlemux_core::allowance::agy(&v, now);
        assert!(h.rows(120)[1].contains("100%"));
        assert!(h.rows(120)[2].contains("  0%"));
    }
    #[test]
    fn a_cache_write_for_an_hour_costs_twice_the_input() {
        let v = crate::json::parse(br#"{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":1000000,"cache_creation":{"ephemeral_5m_input_tokens":400000,"ephemeral_1h_input_tokens":600000}}"#).unwrap();
        let t = Tokens::read(&v, crate::model::Provider::Claude).unwrap();
        assert_eq!((t.write, t.hour), (1_000_000, 600_000));
        // 0.4 of a million for 5 $, 0.6 of a million for 8 $.
        assert!((estimate("claude-opus-5-6", t).unwrap() - 6.8).abs() < 1e-9);
        assert_eq!(
            Tokens::read(&v, crate::model::Provider::Codex)
                .unwrap()
                .hour,
            0
        );
    }
    #[test]
    fn quote_subtracts_cached_tokens_once() {
        let t = Tokens {
            input: 100_000,
            read: 80_000,
            output: 10_000,
            total: 110_000,
            ..Tokens::default()
        };
        assert!((estimate("gpt-6.3-astra", t).unwrap() - 0.592).abs() < 1e-9);
        assert_eq!(estimate("unknown", t), None);
        // The newest models cost what the ones before them did.
        for (new, before, usd) in [
            ("claude-opus-5-6", "claude-opus-5-5", 0.296),
            ("claude-sonnet-5-6", "claude-sonnet-5-5", 0.148),
        ] {
            assert!((estimate(new, t).unwrap() - usd).abs() < 1e-9, "{new}");
            assert_eq!(estimate(new, t), estimate(before, t));
        }
    }
    #[test]
    fn late_usage_cannot_restore_pre_compaction_window() {
        let chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
        let mut hud = Hud::new(&chat, &Catalog::default());
        let before = crate::json::parse(br#"{"last":{"totalTokens":106296},"total":{"totalTokens":210000},"modelContextWindow":258400}"#).unwrap();
        let after = crate::json::parse(br#"{"last":{"totalTokens":22840},"total":{"totalTokens":211000},"modelContextWindow":256000}"#).unwrap();
        hud.codex_usage(&before);
        hud.invalidate();
        hud.codex_usage(&after);
        hud.codex_usage(&before);
        assert_eq!((hud.context, hud.capacity), (Some(22840), Some(256000)));
    }
    #[test]
    fn a_model_that_was_picked_by_its_family_keeps_the_context_when_it_tells_its_name() {
        for picked in ["opus", "opus[1m]", "claude-opus-5-6[1m]", "claude-opus-5-6"] {
            let mut chat = Chat::new(crate::model::Provider::Claude, None).unwrap();
            chat.model = Some(picked.into());
            (chat.context, chat.capacity) = (Some(50_000), Some(1_000_000));
            let mut hud = Hud::new(&chat, &Catalog::default());
            hud.model_changed("claude-opus-5-6".into());
            assert_eq!(hud.model, "claude-opus-5-6");
            let kept = (Some(50_000), Some(1_000_000));
            assert_eq!((hud.context, hud.capacity), kept, "{picked}");
            // Another model counts in another way and has its own window.
            hud.model_changed("claude-sonnet-5-6".into());
            assert_eq!((hud.context, hud.capacity), (None, None));
        }
    }
    #[test]
    fn a_chat_from_the_list_shows_its_context_although_its_agents_used_more() {
        let mut chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
        // The list counts the sub-agents too, and Codex only the chat itself.
        chat.stats.tokens.total = 900_000;
        chat.context = Some(50_000);
        let mut hud = Hud::new(&chat, &Catalog::default());
        let usage = |last: u64, total: u64| {
            let json = format!(
                r#"{{"last":{{"totalTokens":{last},"inputTokens":{last}}},"total":{{"totalTokens":{total},"inputTokens":{total}}},"modelContextWindow":258400}}"#
            );
            json.into_bytes()
        };
        for (last, total) in [(60_000, 210_000), (90_000, 300_000)] {
            hud.codex_usage(&crate::json::parse(&usage(last, total)).unwrap());
            assert_eq!((hud.context, hud.capacity), (Some(last), Some(258_400)));
        }
        // One that comes late still changes nothing.
        hud.codex_usage(&crate::json::parse(&usage(60_000, 210_000)).unwrap());
        assert_eq!(hud.context, Some(90_000));
        assert_eq!(hud.stats.tokens.total, 900_000);
        // Codex says so when the context is full: the sum becomes the size of the window.
        let full = br#"{"last":{"totalTokens":0},"total":{"totalTokens":258400,"inputTokens":0},"modelContextWindow":258400}"#;
        hud.codex_usage(&crate::json::parse(full).unwrap());
        assert_eq!(hud.context, Some(258_400));
        hud.codex_usage(&crate::json::parse(&usage(30_000, 288_400)).unwrap());
        assert_eq!(hud.context, Some(30_000));
    }
    #[test]
    fn repeated_cumulative_counts_and_sizes() {
        let chat = Chat::new(crate::model::Provider::Codex, Some("gpt-6.3-astra".into())).unwrap();
        let mut hud = Hud::new(&chat, &Catalog::default());
        let data=crate::json::parse(br#"{"total":{"inputTokens":100,"outputTokens":20,"cachedInputTokens":80,"totalTokens":120},"last":{"totalTokens":30},"modelContextWindow":100}"#).unwrap();
        hud.codex_usage(&data);
        hud.codex_usage(&data);
        assert_eq!(hud.stats.tokens.total, 120);
        assert_eq!(hud.context, Some(30));
        for w in [30, 52, 65, 80, 92, 120, 180] {
            let rows = hud.rows(w);
            assert!(rows.iter().all(|l| width(l) <= w));
            let s = rows.join("\n");
            for field in [
                "Haftalık",
                "Context",
                "30%",
                "Cache",
                "80%",
                "API",
                "OUT",
                "IN",
            ] {
                assert!(s.contains(field), "{s}")
            }
        }
    }
}
