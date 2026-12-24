//! Tokens of each day as columns, one part for each assistant.
use crate::lang::text;
use crate::{
    app::Msg,
    busy_line::tokens,
    kit::tip_card,
    layer::focusable,
    theme::{Ink, surface, weight},
    view::{El, provider_name, small},
};
use huddlemux_core::{hud::amount, model::Provider, time};
use iced::{
    Alignment::{Center, End},
    Color,
    Length::{Fill, FillPortion},
    border::Radius,
    font::Weight,
    widget::{Column, Row, button, column, container, row, space, stack, tooltip},
};
use std::collections::BTreeMap;

/// Height of a day that reaches the top line.
const PLOT: f32 = 120.;
/// No column is wider; the rest of its day stays empty.
const BAR: f32 = 24.;
/// Width of the numbers beside the lines.
const AXIS: f32 = 40.;
/// Height of a line of small text, half of which stands over the top line.
const WORDS: f32 = 16.;
/// Between two parts of a column.
const SEAM: f32 = 2.;
/// Days that share one date when there are many. The date stands under the
/// middle one.
const GROUP: usize = 5;

/// What was used on one day, in the order of the assistants.
#[derive(Debug, PartialEq)]
pub(super) struct Day {
    pub at: i64,
    pub parts: Vec<(Provider, u64)>,
}
impl Day {
    pub fn total(&self) -> u64 {
        self.parts
            .iter()
            .fold(0, |sum, part| sum.saturating_add(part.1))
    }
}
/// The last `count` days up to `now`, those without any use as well.
///
/// The report names a day by its first second on the computer that counted.
/// One in another zone has its midnight at another hour, so its day belongs
/// to the day here that has its noon.
pub(super) fn days(daily: &[(i64, Provider, u64)], now: i64, count: u32) -> Vec<Day> {
    let here = |at: i64| time::day(at.saturating_add(time::DAY / 2).min(now));
    let day = |back| {
        let at = time::since(now, back + 1);
        let mut parts = BTreeMap::new();
        for part in daily {
            if part.2 > 0 && here(part.0) == time::day(at) {
                let sum: &mut u64 = parts.entry(part.1).or_default();
                *sum = sum.saturating_add(part.2)
            }
        }
        Day {
            at,
            parts: parts.into_iter().collect(),
        }
    };
    (0..count).rev().map(day).collect()
}
/// The round number the top line stands for: at least `peak`, with a half
/// that is a whole number too.
pub(super) fn top(peak: u64) -> u64 {
    let mut unit = 1_u64;
    loop {
        for tenths in [10, 12, 15, 20, 25, 30, 40, 50, 60, 80] {
            let Some(top) = unit.checked_mul(tenths) else {
                return peak;
            };
            if top % 20 == 0 && top / 10 >= peak {
                return top / 10;
            }
        }
        unit = unit.saturating_mul(10)
    }
}
/// Heights of the parts of a day, from the bottom up. A part never vanishes.
pub(super) fn heights(day: &Day, top: u64) -> Vec<f32> {
    let part = |i: usize, n: u64| {
        let whole = (PLOT * (n as f64 / top as f64) as f32).round();
        let seam = if i > 0 { SEAM } else { 0. };
        (whole - seam).max(if i > 0 { 1. } else { 2. })
    };
    let parts = day.parts.iter().enumerate();
    parts.map(|(i, &(_, n))| part(i, n)).collect()
}
/// Some days next to each other, and the one whose date stands under them.
#[derive(Debug, PartialEq)]
pub(super) struct Dated {
    pub days: usize,
    pub named: Option<usize>,
    /// The right end of a month, where the date of today has no room to stand
    /// under its day.
    pub last: bool,
}
/// Which days have a date: all of a week, and of a month every fifth one,
/// counted back from today.
pub(super) fn dated(count: usize) -> Vec<Dated> {
    let part = |days, named| Dated {
        days,
        named,
        last: false,
    };
    if count <= 7 {
        return (0..count).map(|i| part(1, Some(i))).collect();
    }
    let half = GROUP / 2;
    let rest = count - half - 1;
    let first = rest % GROUP;
    let groups = (first..rest).step_by(GROUP);
    let mut all: Vec<_> = groups.map(|i| part(GROUP, Some(i + half))).collect();
    if first > 0 {
        all.insert(0, part(first, None));
    }
    all.push(Dated {
        last: true,
        ..part(half + 1, Some(count - 1))
    });
    all
}
/// A small area in the colour of an assistant, as in the columns.
pub(super) fn swatch<'a>(provider: Provider, c: Ink) -> El<'a> {
    let tone = c.chart(provider);
    container(space().width(10).height(10))
        .style(move |_| surface(tone, Color::TRANSPARENT, 3.))
        .into()
}
/// An assistant and its number.
pub(super) fn share<'a>(provider: Provider, words: String, c: Ink) -> El<'a> {
    row![
        swatch(provider, c),
        text(provider_name(provider)).size(13).color(c.muted),
        text(words).size(13).font(weight(Weight::Medium))
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}
fn bar<'a>(day: &Day, top: u64, c: Ink) -> El<'a> {
    let last = day.parts.len().saturating_sub(1);
    let parts = day.parts.iter().zip(heights(day, top)).enumerate();
    // The first part stands on the ground, so the last one is drawn first.
    let mut all: Vec<El> = parts
        .map(|(i, (&(provider, _), height))| {
            let tone = c.chart(provider);
            let end = if i == last { 4_f32.min(height) } else { 0. };
            container(space().width(Fill).height(height))
                .style(move |_| {
                    let mut look = surface(tone, Color::TRANSPARENT, 0.);
                    look.border.radius = Radius::new(0.).top_left(end).top_right(end);
                    look
                })
                .into()
        })
        .collect();
    all.reverse();
    Column::with_children(all).spacing(SEAM).into()
}
/// What the pointer reads over a day.
fn reading<'a>(day: &Day, now: i64, c: Ink) -> El<'a> {
    let total = match day.total() {
        0 => "Kullanım yok".into(),
        n => format!("{} token", amount(n)),
    };
    let parts = day.parts.iter().rev();
    let head = column![
        small(super::day_name(day.at, now), c.muted),
        text(total).size(13).font(weight(Weight::Semibold))
    ];
    parts
        .fold(head.spacing(4), |list, &(provider, n)| {
            list.push(share(provider, amount(n), c))
        })
        .into()
}
pub(super) fn chart<'a>(days: &[Day], chosen: i64, now: i64, c: Ink) -> El<'a> {
    let peak = days.iter().map(Day::total).max().unwrap_or(0);
    let top = top(peak);
    let number = |n: u64| container(small(tokens(n), c.muted)).height(WORDS);
    let between = PLOT / 2. - WORDS;
    let axis = column![
        number(top),
        space().height(between),
        number(top / 2),
        space().height(between),
        number(0)
    ]
    .align_x(End)
    .width(AXIS);
    let line = || {
        container(space().width(Fill).height(1))
            .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
    };
    let lines = column![
        space().height(WORDS / 2.),
        line(),
        space().height(PLOT / 2. - 1.),
        line(),
        space().height(PLOT / 2. - 1.),
        line()
    ];
    let gap = if days.len() > 7 { 2. } else { 6. };
    let mut columns = Row::new().spacing(gap);
    for day in days {
        let bar = container(bar(day, top, c)).max_width(BAR);
        let body = container(bar)
            .center_x(Fill)
            .align_bottom(PLOT + 1.)
            .padding(iced::Padding::ZERO.bottom(1));
        let msg = Msg::UsageDay(day.at);
        let on = day.at == chosen;
        let face = button(body)
            .padding([0, 1])
            .width(FillPortion(1))
            .on_press(msg.clone())
            .style(move |_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let alpha = match (on, hot) {
                    (true, _) => 0.75,
                    (_, true) => 0.45,
                    _ => 0.,
                };
                button::Style {
                    background: Some(c.active.scale_alpha(alpha).into()),
                    border: iced::Border {
                        radius: iced::border::top(4),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });
        let day = tip_card(
            focusable(face.into(), msg),
            reading(day, now, c),
            tooltip::Position::Top,
        );
        columns = columns.push(container(day).width(FillPortion(1)))
    }
    let columns = container(columns).padding(iced::Padding::ZERO.top(WORDS / 2.));
    let dates = dated(days.len())
        .into_iter()
        .fold(Row::new().spacing(gap), |dates, part| {
            let width = FillPortion(part.days as u16);
            let Some(day) = part.named.and_then(|i| days.get(i)) else {
                return dates.push(space().width(width));
            };
            let words = if time::day(day.at) == time::day(now) {
                "bugün".to_owned()
            } else {
                super::day_month(day.at)
            };
            let words = container(small(words, c.muted));
            dates.push(if part.last {
                words.align_right(width)
            } else {
                words.center_x(width)
            })
        });
    column![
        row![axis, stack![lines, columns].width(Fill)].spacing(8),
        container(dates).padding(iced::Padding::ZERO.left(AXIS + 8.))
    ]
    .spacing(6)
    .into()
}
