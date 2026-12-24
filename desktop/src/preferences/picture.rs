//! Ortak itself, small, in the colours of a theme.
use crate::{app::Msg, theme::Ink, view::El};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, FillPortion},
    border::{Radius, left, right},
    widget::{Column, Container, column, container, row, space},
};

pub const HEIGHT: f32 = 80.;
/// Corners of the picture.
pub const CORNER: f32 = 9.;

/// The colours of a theme. With two it follows the system, so half of each is shown.
pub fn picture<'a>(theme: Ink, other: Option<Ink>) -> El<'a> {
    match other {
        Some(other) => row![chat(theme, left(CORNER)), chat(other, right(CORNER))],
        None => row![list(theme, left(CORNER)), chat(theme, right(CORNER))],
    }
    .into()
}
fn paint<'a>(piece: Container<'a, Msg>, fill: Color, line: Color, round: Radius) -> El<'a> {
    let width = if line == Color::TRANSPARENT { 0. } else { 1. };
    let border = Border::default().rounded(round).width(width).color(line);
    let look = container::Style::default().background(fill).border(border);
    piece.style(move |_| look).into()
}
fn piece<'a>(content: impl Into<El<'a>>, fill: Color, round: impl Into<Radius>) -> El<'a> {
    let piece = container(content).padding(4).width(Fill);
    paint(piece, fill, Color::TRANSPARENT, round.into())
}
fn dot<'a>(width: f32, height: f32, tone: Color) -> El<'a> {
    let dot = container(space().width(width).height(height));
    paint(dot, tone, Color::TRANSPARENT, (height / 2.).into())
}
/// A line of text, `part` of ten wide.
fn words<'a>(part: u16, tone: Color) -> El<'a> {
    let line = container(space().width(Fill).height(4)).width(Fill);
    let line = paint(line, tone, Color::TRANSPARENT, 2.into());
    row![
        container(line).width(FillPortion(part)),
        space().width(FillPortion(10 - part))
    ]
    .into()
}
/// The chats, with one of them open.
fn list<'a>(t: Ink, round: Radius) -> El<'a> {
    let rest = t.muted.scale_alpha(0.6);
    let rows = column![
        piece(words(7, rest), Color::TRANSPARENT, 3.),
        piece(words(8, t.fg), t.active, 3.),
        piece(words(5, rest), Color::TRANSPARENT, 3.),
        piece(words(6, rest), Color::TRANSPARENT, 3.)
    ];
    let rows = container(rows.spacing(2)).padding([8, 5]).height(Fill);
    container(paint(rows, t.panel, Color::TRANSPARENT, round))
        .width(FillPortion(3))
        .into()
}
/// A question, its answer and the message box.
fn chat<'a>(t: Ink, round: Radius) -> El<'a> {
    let question = piece(words(9, t.fg.scale_alpha(0.8)), t.active, 4.);
    let question = row![
        space().width(FillPortion(2)),
        container(question).width(FillPortion(3))
    ];
    let answer = Column::new()
        .push(dot(12., 4., t.mint))
        .push(words(9, t.fg.scale_alpha(0.55)))
        .push(words(6, t.fg.scale_alpha(0.55)));
    let writing = row![words(5, t.muted.scale_alpha(0.7)), dot(8., 8., t.send)];
    let writing = container(writing.align_y(Center)).padding([3, 5]);
    let writing = paint(writing, t.layer, t.edge, 5.into());
    let page = column![question, answer.spacing(5), space().height(Fill), writing];
    let page = container(page.spacing(5)).padding([7, 8]).height(Fill);
    container(paint(page, t.bg, Color::TRANSPARENT, round))
        .width(FillPortion(7))
        .into()
}
