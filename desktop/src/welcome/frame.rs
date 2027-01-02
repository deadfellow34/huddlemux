//! The page around a step: the row of steps, the question, and the buttons, which stay at
//! the same place from step to step.
use super::{Act, STEPS, steps::Step};
use crate::{
    app::{App, Msg},
    bleed::bleed,
    kit::{Look, badge, more_below, press, radio, scroll_beside},
    lang::text,
    layer::focusable,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::Fill,
    Padding, Size,
    font::Weight,
    widget::{Column, Row, button, column, container, opaque, row, space, themer},
};

pub(super) const BODY: &str = "welcome-body";
/// The page is no wider and no higher than this, however large the window is.
const PAGE: Size = Size::new(800., 700.);
/// On a large screen it takes a little more, so that it does not look lost there.
const LARGE: Size = Size::new(960., 800.);
/// Below this width the names of the steps have no room side by side.
const NAMES: f32 = 780.;
/// How much of the accent lies under the answer that counts.
pub(super) const PICKED: f32 = 0.11;
/// Below this height the space around the parts gets smaller.
const LOW: f32 = 640.;

impl App {
    pub(crate) fn welcome_page(&self) -> Option<El<'_>> {
        let own = &self.extra.welcome;
        let at = own.step?;
        let step = &STEPS[at];
        let (c, theme) = self.greeting();
        let low = self.height < LOW;
        let large = self.width >= 1800. && self.height >= 1000.;
        let page_size = if large { LARGE } else { PAGE };
        let gap = if low { 14. } else { 24. };
        let title = match (low, large) {
            (true, _) => 21.,
            (_, true) => 30.,
            _ => 26.,
        };
        let head = column![
            text(step.title)
                .size(title)
                .font(weight(Weight::Semibold))
                .color(c.fg),
            text(step.words).size(14).line_height(1.45).color(c.muted)
        ];
        let body = container((step.view)(self, c)).width(Fill);
        let body = scroll_beside(body, 6.).width(Fill);
        let body = more_below(body, BODY, 0., c.bg, c);
        let page = column![
            self.welcome_steps(at, c),
            head.spacing(6),
            container(body).height(Fill),
            self.welcome_bar(at)
        ];
        let page = container(page.spacing(gap))
            .max_width(page_size.width)
            .max_height(page_size.height);
        let sides = if self.width < NAMES { 20. } else { 32. };
        let page = container(page)
            .center(Fill)
            .padding(Padding::from([gap, sides]).bottom(if low { 14. } else { 22. }))
            .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.).color(c.fg));
        Some(themer(theme, opaque(page)).into())
    }
    /// Where the user is. Each step can be gone to at once: nothing depends on the one before.
    fn welcome_steps(&self, at: usize, c: Ink) -> El<'_> {
        let named = self.width >= NAMES;
        let all = STEPS.iter().enumerate();
        let all = all.map(|(i, step)| mark(i, step, at, named, c));
        // The bars begin and end where the words below them do.
        let all = bleed(Row::with_children(all).spacing(6).into(), 2.);
        if named {
            return all;
        }
        let words = format!("{} / {}", at + 1, STEPS.len());
        let words = row![
            small(STEPS[at].name, c.fg),
            space().width(Fill),
            small(words, c.muted)
        ];
        column![all, words].spacing(4).into()
    }
    fn welcome_bar(&self, at: usize) -> El<'_> {
        let own = &self.extra.welcome;
        let go = |title: &'static str, look, act: Act| press(title, look, Some(act.into()));
        let last = at + 1 == STEPS.len();
        let left = match at {
            0 if own.again => None,
            // What was picked is saved and stays.
            0 if own.touched => Some(go("Kapat", Look::Plain, Act::Close)),
            0 => Some(go("Hepsini varsayılan bırak", Look::Plain, Act::Defaults)),
            _ => Some(go("Geri", Look::Plain, Act::Back)),
        };
        // Its words stand on the edge of the page.
        let left = left.map(|left| bleed(left, 8.));
        let leave = match (own.again, last) {
            (true, false) => Some(go("Kapat", Look::Plain, Act::Close)),
            (false, false) => Some(go("Şimdilik geç", Look::Plain, Act::Later)),
            _ => None,
        };
        let next = match (own.again, last) {
            (_, false) => "Devam",
            (true, true) => "Bitti",
            (false, true) => "Başla",
        };
        let next = container(crate::kit::press_wide(
            next,
            Look::Primary,
            Some(Act::Next.into()),
        ));
        row![left, space().width(Fill), leave, next.width(132)]
            .spacing(14)
            .align_y(Center)
            .into()
    }
}
/// One step in the row: a bar that fills up, and its name.
fn mark<'a>(i: usize, step: &'static Step, at: usize, named: bool, c: Ink) -> El<'a> {
    let tone = match i <= at {
        true => c.mint,
        false => c.strong.scale_alpha(0.45),
    };
    let bar = container(space().width(Fill).height(3)).style(move |_| surface(tone, tone, 1.5));
    let ink = if i == at { c.fg } else { c.muted };
    let name = named.then(|| {
        let name = text(step.name).size(12.5).color(ink);
        let bold = weight(if i == at {
            Weight::Semibold
        } else {
            Weight::Normal
        });
        name.font(bold).wrapping(iced::widget::text::Wrapping::None)
    });
    let msg: Msg = Act::Go(i).into();
    let face = button(column![bar, name].spacing(7))
        .width(Fill)
        .padding([6, 2])
        .on_press(msg.clone())
        .style(|theme, status| control(theme, status, false));
    focusable(face.into(), msg)
}
/// One of a few answers that rule each other out, each with a sentence.
pub(super) struct Choice {
    pub on: bool,
    pub sign: &'static str,
    pub title: &'static str,
    pub badge: Option<&'static str>,
    pub words: String,
    /// It asks for care.
    pub loud: bool,
    pub msg: Msg,
}
/// They stand on the page itself. A tint lies only under the one that counts.
pub(super) fn choices<'a>(all: impl IntoIterator<Item = Choice>, c: Ink) -> El<'a> {
    let rows = all.into_iter().map(|one| choice(one, c));
    Column::with_children(rows).spacing(3).into()
}
fn choice<'a>(one: Choice, c: Ink) -> El<'a> {
    let Choice { on, loud, msg, .. } = one;
    let ink = if loud { c.gold } else { c.fg };
    let title = text(one.title)
        .size(14.5)
        .font(weight(Weight::Medium))
        .color(ink);
    let tag = one.badge.map(|words| badge(words, c.fg));
    let title = row![title, tag].spacing(8).align_y(Center);
    let words = column![title, small(one.words, c.muted)].spacing(3);
    let sign = glyph(one.sign, if loud { c.gold } else { c.muted }, 18.);
    let line = row![radio(on, c), sign, words.width(Fill)]
        .spacing(14)
        .align_y(Center);
    let face = button(line)
        .width(Fill)
        .padding([11, 14])
        .on_press(msg.clone())
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let back = match (on, hot) {
                (true, _) => c.mint.scale_alpha(PICKED),
                (_, true) => c.active.scale_alpha(0.6),
                _ => Color::TRANSPARENT,
            };
            button::Style {
                background: Some(back.into()),
                border: Border::default().rounded(10),
                ..Default::default()
            }
        });
    focusable(face.into(), msg)
}
/// Rows on the page itself with a hairline between them, closer together than on the cards
/// of the settings.
pub(super) fn rows<'a>(all: impl IntoIterator<Item = Option<El<'a>>>, c: Ink) -> El<'a> {
    spaced(all.into_iter().flatten(), 10, c)
}
pub(super) fn spaced<'a>(all: impl IntoIterator<Item = El<'a>>, gap: u16, c: Ink) -> El<'a> {
    let mut body = Column::new().width(Fill);
    for (i, item) in all.into_iter().enumerate() {
        let hair = (i > 0).then(|| line(c));
        body = body.push(hair).push(container(item).padding([gap, 0]));
    }
    body.into()
}
/// A row with a button of its own at the end.
pub(super) fn aside<'a>(
    sign: &'static str,
    title: impl Into<String>,
    hint: impl Into<String>,
    act: impl Into<El<'a>>,
    c: Ink,
) -> El<'a> {
    let words = column![
        text(title.into())
            .size(14)
            .font(weight(Weight::Medium))
            .color(c.fg),
        small(hint, c.muted)
    ];
    row![
        container(glyph(sign, c.muted, 18.)).center_x(20),
        words.spacing(2).width(Fill),
        act.into()
    ]
    .spacing(14)
    .align_y(Center)
    .into()
}
