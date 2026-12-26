//! Huddlemux installer design tokens & widget styles (dark obsidian + warm copper).
use iced::{
    Background, Border, Color, Gradient, Shadow, Theme, Vector,
    border::Radius,
    font::{Family, Font, Weight},
    gradient::Linear,
    widget::{button, checkbox, container, progress_bar, scrollable},
};
use std::f32::consts::FRAC_PI_4;

pub const BG: Color = rgb(0x121316);
pub const SURFACE: Color = rgb(0x181A1F);
pub const CARD: Color = rgb(0x1E2127);
pub const CARD_HOVER: Color = rgb(0x252931);
pub const SUNKEN: Color = rgb(0x0D0E11);
pub const EDGE: Color = rgb(0x2A2D35);
pub const EDGE_STRONG: Color = rgb(0x3B404C);

pub const FG: Color = rgb(0xF3F4F6);
pub const MUTED: Color = rgb(0x9CA3AF);
pub const DIM: Color = rgb(0x6B7280);

pub const COPPER: Color = rgb(0xD97757);
pub const COPPER_HOVER: Color = rgb(0xE48869);
pub const TEAL_TOP: Color = rgb(0x28867C);
pub const TEAL_BOT: Color = rgb(0x0D3743);
pub const MINT: Color = rgb(0x4ADE80);
pub const GOLD: Color = rgb(0xFBBF24);
pub const RED: Color = rgb(0xF87171);
pub const RED_DARK: Color = rgb(0xDC2626);
pub const RED_HOVER: Color = rgb(0xEF4444);

const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub fn app_theme() -> Theme {
    Theme::custom(
        "Huddlemux Setup".to_owned(),
        iced::theme::Palette {
            background: BG,
            text: FG,
            primary: COPPER,
            success: MINT,
            warning: GOLD,
            danger: RED,
        },
    )
}

pub fn font(weight: Weight) -> Font {
    Font {
        family: Family::Name("Inter"),
        weight,
        ..Font::DEFAULT
    }
}

pub fn mono() -> Font {
    Font {
        family: Family::Monospace,
        weight: Weight::Normal,
        ..Font::DEFAULT
    }
}

pub fn canvas_style(_: &Theme) -> container::Style {
    container::Style {
        background: Some(BG.into()),
        text_color: Some(FG),
        ..Default::default()
    }
}

pub fn hero_style(_: &Theme) -> container::Style {
    let grad = Linear::new(FRAC_PI_4)
        .add_stop(0.0, rgb(0x1D2027))
        .add_stop(1.0, rgb(0x15171B));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(grad))),
        border: Border {
            color: EDGE,
            width: 1.0,
            radius: Radius::from(14.0),
        },
        shadow: Shadow {
            color: Color::BLACK.scale_alpha(0.28),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        ..Default::default()
    }
}

pub fn emblem_style(_: &Theme) -> container::Style {
    let grad = Linear::new(FRAC_PI_4)
        .add_stop(0.0, TEAL_TOP)
        .add_stop(1.0, TEAL_BOT);
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(grad))),
        border: Border {
            color: Color::WHITE.scale_alpha(0.22),
            width: 1.0,
            radius: Radius::from(12.0),
        },
        shadow: Shadow {
            color: Color::BLACK.scale_alpha(0.35),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        ..Default::default()
    }
}

pub fn panel_style(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SURFACE.into()),
        border: Border {
            color: EDGE,
            width: 1.0,
            radius: Radius::from(12.0),
        },
        ..Default::default()
    }
}

pub fn console_style(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SUNKEN.into()),
        border: Border {
            color: EDGE,
            width: 1.0,
            radius: Radius::from(10.0),
        },
        ..Default::default()
    }
}

pub fn pill_style(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(accent.scale_alpha(0.14).into()),
        border: Border {
            color: accent.scale_alpha(0.38),
            width: 1.0,
            radius: Radius::from(999.0),
        },
        text_color: Some(accent),
        ..Default::default()
    }
}

pub fn banner_style(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(accent.scale_alpha(0.11).into()),
        border: Border {
            color: accent.scale_alpha(0.35),
            width: 1.0,
            radius: Radius::from(10.0),
        },
        text_color: Some(FG),
        ..Default::default()
    }
}

pub fn mode_card_style(
    selected: bool,
    danger: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let accent = if danger { RED } else { COPPER };
        let (bg, border_color, border_w) = if selected {
            (accent.scale_alpha(0.13), accent.scale_alpha(0.75), 1.5)
        } else if hovered {
            (CARD_HOVER, EDGE_STRONG, 1.0)
        } else {
            (CARD, EDGE, 1.0)
        };
        button::Style {
            background: Some(bg.into()),
            text_color: FG,
            border: Border {
                color: border_color,
                width: border_w,
                radius: Radius::from(11.0),
            },
            ..Default::default()
        }
    }
}

pub fn primary_button(danger: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (base, hover) = if danger {
            (RED_DARK, RED_HOVER)
        } else {
            (COPPER, COPPER_HOVER)
        };
        let bg = match status {
            button::Status::Disabled => base.scale_alpha(0.35),
            button::Status::Hovered => hover,
            button::Status::Pressed => base.scale_alpha(0.88),
            button::Status::Active => base,
        };
        button::Style {
            background: Some(bg.into()),
            text_color: if matches!(status, button::Status::Disabled) {
                FG.scale_alpha(0.55)
            } else {
                Color::WHITE
            },
            border: Border {
                color: Color::WHITE.scale_alpha(0.12),
                width: 1.0,
                radius: Radius::from(9.0),
            },
            ..Default::default()
        }
    }
}

pub fn ghost_button(_: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, text_color) = match status {
        button::Status::Disabled => (SURFACE, EDGE.scale_alpha(0.5), DIM),
        button::Status::Hovered => (CARD_HOVER, EDGE_STRONG, FG),
        button::Status::Pressed => (CARD, EDGE_STRONG, FG),
        button::Status::Active => (CARD, EDGE, MUTED),
    };
    button::Style {
        background: Some(bg.into()),
        text_color,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::from(9.0),
        },
        ..Default::default()
    }
}

pub fn check_style(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let checked = matches!(
        status,
        checkbox::Status::Active { is_checked: true }
            | checkbox::Status::Hovered { is_checked: true }
            | checkbox::Status::Disabled { is_checked: true }
    );
    let hovered = matches!(status, checkbox::Status::Hovered { .. });
    checkbox::Style {
        background: if checked {
            COPPER.into()
        } else if hovered {
            CARD_HOVER.into()
        } else {
            SUNKEN.into()
        },
        icon_color: Color::WHITE,
        border: Border {
            color: if checked {
                COPPER
            } else if hovered {
                EDGE_STRONG
            } else {
                EDGE
            },
            width: 1.5,
            radius: Radius::from(5.0),
        },
        text_color: Some(FG),
    }
}

pub fn bar_style(accent: Color) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_| progress_bar::Style {
        background: SUNKEN.into(),
        bar: accent.into(),
        border: Border {
            color: EDGE,
            width: 1.0,
            radius: Radius::from(999.0),
        },
    }
}

pub fn thin_scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let thumb = match status {
        scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. } => EDGE_STRONG,
        scrollable::Status::Active { .. } => EDGE,
    };
    style.vertical_rail.background = None;
    style.vertical_rail.border = Border::default();
    style.vertical_rail.scroller.background = thumb.into();
    style.vertical_rail.scroller.border = Border {
        color: Color::TRANSPARENT,
        width: 0.0,
        radius: Radius::from(999.0),
    };
    style
}
