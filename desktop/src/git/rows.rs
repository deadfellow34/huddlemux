//! A list whose rows are not all of one height: a commit with a long subject has two lines.
use super::{
    Call,
    list::{LIST, ROW},
};
use crate::{app::Msg, kit::scroll, view::El};
use iced::{
    Length::Fill,
    widget::{Column, space},
};
use std::ops::Range;

/// Height of a row with two lines of words.
pub(super) const TALL: f32 = 47.;
/// Rows beyond the visible ones that are built too.
const SPARE: usize = 6;
/// Width of a letter of a subject, as an average, and of all else in the row.
const LETTER: f32 = 6.7;
const BESIDE: f32 = 100.;

/// The subject does not fit into one line of a list of this width. Measuring each of them would
/// cost more than an empty line now and then.
pub(super) fn long(subject: &str, room: f32) -> bool {
    subject.chars().count() as f32 * LETTER > room - BESIDE
}
/// Where each row begins. The last number is the end of the list.
pub(super) fn tops(heights: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut all = vec![0.];
    let mut end = 0.;
    for height in heights {
        end += height;
        all.push(end)
    }
    all
}
fn window(tops: &[f32], offset: f32, height: f32) -> Range<usize> {
    let count = tops.len().saturating_sub(1);
    let end = tops.last().copied().unwrap_or_default();
    let from = offset.clamp(0., (end - height).max(0.));
    let first = tops.partition_point(|top| *top <= from).saturating_sub(1);
    let last = tops.partition_point(|top| *top < from + height);
    first.saturating_sub(SPARE).min(count)..(last + SPARE).min(count)
}
/// The list at the left of the page. Only the rows in view become widgets.
pub(super) fn rows<'a>(
    tops: &[f32],
    offset: f32,
    height: f32,
    row: impl Fn(usize) -> El<'a>,
) -> El<'a> {
    let shown = window(tops, offset, height);
    let end = tops.last().copied().unwrap_or_default();
    let before = tops.get(shown.start).copied().unwrap_or_default();
    let after = end - tops.get(shown.end).copied().unwrap_or(end);
    let mut list = Column::new().push(space().height(before));
    for i in shown {
        list = list.push(row(i))
    }
    scroll(list.push(space().height(after)).padding([0, 8]))
        .id(LIST)
        .on_scroll(|v| Msg::from(Call::Scrolled(v.absolute_offset().y, v.bounds().height)))
        .width(Fill)
        .height(Fill)
        .into()
}
pub(super) fn height(two: bool) -> f32 {
    if two { TALL } else { ROW }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_two_heights_are_drawn_where_they_belong() {
        let all = tops((0..100).map(|i| height(i % 2 == 0)));
        assert_eq!((all.len(), all[1], all[2]), (101, TALL, TALL + ROW));
        assert_eq!(window(&all, 0., 400.).start, 0);
        let middle = window(&all, all[40], 400.);
        assert!(middle.start <= 40 && middle.start + SPARE == 40);
        assert!(all[middle.end] >= all[40] + 400.);
        // A list that became shorter shows its end.
        assert_eq!(window(&all, 1e6, 400.).end, 100);
        assert_eq!(window(&[0.], 0., 400.), 0..0);
    }
    #[test]
    fn only_a_subject_that_does_not_fit_gets_a_second_line() {
        assert!(!long("Kısa bir iş", 300.));
        let words = "Uzun bir başlık, çünkü neyin neden değiştiğini anlatıyor ve bitmiyor";
        assert!(long(words, 365.) && !long(words, 600.));
    }
}
