//! What a chat has used: under each answer in a few words, and for the whole chat beside it.
use super::{fact, many, words};
use crate::{
    app::App,
    kit::tip,
    lang::text,
    ledger::Spent,
    theme::{Ink, surface, weight},
    view::{El, line, small},
};
use huddlemux_core::{archive::ledger::Turn, index::Stats, remote::bridge::ledger::FEATURE, time};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    font::Weight,
    widget::{Row, column, container, row, space, tooltip},
};

/// Kinds of tools that are listed. The others are added up.
const TOOLS: usize = 24;

/// "0,42 $". None when no model has a known price.
pub(super) fn price(stats: &Stats) -> Option<String> {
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
/// Round percentages in the middle without claiming a complete hit or miss.
fn cache_label(read: u64, input: u64) -> Option<String> {
    if read == 0 || read > input {
        return None;
    }
    let cache_pct = read as f64 * 100. / input as f64;
    Some(if cache_pct < 1. {
        "<%1 önbellek".into()
    } else if cache_pct > 99. && read != input {
        ">%99 önbellek".into()
    } else {
        format!("%{cache_pct:.0} önbellek")
    })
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
/// What one question used, for a hint.
pub(super) fn about_turn(turn: &Turn) -> Vec<String> {
    let split = split(&turn.stats).map(|(name, n)| format!("{name}: {}", many(n)));
    let mut lines = split.to_vec();
    if turn.stats.sub > 0 {
        lines.push(format!("Alt ajanların payı: {}", many(turn.stats.sub)))
    }
    if turn.tools > 0 {
        lines.push(format!("Araç: {} kez", turn.tools))
    }
    if let Some(price) = price(&turn.stats) {
        lines.push(format!("API fiyatı: {price}"))
    }
    lines
}

impl App {
    pub(super) fn spent_part(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let shares = t.spending();
        let picked = t.spender();
        let sum = crate::app::Tab::spent_by(&shares, picked);
        let (stats, partial) = (&sum.stats, sum.partial);
        let warning = || {
            small(
                crate::lang::pick(
                    "Bazı kayıtlar okunamadı. Kullanım eksik olabilir.",
                    "Some logs could not be read. Usage may be incomplete.",
                ),
                c.gold,
            )
        };
        if stats.tokens.total == 0 && !partial {
            return self.spent_behind(c);
        }
        let folded = self.detail_folded("spent");
        let beside = if partial {
            Some(small(crate::lang::pick("Kısmi", "Partial"), c.gold))
        } else if sum.reads {
            Some(small("Hesaplanıyor…", c.muted))
        } else if folded {
            Some(small(
                format!("{} token", many(stats.tokens.total)),
                c.muted,
            ))
        } else {
            None
        };
        if folded {
            return self.details_section("spent", "Bu sohbette harcanan", beside, space(), c);
        }
        if stats.tokens.total == 0 {
            return self.details_section("spent", "Bu sohbette harcanan", beside, warning(), c);
        }
        let parts = split(stats);
        let cache_n = stats.tokens.read;
        let high = cache_n >= stats.tokens.input.div_ceil(2) && cache_n <= stats.tokens.input;
        let cache_pill = cache_label(cache_n, stats.tokens.input).map(|label| {
            let tone = if high { c.success } else { c.muted };
            let pill = container(small(label, tone))
                .padding([2, 7])
                .style(move |_| surface(tone.scale_alpha(0.13), Color::TRANSPARENT, 999.));
            let note = format!(
                "Girdinin önbellekten okunan payı · {} okuma · {} yazma",
                many(cache_n),
                many(stats.tokens.write)
            );
            tip(pill, note, tooltip::Position::Left)
        });
        let exact = |n| format!("{} token", huddlemux_core::hud::amount(n));
        let total = text(format!("{} token", many(stats.tokens.total)))
            .size(17)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let total = tip(total, exact(stats.tokens.total), tooltip::Position::Left);
        // Wrap the badge as a unit when the total or its translation is long.
        let who = picked.map(|conn| {
            let name = text(crate::view::short_name(conn)).size(13).color(c.muted);
            row![crate::kit::mark(conn.provider(), 15., c), name]
                .spacing(6)
                .align_y(Center)
        });
        let headline = row![who, total, cache_pill]
            .align_y(Center)
            .spacing(10)
            .wrap()
            .vertical_spacing(4);

        let narrow = self.panel_room() < 340.;
        let tiles = parts.into_iter().enumerate().map(|(i, (name, n))| {
            let val_color = if i == 1 && cache_n > 0 && high {
                c.success
            } else {
                c.fg
            };
            let label = text(name).size(12).color(c.muted);
            let value = text(many(n))
                .size(if narrow { 13. } else { 14. })
                .font(weight(Weight::Semibold))
                .color(val_color);
            let tile = column![label, value].align_x(Center).spacing(3);
            let tile = container(tile)
                .width(Fill)
                .align_x(Center)
                .padding([7, if narrow { 3 } else { 6 }])
                .style(move |_| surface(c.sunken, c.edge.scale_alpha(0.55), 7.));
            tip(tile, exact(n), tooltip::Position::Left)
        });
        let strip = Row::with_children(tiles).spacing(6);

        let mut extra_facts: Vec<El<'_>> = Vec::new();
        if let Some(price) = price(stats) {
            let hint = "Bu token’lar API’den alınsaydı tutacağı para. Aboneliğinden kesilmez.";
            let price = tip(words(price, c), hint, tooltip::Position::Left);
            extra_facts.push(fact("API fiyatı", price, c))
        }
        if sum.agents > 0 {
            let main = stats.tokens.total.saturating_sub(stats.sub);
            extra_facts.push(fact(
                "Ana ajan",
                words(format!("{} token", many(main)), c),
                c,
            ));
            let share = format!("{} ajan, {} token", sum.agents, many(stats.sub));
            extra_facts.push(fact("Alt ajanlar", words(share, c), c))
        }
        if sum.seconds > 0 {
            let hint =
                "Asistanın çalıştığı sürelerin toplamı. Senin yazmanı beklediği süre sayılmaz.";
            let time = words(time::elapsed(sum.seconds), c);
            let time = tip(time, hint, tooltip::Position::Left);
            extra_facts.push(fact("Çalışma", time, c))
        }
        let mut body = column![headline, strip, self.assistants(&shares, c)].spacing(8);
        body = body.push(partial.then(warning));
        if !extra_facts.is_empty() {
            body = body
                .push(line(c))
                .push(iced::widget::Column::with_children(extra_facts).spacing(8));
        }
        // It stands last and has its room for as long as the answer runs, so that nothing
        // moves when the first numbers come or the last ones are too old.
        let rates = t.open_attempt().filter(|_| t.live().is_some());
        body = body.push(rates.map(|turn| turn.rates.standing_chart(c)));
        self.details_section("spent", "Bu sohbette harcanan", beside, body, c)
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
        self.details_section("spent", "Bu sohbette harcanan", None, body, c)
    }
    pub(super) fn tools_part(&self, c: Ink) -> Option<El<'_>> {
        let all = self.current().tools_used();
        if all.is_empty() {
            return None;
        }
        let calls: u64 = all.iter().map(|(_, count)| count).sum();
        let count = format!("{} kez", huddlemux_core::hud::amount(calls));
        if self.detail_folded("tools") {
            return self.details_section(
                "tools",
                "Araçlar",
                Some(small(count, c.muted)),
                space(),
                c,
            );
        }
        let shown = all.iter().take(TOOLS);
        let mut chips: Vec<_> = shown.map(|(n, count)| chip(n.clone(), *count, c)).collect();
        let more: u64 = all.iter().skip(TOOLS).map(|(_, n)| n).sum();
        if more > 0 {
            chips.push(chip("Diğer".into(), more, c))
        }
        let chips = Row::with_children(chips).spacing(6).wrap();
        self.details_section(
            "tools",
            "Araçlar",
            Some(small(count, c.muted)),
            chips.vertical_spacing(6),
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::model::Tokens;

    #[test]
    fn incomplete_coverage_is_visible_even_with_no_tokens() {
        let mut a = App::new().0;
        let mut w = crate::testing::Window::of(crate::testing::WINDOW);
        for total in [0, 20] {
            let mut ledger = huddlemux_core::archive::ledger::Ledger {
                whole: true,
                partial_coverage: true,
                ..Default::default()
            };
            ledger.stats.tokens.total = total;
            a.tab().book.told = Some(Box::new(ledger));
            let words = w.read(a.spent_part(a.ink()).unwrap());
            assert!(words.iter().any(|s| s == "Kısmi"));
            assert!(words.iter().any(|s| s.contains("eksik olabilir")));
        }
    }

    #[test]
    fn cache_label_preserves_partial_hits_at_both_ends() {
        assert_eq!(cache_label(0, 0), None);
        assert_eq!(cache_label(15, 10), None);
        for (read, expected) in [
            (1, "<%1 önbellek"),
            (10, "%1 önbellek"),
            (553, "%55 önbellek"),
            (990, "%99 önbellek"),
            (999, ">%99 önbellek"),
            (1000, "%100 önbellek"),
        ] {
            assert_eq!(cache_label(read, 1000).as_deref(), Some(expected));
        }
    }

    fn stats(usd: f64, unpriced: bool) -> Stats {
        Stats {
            tokens: Tokens {
                input: 1_110_000,
                output: 8_000,
                read: 1_000_000,
                write: 100_000,
                total: 1_118_000,
                hour: 0,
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
