//! The colours of the window and how its few parts look: words on dark glass, one orange, and
//! red for what is wrong or takes something away.
use iced::{
    Background, Border, Color, Theme,
    border::Radius,
    font::{Family, Font, Weight},
    widget::{button, container, progress_bar, scrollable},
};

/// What stands there until the picture is drawn. The picture is just as dark at its corners.
pub const GROUND: Color = rgb(0x070605);
pub const TEXT: Color = rgb(0xFFF8F0);
pub const QUIET: Color = rgb(0xD9CEC3);
pub const ORANGE: Color = rgb(0xFF8A35);
/// Only for signs. Words beside them stay as light as the others.
pub const RED: Color = rgb(0xFF6B5A);
/// On the orange button, and on the red one.
const ON_FIRE: Color = rgb(0x210D02);
const ON_RED: Color = Color::WHITE;

const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

/// It is dark, so Windows draws a dark title bar as well.
pub fn window() -> Theme {
    let palette = iced::theme::Palette {
        background: GROUND,
        text: TEXT,
        primary: ORANGE,
        success: ORANGE,
        warning: ORANGE,
        danger: RED,
    };
    Theme::custom("Huddlemux Kurulumu".to_owned(), palette)
}

pub fn font(weight: Weight) -> Font {
    Font {
        family: Family::Name("Inter"),
        weight,
        ..Font::DEFAULT
    }
}

/// Around what the keyboard is on.
fn ring(on: bool, radius: f32) -> Border {
    Border {
        color: if on { TEXT } else { Color::TRANSPARENT },
        width: if on { 1.5 } else { 0.0 },
        radius: Radius::from(radius),
    }
}

pub fn around(_: &Theme) -> container::Style {
    container::Style::default().border(ring(true, 18.0))
}

/// Words that can be pressed.
pub fn plain(focus: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: None,
        text_color: match status {
            button::Status::Hovered | button::Status::Pressed => TEXT,
            _ => QUIET,
        },
        border: ring(focus, 8.0),
        ..Default::default()
    }
}
/// One line in a list.
pub fn line(on: bool, focus: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| button::Style {
        text_color: match on {
            true => TEXT,
            false => plain(false)(theme, status).text_color,
        },
        ..plain(focus)(theme, status)
    }
}
/// The one button. Its body is in the picture, here is only what the mouse changes on it.
pub fn primary(red: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Color::WHITE.scale_alpha(0.14)),
            button::Status::Pressed => Some(Color::BLACK.scale_alpha(0.14)),
            _ => None,
        }
        .map(Background::Color),
        text_color: if red { ON_RED } else { ON_FIRE },
        border: Border::default().rounded(14.0),
        ..Default::default()
    }
}

pub fn progress(_: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: TEXT.scale_alpha(0.16).into(),
        bar: ORANGE.into(),
        border: Border::default().rounded(1.5),
    }
}

pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let alpha = match status {
        scrollable::Status::Active { .. } => 0.22,
        _ => 0.5,
    };
    style.vertical_rail.background = None;
    style.vertical_rail.border = Border::default();
    style.vertical_rail.scroller.background = TEXT.scale_alpha(alpha).into();
    style.vertical_rail.scroller.border = Border::default().rounded(3.0);
    style
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Relative luminance as WCAG counts it, from the bytes of the screen.
    pub fn luminance([r, g, b]: [f32; 3]) -> f32 {
        let line = |v: f32| match v <= 0.04045 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        };
        0.2126 * line(r) + 0.7152 * line(g) + 0.0722 * line(b)
    }
    pub fn contrast(a: Color, [r, g, b]: [f32; 3]) -> f32 {
        let (a, b) = (luminance([a.r, a.g, a.b]), luminance([r, g, b]));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub const ON_BUTTONS: [Color; 2] = [ON_FIRE, ON_RED];
}
