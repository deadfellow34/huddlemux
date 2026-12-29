//! Shared controls. Views take their inputs, lists, buttons and badges from
//! here, so all of them follow the theme in the same way.
use crate::lang::{Said, say, text};
use crate::{
    app::Msg,
    layer::focusable,
    scroll::Scroll,
    theme::{Ink, RADIUS, colors, raised, surface, weight},
    view::{El, glyph, line, small},
};
use huddlemux_core::{connection::Profile, model::Provider};
use iced::{
    Alignment::Center,
    Border, Color, Length,
    Length::Fill,
    Padding, Shadow, Theme,
    font::Weight,
    overlay::menu,
    widget::{
        Column, Row, TextInput, button, column, container, pick_list, row,
        scrollable::{self, Direction, Scrollbar},
        stack, text_editor, text_input, toggler, tooltip,
    },
};
use std::borrow::Cow;
use std::time::Duration;

/// Width of a scroller and its margin on both sides.
const SCROLLER: f32 = 6.;
const SCROLLER_MARGIN: f32 = 5.;
thread_local! {
    static BOLD_SCROLLBARS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn bold_scrollbars(enabled: bool) {
    BOLD_SCROLLBARS.set(enabled);
}
/// The lane a scrollbar covers. Lists whose rows reach the right edge keep
/// this much padding there.
pub const SCROLL_LANE: f32 = SCROLLER + 2. * SCROLLER_MARGIN;
/// Share of a tone in a fill behind text of the same tone.
pub(crate) const TINT: f32 = 0.14;
const TIP_DELAY: Duration = Duration::from_millis(350);
const TIP_WIDTH: f32 = 380.;

pub fn field<'a>(placeholder: &str, value: &str) -> TextInput<'a, Msg> {
    text_input(&say(placeholder), value)
        .size(14)
        .padding([8, 10])
        .style(field_style)
}
/// A field to search with has a magnifier at its beginning.
pub fn searching<'a>(field: TextInput<'a, Msg>, c: Ink) -> El<'a> {
    let field = field.padding(Padding::from([8, 10]).left(34));
    let sign = container(glyph("search", c.muted, 16.)).center_y(Fill);
    stack![field, sign.padding(Padding::ZERO.left(10))].into()
}
/// An input inside a bar that already has an outline of its own.
pub fn bare_field<'a>(placeholder: &str, value: &str) -> TextInput<'a, Msg> {
    text_input(&say(placeholder), value)
        .size(14)
        .padding([8, 4])
        .style(|theme, status| text_input::Style {
            background: Color::TRANSPARENT.into(),
            border: Border::default(),
            ..field_style(theme, status)
        })
}
/// A small box for more than one line.
pub fn writing<'a>(
    content: &'a text_editor::Content,
    id: &'static str,
    c: Ink,
) -> text_editor::TextEditor<'a, iced::advanced::text::highlighter::PlainText, Msg> {
    text_editor(content)
        .id(id)
        .size(13)
        .padding(8)
        .style(move |_, _| text_editor::Style {
            background: c.layer.into(),
            border: Border::default().rounded(8).width(1).color(c.edge),
            placeholder: c.muted,
            value: c.fg,
            selection: c.mint.scale_alpha(0.24),
        })
}
/// The keys that send a message do this in such a box, the others begin a new line.
/// `enter`: Enter alone sends.
pub fn sends(
    press: text_editor::KeyPress,
    enter: bool,
    msg: Msg,
) -> Option<text_editor::Binding<Msg>> {
    let stroke = crate::composer::habit::stroke(enter, &press.key, press.modifiers);
    if stroke.is_some() && matches!(press.status, text_editor::Status::Focused { .. }) {
        return Some(text_editor::Binding::Custom(msg));
    }
    text_editor::Binding::from_key_press(press)
}
/// A field with its name above it, and below it what is wrong or what it is for.
pub fn labelled<'a>(
    title: &'a str,
    field: TextInput<'a, Msg>,
    wrong: Option<&'a str>,
    c: Ink,
) -> El<'a> {
    let name = text(title).size(12).font(weight(Weight::Medium));
    let field = match wrong {
        Some(_) => field.style(move |theme, status| {
            let look = field_style(theme, status);
            text_input::Style {
                border: look.border.color(c.red),
                ..look
            }
        }),
        None => field,
    };
    let wrong = wrong.map(|why| small(why, c.red));
    column![name.color(c.muted), field, wrong].spacing(6).into()
}
fn field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = colors(theme);
    let (edge, width) = match status {
        text_input::Status::Focused { .. } => (c.mint.scale_alpha(0.7), 1.5),
        text_input::Status::Hovered => (c.strong, 1.),
        _ => (c.edge, 1.),
    };
    text_input::Style {
        background: c.sunken.into(),
        border: Border::default().rounded(RADIUS).width(width).color(edge),
        icon: c.muted,
        placeholder: c.muted,
        value: c.fg,
        selection: c.mint.scale_alpha(0.24),
    }
}

/// One choice out of a list that opens below it.
pub fn pick<'a, T>(all: Vec<T>, chosen: Option<T>, on: impl Fn(T) -> Msg + 'a, c: Ink) -> El<'a>
where
    T: ToString + PartialEq + Clone + 'a,
{
    let all: Vec<_> = all.into_iter().map(Said).collect();
    let selected = chosen
        .as_ref()
        .and_then(|v| all.iter().position(|item| &item.0 == v));
    let labels = all.iter().map(ToString::to_string).collect();
    let on = std::rc::Rc::new(on);
    let click = on.clone();
    let list = pick_list(all.clone(), chosen.map(Said), move |Said(one)| click(one))
        .handle(pick_list::Handle::None)
        .text_size(13)
        .padding(Padding::from([7, 10]).right(32))
        .style(pick_style)
        .menu_style(menu_style);
    let arrow = container(glyph("down", c.muted, 14.)).padding(Padding::ZERO.right(10));
    let face = stack![list, container(arrow).align_right(Fill).center_y(Fill)];
    crate::layer::choice(face.into(), labels, selected, move |i| on(all[i].0.clone()))
}
fn pick_style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let c = colors(theme);
    let edge = match status {
        pick_list::Status::Active => c.edge,
        _ => c.strong,
    };
    pick_list::Style {
        text_color: c.fg,
        placeholder_color: c.muted,
        handle_color: c.muted,
        background: c.sunken.into(),
        border: Border::default().rounded(RADIUS).width(1).color(edge),
    }
}
fn menu_style(theme: &Theme) -> menu::Style {
    let c = colors(theme);
    menu::Style {
        background: c.layer.into(),
        border: Border::default().rounded(RADIUS).width(1).color(c.line()),
        text_color: c.fg,
        selected_text_color: c.fg,
        selected_background: c.active.into(),
        shadow: Shadow::default(),
    }
}

fn thin() -> Scrollbar {
    Scrollbar::new()
        .width(SCROLL_LANE)
        .scroller_width(scroller())
        .margin(0)
}
fn scroller() -> f32 {
    if BOLD_SCROLLBARS.get() { 10. } else { SCROLLER }
}
fn scrolling<'a>(content: impl Into<El<'a>>, direction: Direction) -> Scroll<'a> {
    Scroll::new(content, direction, [SCROLL_LANE, scroller()], scroll_style)
}
/// A vertical list with a thin scroller over its right edge.
pub fn scroll<'a>(content: impl Into<El<'a>>) -> Scroll<'a> {
    scrolling(content, Direction::Vertical(thin()))
}
/// The same scroller in a lane of its own beside the content.
pub fn scroll_beside<'a>(content: impl Into<El<'a>>, gap: f32) -> Scroll<'a> {
    scrolling(content, Direction::Vertical(thin().spacing(gap)))
}
pub fn scroll_sideways<'a>(content: impl Into<El<'a>>) -> Scroll<'a> {
    scrolling(content, Direction::Horizontal(thin()))
}
pub fn scroll_both<'a>(content: impl Into<El<'a>>) -> Scroll<'a> {
    let both = Direction::Both {
        vertical: thin(),
        horizontal: thin(),
    };
    scrolling(content, both)
}
/// A button that lies over the page.
pub fn floating(radius: f32, c: Ink) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let back = match status {
            button::Status::Active | button::Status::Disabled => c.layer,
            _ => c.active,
        };
        let face = raised(back, c.strong.scale_alpha(0.6), radius, true);
        button::Style {
            background: face.background,
            text_color: c.fg,
            border: face.border,
            shadow: face.shadow,
            ..Default::default()
        }
    }
}
/// An overflowing list fades at the bottom and offers a page-down button in
/// its own row when space permits. Content starts `left` from the edge of `name`.
pub fn more_below<'a>(
    list: Scroll<'a>,
    name: &'static str,
    left: f32,
    tone: Color,
    c: Ink,
) -> El<'a> {
    let words = text("Devamı var").size(12.5).font(weight(Weight::Medium));
    let face = row![glyph("down", c.fg, 13.), words.color(c.fg)]
        .spacing(6)
        .align_y(Center);
    let msg = Msg::Further(name);
    // The edge of the list would cut a shadow off.
    let look = move |theme: &Theme, status| button::Style {
        shadow: Default::default(),
        ..floating(13., c)(theme, status)
    };
    let face = button(face)
        .padding(iced::Padding::from([4, 12]).left(9))
        .style(look)
        .on_press(msg.clone());
    let list = list.id(name).into();
    let more = focusable(face.into(), msg);
    crate::fade::fade(list, tone, [left, SCROLL_LANE], Some(more))
}
fn scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let c = colors(theme);
    let (across, down) = match status {
        scrollable::Status::Hovered {
            is_horizontal_scrollbar_hovered,
            is_vertical_scrollbar_hovered,
            ..
        } => (
            is_horizontal_scrollbar_hovered,
            is_vertical_scrollbar_hovered,
        ),
        scrollable::Status::Dragged {
            is_horizontal_scrollbar_dragged,
            is_vertical_scrollbar_dragged,
            ..
        } => (
            is_horizontal_scrollbar_dragged,
            is_vertical_scrollbar_dragged,
        ),
        scrollable::Status::Active { .. } => (false, false),
    };
    // Faint until the pointer is over the list, so it still tells that there
    // is more without drawing the eye.
    let rest = match status {
        _ if BOLD_SCROLLBARS.get() => 1.,
        scrollable::Status::Active { .. } => 0.22,
        _ => 0.5,
    };
    let rail = |hot: bool| scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: if hot {
                c.fg
            } else {
                c.strong.scale_alpha(rest)
            }
            .into(),
            border: Border::default().rounded(SCROLLER / 2.),
        },
    };
    scrollable::Style {
        vertical_rail: rail(down),
        horizontal_rail: rail(across),
        // Where the middle button was pressed, while it pulls the list.
        auto_scroll: scrollable::AutoScroll {
            background: c.layer.into(),
            border: Border::default().rounded(20).width(1).color(c.strong),
            shadow: Default::default(),
            icon: c.fg,
        },
        ..scrollable::default(theme, status)
    }
}

/// A hint on its own card. Bare text over the page is unreadable.
pub fn tip<'a>(
    content: impl Into<El<'a>>,
    hint: impl Into<String>,
    at: tooltip::Position,
) -> El<'a> {
    let hint = crate::view::small_style(text(hint.into()));
    tip_card(content, container(hint).max_width(TIP_WIDTH), at)
}
/// The same card with more than a line of words on it.
pub fn tip_card<'a>(
    content: impl Into<El<'a>>,
    card: impl Into<El<'a>>,
    at: tooltip::Position,
) -> El<'a> {
    tooltip(content, card, at)
        .gap(6)
        .padding(8)
        .delay(TIP_DELAY)
        .style(|theme| {
            let c = colors(theme);
            surface(c.layer, c.line(), RADIUS).color(c.fg)
        })
        .into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one main action of a card or a dialog.
    Primary,
    Outline,
    /// The same on a tinted bar, where a hairline is not seen.
    Raised,
    /// Outline for an action that removes or stops something.
    Danger,
    /// The same where a page has several of them: red only under the pointer.
    Remove,
    /// Words alone, at the end of a heading.
    Plain,
}
fn look_style(look: Look, theme: &Theme, status: button::Status) -> button::Style {
    let c = colors(theme);
    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let off = status == button::Status::Disabled;
    let (fill, ink, edge) = match look {
        Look::Plain if off => (Color::TRANSPARENT, c.muted, Color::TRANSPARENT),
        _ if off => (Color::TRANSPARENT, c.muted, c.edge),
        Look::Primary => {
            let fill = c.send.scale_alpha(match status {
                button::Status::Hovered => 0.90,
                button::Status::Pressed => 0.76,
                _ => 1.,
            });
            // As large as the outlined button beside it.
            (fill, c.bg, fill)
        }
        Look::Outline => (
            if hot { c.active } else { Color::TRANSPARENT },
            c.fg,
            if hot { c.strong } else { c.edge },
        ),
        Look::Raised => (
            if hot { c.active } else { c.layer },
            c.fg,
            if hot { c.strong } else { c.line() },
        ),
        Look::Remove if !hot => (Color::TRANSPARENT, c.fg, c.edge),
        Look::Plain => (
            if hot { c.active } else { Color::TRANSPARENT },
            if hot { c.fg } else { c.muted },
            Color::TRANSPARENT,
        ),
        Look::Danger | Look::Remove => (
            c.red.scale_alpha(if hot { TINT } else { 0. }),
            c.red,
            c.red.scale_alpha(if hot { 0.8 } else { 0.45 }),
        ),
    };
    button::Style {
        background: Some(fill.into()),
        text_color: ink,
        border: Border::default().rounded(RADIUS).width(1).color(edge),
        ..Default::default()
    }
}
/// A button with a look; without a message it is drawn disabled.
pub fn press<'a>(title: impl Into<String>, look: Look, msg: Option<Msg>) -> El<'a> {
    let pad = if look == Look::Plain { [4, 8] } else { [7, 12] };
    wide_press(title.into(), Length::Shrink, pad, look, msg)
}
/// The same over the whole width of its place.
pub fn press_wide<'a>(title: impl Into<String>, look: Look, msg: Option<Msg>) -> El<'a> {
    wide_press(title.into(), Length::Fill, [8, 12], look, msg)
}
/// The same for a bar between lines of code, which is lower than a button.
pub fn press_small<'a>(title: impl Into<String>, look: Look, msg: Option<Msg>) -> El<'a> {
    wide_press(title.into(), Length::Shrink, [4, 10], look, msg)
}
/// A button whose title changes. It keeps the width that `widest` needs.
pub fn press_as<'a>(title: String, widest: &str, look: Look, msg: Option<Msg>) -> El<'a> {
    let width = crate::fit::measure(widest, 13., weight(Weight::Medium)).ceil();
    wide_press(title, width.into(), [7, 12], look, msg)
}
fn wide_press<'a>(
    title: String,
    width: Length,
    pad: [u16; 2],
    look: Look,
    msg: Option<Msg>,
) -> El<'a> {
    let face = button(
        text(title)
            .size(13)
            .font(weight(Weight::Medium))
            .width(width)
            .center()
            .wrapping(text::Wrapping::None),
    )
    .padding(pad)
    .style(move |theme, status| look_style(look, theme, status))
    .on_press_maybe(msg.clone());
    match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    }
}

/// One choice out of a few, all in view. Where they do not fit side by side, they take a second
/// line.
pub fn segmented<'a>(options: impl IntoIterator<Item = (&'a str, bool, Msg)>, c: Ink) -> El<'a> {
    segments(options.into_iter().map(segment), c)
}
/// The same for the head of a card.
pub fn segmented_small<'a>(
    options: impl IntoIterator<Item = (&'a str, bool, Msg)>,
    c: Ink,
) -> El<'a> {
    let small = |option| sized_segment(option, 12., [2, 8]);
    segments(options.into_iter().map(small), c)
}
fn segments<'a>(options: impl Iterator<Item = El<'a>>, c: Ink) -> El<'a> {
    let bar = Row::with_children(options).spacing(2);
    container(bar.wrap())
        .padding(2)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}

fn segment<'a>(option: (&'a str, bool, Msg)) -> El<'a> {
    sized_segment(option, 13., [5, 11])
}
fn sized_segment<'a>(
    (title, chosen, msg): (&'a str, bool, Msg),
    size: f32,
    pad: [u16; 2],
) -> El<'a> {
    let face = button(text(title).size(size).wrapping(text::Wrapping::None))
        .padding(pad)
        .style(move |theme, status| {
            let c = colors(theme);
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if chosen {
                        c.active
                    } else if hot {
                        c.layer
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: if chosen {
                    c.mint
                } else if hot {
                    c.fg
                } else {
                    c.muted
                },
                border: Border::default().rounded(6).width(1).color(if chosen {
                    c.strong.scale_alpha(0.6)
                } else {
                    Color::TRANSPARENT
                }),
                ..Default::default()
            }
        })
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// The same choice where it does not fit on one line.
pub fn pills<'a>(options: impl IntoIterator<Item = (&'a str, bool, Msg)>, c: Ink) -> El<'a> {
    let rows = Row::with_children(options.into_iter().map(segment)).spacing(2);
    container(rows.wrap().vertical_spacing(2))
        .padding(2)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}

/// One of several that can be on together, such as the days of a week. Whether it is on is
/// seen at once, and not only by the colour of its words.
pub fn chip<'a>(title: impl Into<String>, on: bool, msg: Msg, c: Ink) -> El<'a> {
    let words = text(title.into()).size(12.5).font(weight(match on {
        true => Weight::Semibold,
        false => Weight::Medium,
    }));
    let face = button(words.wrapping(text::Wrapping::None))
        .padding([4, 10])
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (fill, ink, edge) = match (on, hot) {
                (true, _) => (c.mint.scale_alpha(0.2), c.mint, c.mint.scale_alpha(0.75)),
                (false, true) => (c.active, c.fg, c.strong),
                (false, false) => (Color::TRANSPARENT, c.muted, c.strong.scale_alpha(0.6)),
            };
            button::Style {
                background: Some(fill.into()),
                text_color: ink,
                border: Border::default().rounded(13).width(1).color(edge),
                ..Default::default()
            }
        })
        .on_press(msg.clone());
    focusable(face.into(), msg)
}

/// One setting: its name and what it does on the left, the control on the right.
pub fn setting<'a>(
    title: impl Into<String>,
    hint: impl Into<String>,
    control: impl Into<El<'a>>,
    c: Ink,
) -> El<'a> {
    setting_in(c.fg, title, hint, control, c)
}
/// The same with the name in another ink, for one that has no effect now.
pub fn setting_in<'a>(
    ink: Color,
    title: impl Into<String>,
    hint: impl Into<String>,
    control: impl Into<El<'a>>,
    c: Ink,
) -> El<'a> {
    let (title, hint) = (title.into(), hint.into());
    let words = column![
        text(title.clone())
            .size(14)
            .font(weight(Weight::Medium))
            .color(ink),
        (!hint.is_empty()).then(|| small(hint.clone(), c.muted))
    ];
    let row = row![words.spacing(3).width(Fill), control.into()]
        .spacing(24)
        .align_y(Center);
    crate::preferences::named(title, hint, row)
}
/// Settings that belong together, on one card under their name.
pub fn group<'a>(title: &'a str, rows: impl IntoIterator<Item = Option<El<'a>>>, c: Ink) -> El<'a> {
    let card = sheet(rows.into_iter().flatten(), Padding::from([12, 14]), c);
    column![heading(title, c), card].spacing(8).into()
}
/// The name of a card of settings.
pub fn heading<'a>(title: impl Into<String>, c: Ink) -> El<'a> {
    let title = text(title.into()).size(13);
    title.font(weight(Weight::Semibold)).color(c.muted).into()
}
/// Rows on one card with hairlines between them. `inset` is around each row.
pub fn sheet<'a>(rows: impl IntoIterator<Item = El<'a>>, inset: Padding, c: Ink) -> El<'a> {
    let mut body = Column::new();
    for (i, item) in rows.into_iter().enumerate() {
        if i > 0 {
            body = body.push(line(c))
        }
        body = body.push(container(item).padding(inset))
    }
    container(body)
        .width(Fill)
        .style(move |_| surface(c.layer, c.edge, 12.))
        .into()
}
/// The line over a part that is shown when it is pressed.
pub fn fold<'a>(title: impl Into<String>, open: bool, msg: Msg, c: Ink) -> El<'a> {
    let sign = glyph(if open { "down" } else { "next" }, c.muted, 13.);
    let face = button(row![sign, small(title, c.muted)].spacing(6).align_y(Center))
        .padding([4, 6])
        .on_press(msg.clone())
        .style(|theme, status| crate::theme::control(theme, status, false));
    // The words stand on the edge of what is above them.
    crate::bleed::bleed(focusable(face.into(), msg), 6.)
}
/// On or off.
pub fn switch<'a>(on: bool, msg: Msg, c: Ink) -> El<'a> {
    knob(on, Some(msg), c)
}
/// A switch that has no effect now. It only tells how it stands.
pub fn still<'a>(on: bool, c: Ink) -> El<'a> {
    knob(on, None, c)
}
fn knob<'a>(on: bool, msg: Option<Msg>, c: Ink) -> El<'a> {
    // iced starts a freshly built toggler with Disabled until the first
    // redraw, even when the control already accepts input.
    let still = msg.is_none();
    let switch = toggler(on)
        .size(20)
        .on_toggle_maybe(msg.clone().map(|msg| move |_| msg.clone()))
        .style(move |theme, status| {
            let hot = matches!(status, toggler::Status::Hovered { .. });
            let (track, edge, knob) = if still {
                (c.sunken, c.edge, if on { c.strong } else { c.edge })
            } else if on {
                (
                    if hot {
                        c.mint.scale_alpha(0.85)
                    } else {
                        c.mint
                    },
                    c.mint,
                    c.bg,
                )
            } else {
                (c.sunken, if hot { c.muted } else { c.strong }, c.muted)
            };
            toggler::Style {
                background: track.into(),
                background_border_width: 1.,
                background_border_color: edge,
                foreground: knob.into(),
                foreground_border_width: 0.,
                foreground_border_color: Color::TRANSPARENT,
                ..toggler::default(theme, status)
            }
        })
        .into();
    match msg {
        Some(action) => focusable(switch, action),
        None => switch,
    }
}
/// A number between two buttons. A button without a message is at its end.
pub fn stepper<'a>(value: String, less: Option<Msg>, more: Option<Msg>, c: Ink) -> El<'a> {
    let side = |name: &'static str, msg: Option<Msg>| -> El<'a> {
        let tone = if msg.is_some() { c.fg } else { c.muted };
        let face = button(container(glyph(name, tone, 14.)).center(26))
            .padding(0)
            .style(|theme, status| crate::theme::control(theme, status, false))
            .on_press_maybe(msg.clone());
        match msg {
            Some(msg) => focusable(face.into(), msg),
            None => face.into(),
        }
    };
    let value = container(text(value).size(13).color(c.fg)).center_x(52);
    let bar = row![side("minus", less), value, side("plus", more)].align_y(Center);
    container(bar)
        .padding(2)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}

/// A small light that says that something is on.
pub fn lamp<'a>(tone: Color) -> El<'a> {
    const SIDE: f32 = 7.;
    container(None::<El<'a>>)
        .width(SIDE)
        .height(SIDE)
        .style(move |_| surface(tone, tone, SIDE / 2.))
        .into()
}
/// One or two words on a tint of their colour.
pub fn badge<'a>(title: impl Into<String>, tone: Color) -> El<'a> {
    container(small(title, tone))
        .padding([1, 7])
        .style(move |_| surface(tone.scale_alpha(TINT), Color::TRANSPARENT, 6.))
        .into()
}

/// Words that stand out from the page, on a tint of their colour. They can be
/// selected: what went wrong is often passed on.
pub fn notice<'a>(sign: &'static str, tone: Color, words: impl Into<String>, c: Ink) -> El<'a> {
    let words = iced_selection::text(say(&words.into()).into_owned())
        .size(13)
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(c.fg))
        .width(Fill);
    let sign = container(glyph(sign, tone, 15.)).padding(Padding::ZERO.top(1));
    container(row![sign, words].spacing(10))
        .padding([10, 12])
        .width(Fill)
        .style(move |_| surface(tone.scale_alpha(0.09), tone.scale_alpha(0.32), RADIUS))
        .into()
}
/// The middle of a page when there is nothing to list.
pub fn empty<'a>(
    sign: &str,
    title: &'a str,
    more: impl Into<Cow<'a, str>>,
    action: Option<El<'a>>,
    c: Ink,
) -> El<'a> {
    blank(glyph(sign, c.muted, 26.), title, more, action, c)
}
/// The same under a sign of another colour.
pub fn blank<'a>(
    sign: El<'a>,
    title: &'a str,
    more: impl Into<Cow<'a, str>>,
    action: Option<El<'a>>,
    c: Ink,
) -> El<'a> {
    let more = more.into();
    let more = (!more.is_empty()).then(|| {
        text(more)
            .size(13)
            .line_height(1.5)
            .color(c.muted)
            .center()
            .width(Fill)
    });
    let title = text(title)
        .size(16)
        .line_height(1.4)
        .color(c.fg)
        .center()
        .width(Fill);
    let action = action.map(|a| container(a).padding(Padding::ZERO.top(6)));
    let words = column![sign, title, more, action];
    container(words.spacing(9).align_x(Center).max_width(430))
        .center(Fill)
        .padding(20)
        .into()
}
/// What a numbered step has besides its words.
pub enum Act<'a> {
    None,
    Beside(El<'a>),
    Below(El<'a>),
}
/// Numbered steps, for what has to be done in this order.
pub fn steps<'a>(all: impl IntoIterator<Item = (&'a str, Act<'a>)>, c: Ink) -> El<'a> {
    let all = all.into_iter().enumerate();
    all.fold(Column::new().spacing(10), |list, (i, (words, act))| {
        let number = container(small((i + 1).to_string(), c.muted))
            .center(20)
            .style(move |_| surface(c.sunken, c.edge, 10.));
        let (beside, below) = match act {
            Act::None => (None, None),
            Act::Beside(act) => (Some(act), None),
            Act::Below(act) => (None, Some(act)),
        };
        let words = text(words).size(13).color(c.fg);
        // The number belongs to the first line, the button to all of them.
        let words = container(words).padding(Padding::ZERO.top(1.5)).width(Fill);
        let words = row![number, words].spacing(10).width(Fill);
        let line = row![words, beside].spacing(10).align_y(Center);
        // Under the words, not under the number.
        let below = below.map(|act| container(act).padding(Padding::ZERO.left(30)));
        list.push(column![line, below].spacing(8))
    })
    .into()
}
/// A command to type in a terminal.
pub fn command<'a>(line: impl Into<String>, wide: bool, c: Ink) -> El<'a> {
    copied(line, "Komutu kopyala", wide, c)
}
/// Words to take somewhere else, with a button that copies them. A `wide`
/// line takes all the room and goes on below.
pub fn copied<'a>(line: impl Into<String>, hint: &'a str, wide: bool, c: Ink) -> El<'a> {
    let line = line.into();
    let words = iced_selection::text(line.clone())
        .size(13)
        .font(crate::theme::mono())
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(c.fg));
    let words = if wide { words.width(Fill) } else { words };
    let msg = Msg::CopyText(line);
    let face = button(glyph("copy", c.muted, 14.))
        .padding(9)
        .on_press(msg.clone())
        .style(|theme, status| crate::theme::control(theme, status, false));
    let copy = tip(focusable(face.into(), msg), hint, tooltip::Position::Top);
    let pad = if wide { [7, 6] } else { [3, 4] };
    container(row![words, copy].spacing(6).align_y(Center))
        .padding(Padding::from(pad).left(10))
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}

/// Side of a tick box and of a radio button.
const TICK: f32 = 16.;
/// A tick box; without a sign it is empty. `quiet` is for lists in which most
/// boxes are ticked.
pub fn tick<'a>(sign: Option<&'static str>, quiet: bool, c: Ink) -> El<'a> {
    let fill = if quiet { c.muted } else { c.mint };
    let on = sign.is_some();
    container(sign.map(|name| crate::glyphs::drawn(name, c.bg, 12., 3.4)))
        .center(TICK)
        .style(move |_| {
            if on {
                surface(fill, fill, 4.5)
            } else {
                surface(Color::TRANSPARENT, c.strong, 4.5)
            }
        })
        .into()
}
/// One of several choices that rule each other out.
pub fn radio<'a>(on: bool, c: Ink) -> El<'a> {
    container(None::<El<'a>>)
        .width(TICK)
        .height(TICK)
        .style(move |_| {
            let (color, width) = if on { (c.mint, 5) } else { (c.strong, 1) };
            let edge = Border::default().rounded(TICK / 2.);
            container::Style::default().border(edge.color(color).width(width))
        })
        .into()
}

/// A ring that is filled as far as `part` says, from the top and clockwise.
pub fn ring<'a>(part: f32, tone: Color, track: Color, size: f32) -> El<'a> {
    const ROUND: f32 = 2. * std::f32::consts::PI * 8.;
    let filled = part.clamp(0., 1.) * ROUND;
    let arc =
        format!(r#" stroke-dasharray="{filled:.1} {ROUND:.1}" transform="rotate(-90 10 10)""#);
    let circle = |cut: &str, color| {
        let drawing = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="8" stroke="#000" stroke-width="2.6"{cut}/></svg>"##
        );
        crate::glyphs::sign(drawing, color, size)
    };
    stack![circle("", track), circle(&arc, tone)].into()
}

/// Key caps of a shortcut, written as in the table of shortcuts.
pub fn keys<'a>(combo: &str, c: Ink) -> El<'a> {
    crate::shortcuts::caps(combo)
        .fold(Row::new().spacing(4).align_y(Center), |caps, key| {
            caps.push(
                container(small(key.to_owned(), c.muted))
                    // A full stop alone would make a very thin key.
                    .padding([1, if key.len() == 1 { 7 } else { 6 }])
                    .style(move |_| surface(c.sunken, c.edge, 5.)),
            )
        })
        .into()
}

/// Selectable text in one colour.
pub fn ink(color: Color) -> impl Fn(&Theme) -> iced_selection::text::Style {
    move |theme| iced_selection::text::Style {
        color: Some(color),
        ..iced_selection::text::default(theme)
    }
}

/// The line mark of an assistant. Drawn for Ortak, not taken from a vendor.
pub fn mark<'a>(provider: Provider, size: f32, c: Ink) -> El<'a> {
    mark_in(provider, size, c.provider(provider))
}
pub fn mark_in<'a>(provider: Provider, size: f32, color: Color) -> El<'a> {
    let name = match provider {
        Provider::Codex => "codex",
        Provider::Claude => "spark",
        Provider::Acp(Profile::Antigravity) => "arc",
        Provider::Acp(Profile::OpenCode) => "frame",
        Provider::Acp(Profile::Copilot) => "goggles",
    };
    glyph(name, color, size)
}
