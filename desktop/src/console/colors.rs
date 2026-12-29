//! The colours of a terminal: sixteen that belong to the theme, those that programs count,
//! and a look that no text is lost on its ground.
use crate::theme::{Ink, paint::contrast};
use alacritty_terminal::{
    term::{
        cell::{Cell, Flags},
        color::Colors as Changed,
    },
    vte::ansi::{Color as Named, NamedColor, Rgb},
};
use iced::Color;

/// Text in a colour of the theme stands out at least so much, and dim text so much.
const CLEAR: f32 = 4.5;
const DIM: f32 = 3.;
/// How much of the ground goes into dim text.
const FADE: f32 = 0.38;

/// Black, red, green, yellow, blue, magenta, cyan, white, and the same brighter.
const DARK: [u32; 16] = [
    0x2a2f33, 0xff7d95, 0x7fd9a6, 0xe9bc6c, 0x8fbcf5, 0xc9b4f7, 0x7adfe0, 0xc9cfd2, 0x868f95,
    0xff9fb1, 0xa3eac0, 0xf6d28f, 0xb4d3fb, 0xddccff, 0xa6eeee, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x1e2224, 0xb00f42, 0x19703f, 0x855009, 0x1f5d99, 0x6b3fb0, 0x0b5a63, 0xc4cacd, 0x596267,
    0xc92455, 0x1f8049, 0x966012, 0x2a6fb5, 0x7f52c6, 0x0f6d78, 0xf4f5f6,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Colors {
    pub fg: Color,
    pub bg: Color,
    /// Behind marked text.
    pub chosen: Color,
    pub link: Color,
    own: [u32; 16],
}
fn rgb(n: u32) -> Color {
    Color::from_rgb8((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
fn color(c: Rgb) -> Color {
    Color::from_rgb8(c.r, c.g, c.b)
}
fn mix(a: Color, b: Color, share: f32) -> Color {
    let part = |a: f32, b: f32| a + (b - a) * share;
    Color::from_rgb(part(a.r, b.r), part(a.g, b.g), part(a.b, b.b))
}
/// The colour, or the nearest one towards white or black that can be read on this ground.
pub(super) fn readable(color: Color, ground: Color, least: f32) -> Color {
    if contrast(color, ground) >= least {
        return color;
    }
    let far = match contrast(Color::WHITE, ground) >= contrast(Color::BLACK, ground) {
        true => Color::WHITE,
        false => Color::BLACK,
    };
    let steps = (1..=8).map(|n| mix(color, far, n as f32 / 8.));
    let mut steps = steps.filter(|c| contrast(*c, ground) >= least);
    steps.next().unwrap_or(far)
}

impl Colors {
    pub fn of(c: Ink) -> Self {
        let dark = contrast(Color::WHITE, c.sunken) > contrast(Color::BLACK, c.sunken);
        Self {
            fg: c.fg,
            bg: c.sunken,
            chosen: c.chosen(),
            link: c.link(),
            own: if dark { DARK } else { LIGHT },
        }
    }
    /// One of the 256 that programs count, and behind them those of the text and its ground.
    fn counted(&self, n: usize) -> Color {
        let shade = |n: usize| if n == 0 { 0 } else { 55 + n as u8 * 40 };
        match n {
            0..16 => rgb(self.own[n]),
            16..232 => {
                let n = n - 16;
                Color::from_rgb8(shade(n / 36), shade(n / 6 % 6), shade(n % 6))
            }
            232..256 => {
                let one = 8 + (n - 232) as u8 * 10;
                Color::from_rgb8(one, one, one)
            }
            n if n == NamedColor::Background as usize => self.bg,
            n if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&n) => {
                let own = rgb(self.own[n - NamedColor::DimBlack as usize]);
                mix(own, self.bg, FADE)
            }
            _ => self.fg,
        }
    }
    /// The answer to a program that asks for a colour, for example to see whether the ground
    /// is dark.
    pub fn at(&self, n: usize) -> Rgb {
        let [r, g, b, _] = self.counted(n).into_rgba8();
        Rgb { r, g, b }
    }
    pub fn found(&self, named: Named, changed: &Changed) -> Color {
        let counted = |n: usize| changed[n].map_or_else(|| self.counted(n), color);
        match named {
            Named::Spec(own) => color(own),
            Named::Indexed(n) => counted(n.into()),
            Named::Named(n) => counted(n as usize),
        }
    }
    /// The colour of the text of a cell and that of its ground.
    pub fn cell(&self, cell: &Cell, changed: &Changed) -> (Color, Color) {
        let mut fg = self.found(cell.fg, changed);
        let mut bg = self.found(cell.bg, changed);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg)
        }
        if cell.flags.contains(Flags::HIDDEN) {
            return (bg, bg);
        }
        // What a program mixes itself is its own affair.
        let ours = |named: Named| match named {
            Named::Named(_) => true,
            Named::Indexed(n) => n < 16,
            Named::Spec(_) => false,
        };
        let ours = ours(cell.fg) && ours(cell.bg);
        if cell.flags.contains(Flags::DIM) {
            let dim = mix(fg, bg, FADE);
            return (if ours { readable(dim, bg, DIM) } else { dim }, bg);
        }
        (if ours { readable(fg, bg, CLEAR) } else { fg }, bg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::THEMES;

    #[test]
    fn the_sixteen_colours_can_be_read_in_every_theme() {
        let none = Changed::default();
        for id in 1..THEMES.len() as u8 {
            let c = Colors::of(Ink::palette(id, true));
            let names = (0..16).map(Named::Indexed);
            let names = names.chain([Named::Named(NamedColor::Foreground)]);
            for fg in names {
                for flags in [Flags::empty(), Flags::DIM, Flags::INVERSE] {
                    let cell = Cell {
                        fg,
                        flags,
                        ..Cell::default()
                    };
                    let (fg, bg) = c.cell(&cell, &none);
                    let least = if flags == Flags::DIM { DIM } else { CLEAR };
                    let clear = contrast(fg, bg);
                    assert!(clear >= least, "{id} {cell:?}: {clear}");
                }
            }
        }
    }
    #[test]
    fn counted_and_mixed_colours_are_what_programs_mean() {
        let c = Colors::of(Ink::new(true));
        assert_eq!(c.at(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(c.at(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(
            c.at(110),
            Rgb {
                r: 135,
                g: 175,
                b: 215
            }
        );
        assert_eq!(
            c.at(255),
            Rgb {
                r: 238,
                g: 238,
                b: 238
            }
        );
        let own = Rgb { r: 1, g: 2, b: 3 };
        let cell = Cell {
            fg: Named::Spec(own),
            bg: Named::Spec(own),
            ..Cell::default()
        };
        let (fg, bg) = c.cell(&cell, &Changed::default());
        assert_eq!((fg, bg), (color(own), color(own)));
        // A program may give a counted colour another meaning.
        let mut changed = Changed::default();
        changed[1] = Some(Rgb { r: 9, g: 9, b: 9 });
        let cell = Cell {
            bg: Named::Named(NamedColor::Red),
            ..Cell::default()
        };
        assert_eq!(c.cell(&cell, &changed).1, Color::from_rgb8(9, 9, 9));
    }
}
