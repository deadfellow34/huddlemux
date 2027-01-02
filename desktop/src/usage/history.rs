//! What was used: filters, sums, the days and the models.
use super::chart::{chart, days, share};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    busy_line::tokens,
    kit::{self, fold, heading, mark, segmented, sheet, tip},
    layer::focusable,
    theme::{Ink, surface, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{
    allowance::Dashboard,
    connection::{Connection, Profile},
    hud::amount,
    model::Provider,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, FillPortion},
    Padding,
    font::Weight,
    widget::{Column, Row, button, column, container, row, space, tooltip},
};
use std::collections::BTreeMap;

/// Models that are listed at once.
const MODELS: usize = 8;
/// Projects, models or chats that are listed.
const PARTS: usize = 12;
const ANTIGRAVITY: &str = "Antigravity’nin Huddlemux’ta açılmış veya listelenmiş sohbetleri diskteki kaydından sayılır; yalnızca terminalde kalmış oturumlar burada görünmez.";
/// Width of a column of numbers.
const NUMBER: f32 = 76.;

/// Whose history is counted.
#[derive(Clone, Copy, PartialEq)]
struct Source(Option<Connection>);
impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            None => f.write_str("Tüm hesaplar"),
            Some(conn) => conn.fmt(f),
        }
    }
}
/// The report names the assistant in front of the model: "Codex · gpt-6".
pub(super) fn model_name(full: &str) -> (Option<Provider>, &str) {
    let named = Connection::providers().find_map(|provider| {
        let rest = full.strip_prefix(&provider.to_string())?;
        Some((Some(provider), rest.strip_prefix(" · ")?))
    });
    named.unwrap_or((None, full))
}
/// The sum of each assistant over the whole period, the largest first.
pub(super) fn shares(report: &Dashboard) -> Vec<(Provider, u64)> {
    let mut sums = BTreeMap::new();
    for (name, [.., total]) in &report.models {
        if let (Some(provider), _) = model_name(name) {
            let sum: &mut u64 = sums.entry(provider).or_default();
            *sum = sum.saturating_add(*total)
        }
    }
    let mut all: Vec<_> = sums.into_iter().filter(|part| part.1 > 0).collect();
    all.sort_by_key(|part| std::cmp::Reverse(part.1));
    all
}
/// "–" when nothing has a known price, "en az 12,40 $" when something has none.
pub(super) fn price(cost: f64, unpriced: bool) -> String {
    match (cost > 0., unpriced) {
        (false, _) => "–".into(),
        (true, false) => dollars(cost),
        (true, true) => format!("en az {}", dollars(cost)),
    }
}
/// "12,40 $"
pub(super) fn dollars(cost: f64) -> String {
    if cost < 0.01 {
        return "0,01 $’dan az".into();
    }
    let cents = (cost * 100.).round() as u64;
    format!("{},{:02} $", amount(cents / 100), cents % 100)
}

impl App {
    pub(super) fn history(&self, now: i64, c: Ink) -> El<'_> {
        let report = &self.usage.report;
        let state = self
            .usage
            .loading
            .then(|| small("Yeniden sayılıyor…", c.muted));
        let title = row![heading("Kullanılan token", c), space().width(Fill), state];
        let head = column![title, self.filters(c)].spacing(10);
        let shares = shares(report);
        if shares.is_empty() && report.split[0].unwrap_or(0) == 0 {
            let words = if self.usage.filtered() {
                "Bu seçimle kayıt yok. Başka bir model veya bağlantı seç."
            } else if self.usage.days > 0 {
                "Bu dönemde kayıt yok. Daha uzun bir dönem veya bütün projeleri seçebilirsin."
            } else {
                "Henüz kayıt yok. İlk yanıtla birlikte burada sayılmaya başlar."
            };
            let empty = container(small(words, c.muted)).center_x(Fill);
            let empty = sheet([empty.into()], Padding::from([28, 16]), c);
            return column![head, empty].spacing(12).into();
        }
        let whole = column![self.sums(c), split(&shares, c), self.silent(&shares, c)];
        let mut body: Vec<El> = vec![whole.spacing(16).into()];
        if self.usage.days != 1 {
            body.push(self.days(now, c))
        }
        body.push(self.model_table(c));
        if let Some(eff) = self.efficiency_part(c) {
            body.push(eff)
        }
        body.extend(self.where_to(c));
        let foot = self.remarks(c);
        column![head, sheet(body, Padding::from(16), c), foot]
            .spacing(12)
            .into()
    }
    /// #22 Analytics 2.0: cache hit rate and output efficiency per model (zero extra tokens).
    fn efficiency_part(&self, c: Ink) -> Option<El<'_>> {
        let mut all: Vec<_> = self
            .usage
            .report
            .models
            .iter()
            .filter(|(_, [input, _, _, _, total])| *input > 0 && *total > 0)
            .collect();
        if all.is_empty() {
            return None;
        }
        all.sort_by_key(|(_, counts)| std::cmp::Reverse(counts[4]));
        let rows = all
            .into_iter()
            .take(6)
            .map(|(name, [input, output, read, _, total])| {
                let (provider, model) = model_name(name);
                let cache_pct = ((*read as f64) * 100. / (*input as f64)).clamp(0., 100.);
                let out_pct = ((*output as f64) * 100. / (*total as f64)).clamp(0., 100.);
                let sign: El = match provider {
                    Some(p) => mark(p, 14., c),
                    None => space().width(14).into(),
                };
                El::from(
                    row![
                        sign,
                        crate::fit::fit(crate::titles::model(model))
                            .size(12.5)
                            .color(c.fg)
                            .width(Fill),
                        small(format!("Önbellek %{cache_pct:.0}"), c.success),
                        small(format!("Çıktı %{out_pct:.1}"), c.muted),
                    ]
                    .spacing(10)
                    .align_y(Center),
                )
            });
        Some(
            column![
                small(
                    "Model verimliliği (önbellek isabeti & çıktı oranı)",
                    c.muted
                ),
                Column::with_children(rows).spacing(6)
            ]
            .spacing(8)
            .into(),
        )
    }
    /// Why an assistant that is here has no number.
    fn silent<'a>(&self, shares: &[(Provider, u64)], c: Ink) -> Option<El<'a>> {
        if self.usage.filtered() {
            return None;
        }
        let counted = |p: Provider| shares.iter().any(|part| part.0 == p);
        let mut silent: Vec<_> = self.quota_cards().iter().map(|x| x.provider).collect();
        silent.dedup();
        silent.retain(|&p| !counted(p));
        let agy = Provider::Acp(Profile::Antigravity);
        let named = silent
            .iter()
            .filter(|&&p| p != agy)
            .map(Provider::to_string);
        let named = named.collect::<Vec<_>>().join(" ve ");
        let narrow = !self.all && self.current().ssh.is_none();
        let none = (!named.is_empty()).then(|| {
            let place = if narrow { "Bu projede" } else { "Bu dönemde" };
            let all = narrow.then(|| {
                let msg = Msg::Scope(true);
                kit::press("Tüm projeleri göster", kit::Look::Outline, Some(msg))
            });
            let words = small(format!("{place} {named} kaydı yok."), c.muted);
            row![words, all].spacing(12).align_y(Center)
        });
        let agy = silent.contains(&agy).then(|| small(ANTIGRAVITY, c.muted));
        let some = none.is_some() || agy.is_some();
        some.then(|| column![none, agy].spacing(6).into())
    }
    fn filters(&self, c: Ink) -> El<'_> {
        let u = &self.usage;
        let periods = [(1, "Bugün"), (7, "7 gün"), (30, "30 gün"), (0, "Tümü")]
            .map(|(days, title)| (title, u.days == days, Msg::Period(days)));
        let scope = [("Bu proje", false), ("Tüm projeler", true)]
            .map(|(title, all)| (title, self.all == all, Msg::Scope(all)));
        let all = std::iter::once(None).chain(Connection::ALL.iter().copied().map(Some));
        let sources: Vec<_> = all.map(Source).collect();
        let choose = |source: Source| Msg::UsageFilter(source.0);
        let source = kit::pick(sources, Some(Source(u.filter)), choose, c);
        let local = self.current().ssh.is_none();
        let model = (!u.model.is_empty()).then(|| {
            let msg = Msg::UsageModel(String::new());
            let face = button(
                row![
                    text(crate::titles::model(&u.model)).size(13).color(c.fg),
                    glyph("close", c.muted, 12.)
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([6, 10])
            .on_press(msg.clone())
            .style(|theme, status| crate::theme::control(theme, status, true));
            tip(
                focusable(face.into(), msg),
                "Bütün modelleri göster",
                tooltip::Position::Bottom,
            )
        });
        row![
            segmented(periods, c),
            local.then(|| segmented(scope, c)),
            source,
            model
        ]
        .spacing(8)
        .align_y(Center)
        .wrap()
        .vertical_spacing(8)
        .into()
    }
    /// The whole, how it was paid for, and what it would have cost.
    fn sums(&self, c: Ink) -> El<'_> {
        let report = &self.usage.report;
        let tile = |name: &'static str, value: String, size: f32| {
            let value = text(value).size(size).font(weight(Weight::Semibold));
            column![small(name, c.muted), value].spacing(2)
        };
        let [total, rest @ ..] = report.split;
        let total = total.unwrap_or(0);
        let whole = tip(
            tile("Toplam", tokens(total), 24.),
            format!("{} token", amount(total)),
            tooltip::Position::Bottom,
        );
        let mut tiles = Row::new().spacing(32).push(whole);
        // What came over ACP is the number of its assistant below.
        for (name, value) in ["Abonelikle", "API ile"].into_iter().zip(rest) {
            if let Some(n) = value.filter(|&n| n > 0 && n != total) {
                tiles = tiles.push(tip(
                    tile(name, tokens(n), 16.),
                    format!("{} token", amount(n)),
                    tooltip::Position::Bottom,
                ))
            }
        }
        if report.cost > 0. {
            tiles = tiles.push(tip(
                tile("Tahmini API karşılığı", dollars(report.cost), 16.),
                "Aynı kullanım API üzerinden olsaydı yaklaşık bu kadar tutardı. Fatura değildir.",
                tooltip::Position::Bottom,
            ))
        }
        tiles
            .align_y(iced::Alignment::End)
            .wrap()
            .vertical_spacing(12)
            .into()
    }
    fn days(&self, now: i64, c: Ink) -> El<'_> {
        let u = &self.usage;
        let report = &u.report;
        // The report holds the days of the last month, whatever the period.
        let count = if u.days == 0 { 30 } else { u.days };
        let days = days(&report.daily, report.at, count);
        let chosen = u.day.unwrap_or(time::since(report.at, 1));
        let day = days.iter().find(|day| day.at == chosen);
        let told = day.map(|day| {
            let words = match day.total() {
                0 => "kullanım yok".into(),
                n => format!("{} token", tokens(n)),
            };
            let head = text(format!("{}: {words}", super::day_name(day.at, now))).size(13);
            day.parts.iter().fold(
                Row::new().spacing(16).push(head).align_y(Center),
                |line, &(provider, n)| line.push(share(provider, tokens(n), c)),
            )
        });
        let title = (u.days == 0).then(|| small("Son 30 gün", c.muted));
        column![title, chart(&days, chosen, now, c)]
            .push(told.map(|line| line.wrap().vertical_spacing(4)))
            .spacing(12)
            .into()
    }
    fn model_table(&self, c: Ink) -> El<'_> {
        let u = &self.usage;
        let mut all: Vec<_> = u.report.models.iter().collect();
        all.sort_by_key(|(_, counts)| std::cmp::Reverse(counts[4]));
        let cell = |words: String, tone: Color| {
            container(text(words).size(13).color(tone)).align_right(NUMBER)
        };
        let title = |words: &'static str| container(small(words, c.muted)).align_right(NUMBER);
        let head = row![
            container(small("Model", c.muted)).width(Fill),
            title("Girdi"),
            title("Önbellek"),
            title("Çıktı"),
            title("Toplam")
        ]
        .spacing(8)
        .padding([0, 8]);
        let shown = if u.more { all.len() } else { MODELS };
        let mut list = Column::new().push(head).push(space().height(4));
        for (name, [input, output, read, _, total]) in all.iter().take(shown) {
            let (provider, model) = model_name(name);
            // Some programs only tell the sum.
            let told = *input > 0 || *output > 0;
            let number = |n: u64| {
                if told { tokens(n) } else { "–".to_owned() }
            };
            let sign: El = match provider {
                Some(provider) => mark(provider, 15., c),
                None => space().width(15).into(),
            };
            let line = row![
                sign,
                crate::fit::fit(crate::titles::model(model))
                    .size(13.)
                    .color(c.fg)
                    .width(Fill),
                cell(number(*input), c.muted),
                cell(number(*read), c.muted),
                cell(number(*output), c.muted),
                cell(tokens(*total), c.fg)
            ]
            .align_y(Center)
            .height(Fill);
            let line = button(line.spacing(8))
                .width(Fill)
                .height(32)
                .padding([0, 8])
                .style(|theme, status| crate::theme::control(theme, status, false));
            list = list.push(match self.alone(model) {
                Some(msg) => tip(
                    focusable(line.on_press(msg.clone()).into(), msg),
                    format!("{model}\nYalnızca bu modeli göster"),
                    tooltip::Position::Top,
                ),
                None => line.into(),
            })
        }
        let more = (all.len() > MODELS).then(|| {
            let title = if u.more {
                "Daha az göster".to_owned()
            } else {
                format!("Bütün modeller ({})", all.len())
            };
            container(fold(title, u.more, Msg::UsageMore, c)).padding(Padding::ZERO.top(6).left(8))
        });
        // The numbers of a row reach the edge of what is above them.
        let list = crate::bleed::bleed(list.width(Fill).into(), 8.);
        column![list, more].into()
    }
    /// Which projects, models and chats it went to, the dearest first.
    fn where_to(&self, c: Ink) -> Option<El<'_>> {
        let u = &self.usage;
        let [projects, _, chats] = &u.report.parts;
        if chats.is_empty() {
            return None;
        }
        // Over SSH there is only one project, and the models stand above.
        let kinds = [("Projeler", 0), ("Modeller", 1), ("Sohbetler", 2)];
        let kinds = kinds
            .into_iter()
            .filter(|(_, n)| *n != 0 || projects.len() > 1);
        let part = match u.part {
            0 if projects.len() < 2 => 2,
            n => n,
        };
        let choice = segmented(
            kinds.map(|(name, n)| (name, n == part, Msg::UsagePart(n))),
            c,
        );
        let head = row![heading("Nereye gitti", c), space().width(Fill), choice];
        let all = &u.report.parts[part];
        let most = all.iter().map(|p| p.cost).fold(0., f64::max);
        let rows = all.iter().take(PARTS).map(|p| {
            let name = match part {
                1 => crate::titles::model(&p.name).to_string(),
                _ => p.name.clone(),
            };
            let price = price(p.cost, p.unpriced);
            let words = row![
                p.provider.map(|provider| mark(provider, 15., c)),
                crate::fit::own(name).size(13.).color(c.fg).width(Fill),
                small(format!("{} token", tokens(p.tokens)), c.muted),
                container(text(price).size(13)).align_right(NUMBER * 1.5)
            ];
            let filled = if most > 0. { p.cost / most * 1000. } else { 0. };
            let filled = (filled.round() as u16).clamp(1, 1000);
            let bar = |portion: u16, tone: Color| {
                container(space().height(3))
                    .width(FillPortion(portion.max(1)))
                    .style(move |_| surface(tone, Color::TRANSPARENT, 2.))
            };
            let bar = row![bar(filled, c.muted), bar(1001 - filled, Color::TRANSPARENT)];
            let line = column![words.spacing(10).align_y(Center), bar].spacing(5);
            match p.place.is_empty() {
                true => line.into(),
                false => tip(line, p.place.clone(), tooltip::Position::Top),
            }
        });
        let rows = Column::with_children(rows).spacing(10);
        let body = column![head.align_y(Center), rows].spacing(14);
        Some(container(body).padding(Padding::ZERO.top(8)).into())
    }
    /// Counts one model only. A call without a name cannot be looked for by
    /// its name.
    pub(super) fn alone(&self, model: &str) -> Option<Msg> {
        let known = self.usage.model.is_empty() && model != "bilinmiyor";
        known.then(|| Msg::UsageModel(model.to_owned()))
    }
    /// What the numbers do not hold.
    fn remarks(&self, c: Ink) -> El<'_> {
        let report = &self.usage.report;
        let mut words = vec!["Girdi, önbellekten okunanı da içerir.".to_owned()];
        if !report.unpriced.is_empty() {
            let names = report.unpriced.iter().take(4).map(String::as_str);
            let names = names.collect::<Vec<_>>().join(", ");
            let rest = report.unpriced.len().saturating_sub(4);
            let more = if rest > 0 {
                format!(" ve {rest} model daha")
            } else {
                String::new()
            };
            words.push(format!(
                "Fiyatı bilinmediği için tahmine katılmayanlar: {names}{more}."
            ))
        }
        let warning = (!report.warning.is_empty()).then(|| small(report.warning.as_str(), c.gold));
        column![small(words.join(" "), c.muted), warning]
            .spacing(6)
            .into()
    }
}
/// One bar for the whole and the part of each assistant in it, with the names
/// and numbers under it. A single assistant is only named.
fn split<'a>(shares: &[(Provider, u64)], c: Ink) -> El<'a> {
    let sum = shares.iter().map(|part| part.1).max().unwrap_or(1).max(1);
    let bar = shares
        .iter()
        .fold(Row::new().spacing(2), |bar, &(provider, n)| {
            let tone = c.chart(provider);
            // Relative to the largest, so that every part fits a u16.
            let part = (n as f64 / sum as f64 * 10_000.).round().max(1.) as u16;
            let part = container(space().height(8)).width(FillPortion(part));
            bar.push(part.style(move |_| surface(tone, Color::TRANSPARENT, 2.)))
        });
    let names = shares
        .iter()
        .fold(Row::new().spacing(20), |names, &(provider, n)| {
            names.push(share(provider, tokens(n), c))
        });
    let bar = (shares.len() > 1).then_some(bar);
    column![bar, names.wrap().vertical_spacing(6)]
        .spacing(10)
        .into()
}
