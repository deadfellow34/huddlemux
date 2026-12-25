//! What a chat has used: under each answer in a few words, and for the whole chat beside it.
use super::{fact, many, part, words};
use crate::{
    app::App,
    kit::tip,
    ledger::Spent,
    theme::{Ink, surface},
    view::{El, small},
};
use huddlemux_core::{index::Stats, remote::bridge::ledger::FEATURE, time};
use iced::{
    Alignment::Center,
    Color,
    widget::{Row, column, container, row, tooltip},
};

/// Kinds of tools that are listed. The others are added up.
const TOOLS: usize = 24;

/// "0,42 $". None when no model has a known price.
fn price(stats: &Stats) -> Option<String> {
    let known = stats.usd.is_finite() && stats.usd > 0.;
    known.then(|| {
        let cents = format!("{:.2}", stats.usd.max(0.01));
        let (whole, cents) = cents.split_once('.').unwrap_or((&cents, "00"));
        let whole = whole
            .parse()
            .map_or(whole.into(), huddlemux_core::hud::amount);
        // The price of a part is not the price of all.
        let least = if stats.unpriced { "en az " } else { "" };
        format!("{least}{whole},{cents} $")
    })
}
/// What was read anew, what came from the cache or went there, and what was written.
fn split(stats: &Stats) -> [(&'static str, u64); 3] {
    let t = stats.tokens;
    let cache = t.read.saturating_add(t.write);
    [
        ("Giren", t.input.saturating_sub(cache)),
        ("Önbellek", cache),
        ("Çıkan", t.output),
    ]
}
impl Spent {
    /// "245K token · 0,42 $"
    fn sum(&self) -> String {
        let tokens = format!("{} token", many(self.stats.tokens.total));
        match price(&self.stats) {
            Some(price) => format!("{tokens} · {price}"),
            None => tokens,
        }
    }
    fn about(&self) -> String {
        let mut lines = vec!["Bu yanıtta harcanan".to_owned()];
        let split = split(&self.stats).map(|(name, n)| format!("{name}: {}", many(n)));
        lines.extend(split);
        if self.stats.sub > 0 {
            lines.push(format!("Alt ajanların payı: {}", many(self.stats.sub)))
        }
        if self.tools > 0 {
            lines.push(format!("Araç: {} kez", self.tools))
        }
        if price(&self.stats).is_some() {
            lines.push("Tutar API fiyatıyla hesaplandı, aboneliğinden kesilmez.".into())
        }
        lines.join("\n")
    }
    pub(crate) fn words<'a>(&self, c: Ink) -> El<'a> {
        tip(
            small(self.sum(), c.muted),
            self.about(),
            tooltip::Position::Top,
        )
    }
}
fn chip<'a>(name: String, count: u64, c: Ink) -> El<'a> {
    let words = row![
        small(name, c.fg),
        small(format!("×{}", huddlemux_core::hud::amount(count)), c.muted)
    ];
    container(words.spacing(5).align_y(Center))
        .padding([3, 8])
        .style(move |_| surface(c.edge.scale_alpha(0.45), Color::TRANSPARENT, 7.))
        .into()
}
impl App {
    pub(super) fn spent_part(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let told = t.book.told.as_deref();
        let stats = told.map_or(&t.state.stats, |told| &told.stats);
        if stats.tokens.total == 0 {
            return self.spent_behind(c);
        }
        let reads = told.is_some_and(|told| !told.whole);
        let reads = reads.then(|| small("Hesaplanıyor…", c.muted));
        let split = split(stats).map(|(name, n)| format!("{} {}", many(n), name.to_lowercase()));
        let sum = column![
            words(format!("{} token", many(stats.tokens.total)), c),
            small(split.join(", "), c.muted)
        ];
        let mut facts = column![sum.spacing(4)].spacing(9);
        if let Some(price) = price(stats) {
            let hint = "Bu token’lar API’den alınsaydı tutacağı para. Aboneliğinden kesilmez.";
            let price = tip(words(price, c), hint, tooltip::Position::Left);
            facts = facts.push(fact("API fiyatı", price, c))
        }
        let Some(told) = told else {
            return part("Bu sohbette harcanan", reads, facts, c);
        };
        if told.agents > 0 {
            let share = format!("{} ajan, {} token", told.agents, many(stats.sub));
            facts = facts.push(fact("Alt ajanlar", words(share, c), c))
        }
        if told.seconds > 0 {
            let hint =
                "Asistanın çalıştığı sürelerin toplamı. Senin yazmanı beklediği süre sayılmaz.";
            let time = words(time::elapsed(told.seconds), c);
            let time = tip(time, hint, tooltip::Position::Left);
            facts = facts.push(fact("Çalışma", time, c))
        }
        part("Bu sohbette harcanan", reads, facts, c)
    }
    /// An older Ortak on the other computer cannot add it up. That is said, with the way out.
    fn spent_behind(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let kept = t.chat.connection.subscription() && t.chat.id.is_some();
        let link = self.ssh_link().filter(|_| kept && t.ssh.is_some())?;
        if link.knows(FEATURE) {
            return None;
        }
        let why = small(link.behind("harcananı ve araçları sayamıyor"), c.muted);
        let body = column![why, self.update_act(Some(link))].spacing(10);
        part("Bu sohbette harcanan", None, body, c)
    }
    pub(super) fn tools_part(&self, c: Ink) -> Option<El<'_>> {
        let told = self.current().book.told.as_deref()?;
        if told.tools.is_empty() {
            return None;
        }
        let count = format!("{} kez", huddlemux_core::hud::amount(told.calls()));
        let shown = told.tools.iter().take(TOOLS);
        let mut chips: Vec<_> = shown.map(|(n, count)| chip(n.clone(), *count, c)).collect();
        let more: u64 = told.tools.iter().skip(TOOLS).map(|(_, n)| n).sum();
        if more > 0 {
            chips.push(chip("Diğer".into(), more, c))
        }
        let chips = Row::with_children(chips).spacing(6).wrap();
        part(
            "Araçlar",
            Some(small(count, c.muted)),
            chips.vertical_spacing(6),
            c,
        )
    }
    /// #12 Token & tool hotspot breakdown inside the details panel.
    pub(super) fn hotspots_part(&self, c: Ink) -> Option<El<'_>> {
        let told = self.current().book.told.as_deref()?;
        if told.turns.len() < 2 {
            return None;
        }
        let mut ranked: Vec<(usize, u64, u64)> = told
            .turns
            .iter()
            .enumerate()
            .filter(|(_, turn)| turn.stats.tokens.total > 0)
            .map(|(i, turn)| (i + 1, turn.stats.tokens.total, turn.tools))
            .collect();
        if ranked.len() < 2 {
            return None;
        }
        ranked.sort_by_key(|&(_, tokens, _)| std::cmp::Reverse(tokens));
        let max_tok = ranked[0].1.max(1) as f64;
        let total_tok = told.stats.tokens.total.max(1) as f64;
        let rows = ranked.into_iter().take(5).map(|(idx, tok, tools)| {
            let pct = (tok as f64 * 100. / total_tok).round();
            let bar_pct = (tok as f64 * 100. / max_tok).clamp(2., 100.);
            let meta = if tools > 0 {
                format!("{} · %{pct:.0} · {tools} araç", many(tok))
            } else {
                format!("{} · %{pct:.0}", many(tok))
            };
            let head = row![
                small(format!("Tur #{idx}"), c.fg),
                iced::widget::space().width(iced::Length::Fill),
                small(meta, c.muted)
            ]
            .align_y(Center);
            let bar = super::gauge(bar_pct, c.copper, c.edge);
            El::from(column![head, bar].spacing(4))
        });
        let prune = crate::kit::press_small(
            "Ağır turları buda",
            crate::kit::Look::Outline,
            Some(crate::suite::Act::Open(crate::suite::DialogKind::Prune).into()),
        );
        part(
            "Sıcak noktalar",
            Some(small(format!("{} tur", told.turns.len()), c.muted)),
            column![iced::widget::Column::with_children(rows).spacing(8), prune].spacing(10),
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::model::Tokens;

    fn stats(usd: f64, unpriced: bool) -> Stats {
        Stats {
            tokens: Tokens {
                input: 1_110_000,
                output: 8_000,
                read: 1_000_000,
                write: 100_000,
                total: 1_118_000,
            },
            sub: 5_000,
            usd,
            unpriced,
            ..Stats::default()
        }
    }
    #[test]
    fn an_answer_says_what_it_used() {
        let spent = |usd, unpriced| Spent {
            stats: stats(usd, unpriced),
            tools: 14,
        };
        assert_eq!(spent(0.424, false).sum(), "1,1M token · 0,42 $");
        assert_eq!(spent(0.001, false).sum(), "1,1M token · 0,01 $");
        assert_eq!(spent(2298.869, true).sum(), "1,1M token · en az 2.298,87 $");
        assert_eq!(spent(0., true).sum(), "1,1M token");
        let about = spent(0.42, false).about();
        for words in [
            "Giren: 10K",
            "Önbellek: 1,1M",
            "Çıkan: 8K",
            "payı: 5K",
            "Araç: 14 kez",
        ] {
            assert!(about.contains(words), "{words}: {about}");
        }
    }
}
