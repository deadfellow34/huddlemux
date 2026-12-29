//! The steps between the texts of a turn: a quiet row each. An open row shows
//! what was asked and what came back. That is only for a window of the user:
//! this one, or one that asks for it over SSH. The shared view and the disk
//! never get it (Tool in the core).
use super::{
    deed::{Deed, State},
    hint::about,
};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    bleed::bleed,
    diff,
    fit::fit,
    kit::{ink, scroll},
    motion::Veil,
    navigation::tool,
    open::file_button,
    theme::{Ink, mono, surface},
    turn::{Attempt, Step},
    view::{El, glyph, line, small},
};
use huddlemux_core::{progress::Detail, time};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, Shrink},
    Padding,
    widget::{Column, button, column, container, row, space},
};
use std::ops::Range;

/// Rows shown of a group. The ones before them are behind a line.
const ROWS: usize = 4;
/// The same where every step is open. Each of them can be long.
const FULL: usize = 30;
/// How far the tint of a row reaches over the text column.
pub(super) const SIDE: f32 = 8.;
/// The lane of the icons, and the room between the parts of a row.
pub(super) const LANE: f32 = 16.;
pub(super) const ROOM: f32 = 9.;
/// The lane of the arrows, also of a row that has none.
const ARROW: f32 = 12.;
/// Lines shown of a change, and the height at which an output scrolls.
const LINES: u32 = 60;
const TALL: f32 = 232.;
/// Lines shown of a command next to what it changed.
const HEAD: usize = 3;

/// A row that reacts to the pointer without looking like a button.
pub(super) fn quiet(theme: &iced::Theme, status: button::Status) -> button::Style {
    let c = crate::theme::colors(theme);
    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hot.then(|| c.active.scale_alpha(0.55).into()),
        text_color: c.fg,
        border: Border::default().rounded(8),
        ..Default::default()
    }
}
fn code<'a>(content: &'a str, color: Color) -> El<'a> {
    iced_selection::text(content)
        .size(12.5)
        .line_height(1.5)
        .font(mono())
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(color))
        .into()
}
/// The first lines of a command, and how many follow. Its changes stand above it and say
/// most of what it did.
fn head(input: &str) -> (&str, usize) {
    let input = input.trim_end();
    let mut ends = input.match_indices('\n').map(|(at, _)| at);
    match ends.nth(HEAD - 1) {
        // A line that hides a single one would save nothing.
        Some(at) if input[at + 1..].contains('\n') => {
            (&input[..at], input[at + 1..].lines().count())
        }
        _ => (input, 0),
    }
}
/// The file a step has read.
fn read(s: &Step) -> Option<&str> {
    let reads = matches!(Deed::of(&s.name), Deed::Read | Deed::Look);
    let path = s.input.lines().next()?.trim();
    (reads && !path.is_empty()).then_some(path)
}
/// A row of the text column that can be pressed.
pub(crate) fn pressed<'a>(words: impl Into<El<'a>>, above: f32, msg: Msg) -> El<'a> {
    let row = button(words)
        .padding([above, SIDE])
        .style(quiet)
        .on_press(msg.clone());
    bleed(crate::layer::focusable(row.into(), msg), SIDE)
}
impl Step {
    /// There is something behind the row.
    fn opens(&self) -> bool {
        !(self.input.is_empty()
            && self.output.is_empty()
            && self.reason.is_empty()
            && self.files.is_empty())
    }
    /// Whether that shows. The lines of a change do so by themselves, everything else only
    /// in full, until the user opens or closes it.
    pub fn shown(&self, detail: Detail) -> bool {
        let first = match detail {
            Detail::Full => true,
            Detail::Medium | Detail::High => !self.files.is_empty(),
            Detail::Low => false,
        };
        self.opens() && self.open.unwrap_or(first)
    }
}

impl App {
    /// Steps that followed each other without a word in between.
    pub(super) fn group<'a>(&'a self, a: &'a Attempt, range: Range<usize>, c: Ink) -> El<'a> {
        self.group_in(a, range, self.chat_width(), c)
    }
    pub(super) fn group_in<'a>(
        &'a self,
        a: &'a Attempt,
        range: Range<usize>,
        width: f32,
        c: Ink,
    ) -> El<'a> {
        let steps = &a.steps[range];
        let Some(first) = steps.first() else {
            return space().into();
        };
        // A line that hides a single row would save nothing.
        let most = match self.prefs.detail {
            Detail::Full => FULL,
            _ => ROWS,
        };
        let earlier = if steps.len() > most + 1 {
            steps.len() - most
        } else {
            0
        };
        let mut rows = Column::new().width(Fill).spacing(1);
        let dir = self.chat_dir();
        if earlier > 0 {
            let (sign, words) = if first.whole {
                ("down", "Eski adımları gizle".to_owned())
            } else {
                ("next", format!("Önceki {earlier} adım"))
            };
            let words = row![
                container(glyph(sign, c.muted, 13.)).center_x(LANE),
                text(words).size(13).color(c.muted)
            ]
            .spacing(ROOM)
            .align_y(Center);
            rows = rows.push(pressed(words, 5., Msg::Group(a.id, first.id.clone())))
        }
        let skipped = if first.whole { 0 } else { earlier };
        for step in &steps[skipped..] {
            // Only what begins now comes. A chat that is opened has all of its steps.
            let new = (State::of(step) == State::Going).then_some(step.start);
            rows = rows.push(self.settles(self.step(a, step, &dir, c), 10., Veil(c.bg, 0.), new));
            if step.shown(self.prefs.detail) {
                rows = rows.push(self.behind(a, step, width, c))
            }
        }
        rows.into()
    }
    fn step<'a>(&'a self, a: &'a Attempt, s: &'a Step, dir: &str, c: Ink) -> El<'a> {
        let (deed, state) = (Deed::of(&s.name), State::of(s));
        let tone = match state {
            State::Going => c.provider(a.connection.provider()),
            State::Failed => c.red,
            State::Refused => c.gold,
            State::Done | State::Halted => c.muted,
        };
        let told = match state {
            State::Going | State::Done => None,
            State::Failed => Some(match s.exit.filter(|code| *code != 0) {
                Some(code) => format!("çıkış kodu {code}"),
                None => "başarısız oldu".to_owned(),
            }),
            State::Refused => Some("reddedildi".to_owned()),
            State::Halted => Some("yarıda kaldı".to_owned()),
        };
        let about: El = match about(s, dir) {
            words if words.is_empty() => space().width(Fill).into(),
            words => fit(words)
                .size(12.5)
                .font(mono())
                .beside(13.)
                .color(c.muted)
                .width(Fill)
                .into(),
        };
        let began = (self.prefs.clock && self.prefs.detail >= Detail::High)
            .then(|| crate::clock::step_start(a, s))
            .flatten();
        let seconds = s.seconds.unwrap_or_else(|| s.start.elapsed().as_secs());
        let count =
            |of: fn(&diff::File) -> u32| s.files.iter().map(of).fold(0, u32::saturating_add);
        let (added, removed) = (count(|f| f.added), count(|f| f.removed));
        let says = text(deed.says(state)).size(13).color(c.fg);
        let says = says.wrapping(text::Wrapping::None);
        let words = row![
            glyph(deed.icon(), tone, LANE),
            self.gleams(says, state == State::Going, c),
            about,
            (added.max(removed) > 0).then(|| diff::counts(added, removed, c)),
            began.map(|t| small(t, c.muted)),
            told.map(|t| small(t, tone)),
            (seconds > 0).then(|| small(time::elapsed(seconds), c.muted)),
            if s.opens() {
                glyph(
                    if s.shown(self.prefs.detail) {
                        "down"
                    } else {
                        "next"
                    },
                    c.muted,
                    ARROW,
                )
            } else {
                space().width(ARROW).into()
            }
        ]
        .spacing(ROOM)
        .align_y(Center);
        if !s.opens() {
            return container(words).padding([5, 0]).width(Fill).into();
        }
        pressed(words, 5., Msg::Step(a.id, s.id.clone()))
    }
    /// What was asked and what came back.
    pub(super) fn behind<'a>(&'a self, a: &'a Attempt, s: &'a Step, width: f32, c: Ink) -> El<'a> {
        let inset = LANE + ROOM;
        let mut body = Column::new().width(Fill).spacing(8);
        if !s.reason.is_empty() {
            body = body.push(
                row![
                    glyph("shield", c.gold, 15.),
                    text(&s.reason).size(13).color(c.fg).width(Fill)
                ]
                .spacing(8),
            )
        }
        if !s.files.is_empty() {
            let room = (width - inset).max(1.);
            let open = self.editor().is_some();
            for file in &s.files {
                let shown = s.diff_lines.get(&file.path).copied().unwrap_or(LINES);
                let look = diff::Look {
                    wrap: self.current().wrap,
                    shown,
                    ..diff::Look::new(room)
                };
                let change = |n| Msg::DiffLines(a.id, s.id.clone(), file.path.clone(), n);
                let more = (file.lines() > shown).then(|| change(shown.saturating_add(LINES)));
                body = body.push(diff::step_card(file, look, open, c, more));
                if shown > LINES {
                    body = body.push(crate::kit::press_small(
                        "Farkı katla",
                        crate::kit::Look::Outline,
                        Some(change(0)),
                    ));
                }
            }
        }
        // The cards say what was asked for a change; its reply is worth
        // reading only when it did not work. A command says more than they do.
        let runs = Deed::of(&s.name) == Deed::Run;
        let told = s.files.is_empty() || runs;
        let asked = told && !s.input.is_empty();
        // Whoever opens it wants to see all of it.
        let brief = runs && !s.files.is_empty() && self.prefs.detail != Detail::Full;
        let (input, more) = match s.open {
            None if brief => head(&s.input),
            _ => (&*s.input, 0),
        };
        let came = !s.output.trim_end().is_empty() && (told || State::of(s) == State::Failed);
        if asked || came {
            let asks = asked.then(|| {
                let file = self.editor().and_then(|_| read(s));
                row![
                    container(code(input, c.fg)).padding([8, 0]),
                    file.map(|path| file_button(path, None, c)),
                    tool("copy", "Kopyala", Msg::CopyText(s.input.clone()), c)
                ]
                .spacing(2)
            });
            let asks = asks.map(|row| container(row).padding(Padding::ZERO.left(12).right(2)));
            let rest = (asked && more > 0).then(|| {
                let words = text(format!("{more} satır daha")).size(12.5).color(c.muted);
                let row = pressed(words, 3., Msg::WholeStep(a.id, s.id.clone()));
                container(row).padding(Padding::ZERO.left(12).bottom(6))
            });
            let output = came.then(|| {
                // The line break after the last line is no line of its own.
                let text = container(code(s.output.trim_end(), c.muted)).padding([9, 12]);
                container(scroll(text).height(Shrink)).max_height(TALL)
            });
            body = body.push(
                container(column![
                    asks,
                    rest,
                    (asked && came).then(|| line(c)),
                    output
                ])
                .width(Fill)
                .clip(true)
                .style(move |_| surface(c.sunken, c.edge, 10.)),
            )
        }
        container(body)
            .padding(Padding::ZERO.top(3).bottom(9).left(inset))
            .into()
    }
}
