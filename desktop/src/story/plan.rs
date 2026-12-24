//! The plan of a turn: what is done, what is being worked on, what comes next.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{fold, ink},
    theme::{Ink, surface, weight},
    turn::Attempt,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, column, container, row},
};

/// Rows of a long plan around the one that is being worked on.
const ROWS: usize = 7;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Done,
    Now,
    Next,
}
/// The core writes the state of a plan's row in front of it.
fn read(row: &str) -> (Mark, &str) {
    for (word, mark) in [
        ("Tamamlandı · ", Mark::Done),
        ("Sürüyor · ", Mark::Now),
        ("Bekliyor · ", Mark::Next),
    ] {
        if let Some(rest) = row.strip_prefix(word) {
            return (mark, rest);
        }
    }
    (Mark::Next, row)
}
/// A row that is not done yet.
pub(super) fn ahead(row: &str) -> bool {
    read(row).0 != Mark::Done
}
/// "3/5"
pub(crate) fn count(a: &Attempt) -> String {
    let done = a.plan.iter().filter(|row| read(row).0 == Mark::Done);
    format!("{}/{}", done.count(), a.plan.len())
}
/// Some rows of the plan. The one that is being worked on has the colour of
/// the assistant while the turn runs.
pub(crate) fn rows(a: &Attempt, first: usize, shown: usize, c: Ink) -> Column<'_, Msg> {
    let live = match a.end {
        None => c.provider(a.connection.provider()),
        Some(_) => c.muted,
    };
    let mut list = Column::new().spacing(6);
    for row in a.plan.iter().skip(first).take(shown) {
        let (mark, words) = read(row);
        let (sign, tone) = match mark {
            Mark::Done => (glyph("check", c.success, 14.), c.muted),
            Mark::Now => (glyph("dot", live, 14.), c.fg),
            Mark::Next => (glyph("circle", c.muted, 14.), c.muted),
        };
        let words = iced_selection::text(words)
            .size(13.5)
            .line_height(1.45)
            .width(Fill)
            .style(ink(tone));
        let sign = container(sign).center_y(20);
        list = list.push(row![sign, words].spacing(10))
    }
    list
}
impl App {
    /// The plan at its place in the turn. A long one shows the part that is
    /// being worked on.
    pub(super) fn plan<'a>(&'a self, a: &'a Attempt, c: Ink) -> El<'a> {
        let head = row![
            glyph("list", c.muted, 15.),
            text("Plan")
                .size(13)
                .font(weight(Weight::Medium))
                .color(c.fg),
            small(count(a), c.muted)
        ]
        .spacing(9)
        .align_y(Center);
        let len = a.plan.len();
        let long = len > ROWS + 1;
        let (first, shown) = if long && !a.whole_plan {
            let state = |mark| move |row: &String| read(row).0 == mark;
            let now = a.plan.iter().position(state(Mark::Now));
            let done = a.plan.iter().filter(|row| state(Mark::Done)(row)).count();
            let first = now.unwrap_or(done).saturating_sub(2).min(len - ROWS);
            (first, ROWS)
        } else {
            (0, len)
        };
        let more = long.then(|| {
            let words = if a.whole_plan {
                "Daha az göster".to_owned()
            } else {
                format!("{len} maddenin tümünü göster")
            };
            fold(words, a.whole_plan, Msg::WholePlan(a.id), c)
        });
        container(column![head, rows(a, first, shown, c), more].spacing(10))
            .width(Fill)
            .padding(Padding::from([12, 14]).bottom(if long { 6. } else { 13. }))
            .style(move |_| surface(Color::TRANSPARENT, c.edge, 10.))
            .into()
    }
}
