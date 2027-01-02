use crate::{app::App, paint::Role};
use huddlemux_core::{connection::Profile, model::Provider};
use iced::{
    Border, Color, Theme,
    theme::{Palette, palette::Extended},
    widget::{button, container},
};
use std::sync::{OnceLock, RwLock};

pub mod paint;
pub use paint::Paint;
/// Colour roles of one theme. Text roles keep 4.5:1 on every surface, `strong`
/// keeps 3:1 (see the tests), so a view may put any of them anywhere.
#[derive(Clone, Copy)]
pub struct Ink {
    /// The conversation.
    pub bg: Color,
    /// Sidebar and side panels.
    pub panel: Color,
    /// Cards, menus and the composer.
    pub layer: Color,
    /// Wells: inputs and code.
    pub sunken: Color,
    /// Hairlines.
    pub edge: Color,
    /// Outlines that must be seen: hovered inputs, switches, scrollers.
    pub strong: Color,
    pub fg: Color,
    pub muted: Color,
    /// The theme's own accent; equal to `fg` in the neutral themes.
    pub mint: Color,
    pub gold: Color,
    /// What failed. It leans to crimson, away from the clay of Claude.
    pub red: Color,
    pub success: Color,
    /// Fill of a selected row or a pressed toggle.
    pub active: Color,
    pub send: Color,
    /// The logo.
    pub copper: Color,
    /// The accent that the theme came with. It lies behind selected text, where another
    /// one would look like an added line.
    own: Color,
    dark: bool,
}
/// The orange of the mark, as it glows in the setup.
const GLOW: u32 = 0xff8a35;
/// How much of the accent goes into the ground of a selection.
const CHOSEN: f32 = 0.22;
pub const THEMES: [&str; 7] = [
    "Sistem",
    "Koyu",
    "Açık",
    "Gece mavisi",
    "Mor sis",
    "Bakır",
    "Kum",
];
/// Colours for what is chosen or can be pressed, in place of the one of the theme: the
/// name, and the colour in a dark and in a light theme.
pub const ACCENTS: [(&str, u32, u32); 6] = [
    ("Temanın rengi", 0, 0),
    ("Mavi", 0x9ac8ff, 0x1c4f9e),
    ("Turkuaz", 0x7adfe0, 0x0b5a63),
    ("Yeşil", 0x93e2ae, 0x14603a),
    ("Mor", 0xd3b8ff, 0x6435a6),
    ("Turuncu", 0xffbd8f, 0x8a3c0b),
];
fn rgb(i: u32) -> Color {
    Color::from_rgb8((i >> 16) as u8, (i >> 8) as u8, i as u8)
}
/// How much of a card of the details covers the panel.
pub const DETAILS: f32 = 0.62;
impl Ink {
    /// The same for a story that stands on a card.
    pub fn on_card(self) -> Self {
        Self {
            bg: self.layer,
            ..self
        }
    }
    /// The same for a card of the details, which lets the panel below it through.
    pub fn on_details(self) -> Self {
        let part = |under: f32, over: f32| under + (over - under) * DETAILS;
        let (under, over) = (self.panel, self.layer);
        let bg = Color::from_rgb(
            part(under.r, over.r),
            part(under.g, over.g),
            part(under.b, over.b),
        );
        Self { bg, ..self }
    }
    /// The line around what lies over the page. Without a shadow it has to tell alone
    /// where that ends.
    pub fn rim(self) -> Color {
        if shadows() { self.edge } else { self.line() }
    }
    /// An edge that is seen on every surface.
    pub fn line(self) -> Color {
        self.strong.scale_alpha(0.55)
    }
    /// Lies over the page behind a dialog.
    pub fn veil(self) -> Color {
        Color::BLACK.scale_alpha(if self.dark { 0.55 } else { 0.4 })
    }
    /// The same roles for text beside the main one.
    pub fn quiet(self) -> Self {
        Self {
            fg: self.muted,
            ..self
        }
    }
    pub fn palette(id: u8, system_dark: bool) -> Self {
        let colors = match id {
            3 => [
                0x0b1220, 0x101c30, 0x192940, 0x0b1220, 0x2b405e, 0x6284b2, 0xeaf2ff, 0xabc1df,
                0x81baff, 0xffce81, 0xfe89a1, 0x21426a,
            ],
            4 => [
                0x17121f, 0x211a2c, 0x2c243b, 0x17121f, 0x453955, 0x8b78a5, 0xf3ebfc, 0xc4b4d6,
                0xd0a4ff, 0xfac482, 0xff8390, 0x4a3365,
            ],
            5 => [
                0x1b1614, 0x261e1b, 0x332822, 0x1b1614, 0x503b31, 0x9c7b6a, 0xfff1e7, 0xd3bcb1,
                0xffa879, 0xffdc8c, 0xfe879a, 0x5a3727,
            ],
            6 => [
                0xfaf6ec, 0xf1ebdf, 0xfffdf7, 0xf1ebdf, 0xdcd2c1, 0x877c65, 0x302e32, 0x5f5853,
                0x315398, 0x7d4709, 0xb00f42, 0xd5dff2,
            ],
            _ => return Self::new(id == 1 || id == 0 && system_dark),
        };
        let accent = colors[8];
        Self::from_roles(colors, colors[6], accent, id != 6)
    }

    /// The same theme with another accent. The number is its place in [`ACCENTS`].
    pub fn accent(self, n: u8) -> Self {
        let Some(&(_, dark, light)) = ACCENTS.get(n as usize).filter(|_| n > 0) else {
            return self;
        };
        let own = rgb(if self.dark { dark } else { light });
        Self {
            mint: own,
            send: own,
            ..self
        }
    }
    /// The same theme for the welcome page, which comes right after the setup and has its
    /// orange. Only a dark theme without an accent takes it: one that the user chose stays.
    pub fn greeting(self) -> Self {
        if !self.dark || self.mint != self.fg {
            return self;
        }
        let warm = self.seen_on_all(rgb(GLOW));
        Self {
            mint: warm,
            send: warm,
            ..self
        }
    }
    pub fn new(dark: bool) -> Self {
        if dark {
            let colors = [
                0x1c1e20, 0x151718, 0x25282b, 0x151718, 0x33383b, 0x737e84, 0xecedea, 0xa3abaf,
                0xecedea, 0xe9bc6c, 0xff7d95, 0x34393d,
            ];
            Self::from_roles(colors, 0xe6e8e5, 0xef9465, true)
        } else {
            let colors = [
                0xffffff, 0xf4f5f6, 0xffffff, 0xf4f5f6, 0xdfe2e4, 0x838c91, 0x1e2224, 0x596267,
                0x1e2224, 0x855009, 0xb00f42, 0xdfe3e6,
            ];
            Self::from_roles(colors, 0x23282a, 0xb3512a, false)
        }
    }

    fn from_roles(colors: [u32; 12], send: u32, copper: u32, dark: bool) -> Self {
        let [
            bg,
            panel,
            layer,
            sunken,
            edge,
            strong,
            fg,
            muted,
            mint,
            gold,
            red,
            active,
        ] = colors.map(rgb);
        Self {
            bg,
            panel,
            layer,
            sunken,
            edge,
            strong,
            fg,
            muted,
            mint,
            gold,
            red,
            success: rgb(if dark { 0x7fd9a6 } else { 0x19703f }),
            active,
            send: rgb(send),
            copper: rgb(copper),
            own: mint,
            dark,
        }
    }

    /// The colour of an assistant. It marks who is working: the sidebar mark,
    /// the turn header, the composer's focus line and the live status share
    /// it. A name or a mark always stands beside it.
    pub fn provider(&self, provider: Provider) -> Color {
        let (dark, light) = match provider {
            Provider::Codex => (0xa9b6ff, 0x4650be),
            Provider::Claude => (0xf0a988, 0x9c4522),
            Provider::Acp(Profile::Antigravity) => (0x6bd8cc, 0x0a675f),
            Provider::Acp(Profile::OpenCode) => (0xcdd2d6, 0x4a5155),
            Provider::Acp(Profile::Copilot) => (0xdfb0f0, 0x7d3299),
        };
        rgb(if self.dark { dark } else { light })
    }
    /// The colour of an assistant as a filled area. The colours for text are
    /// too alike side by side; these stay apart for every kind of sight (see
    /// the tests). A name still stands beside each.
    pub fn chart(&self, provider: Provider) -> Color {
        let (dark, light) = match provider {
            Provider::Codex => (0x8794f7, 0x3b5ec0),
            Provider::Claude => (0xe67e4a, 0xa74114),
            Provider::Acp(Profile::Antigravity) => (0x27b892, 0x0e8a7b),
            Provider::Acp(Profile::OpenCode) => (0x7c8184, 0x4a5155),
            Provider::Acp(Profile::Copilot) => (0xce63bf, 0x8d378e),
        };
        rgb(if self.dark { dark } else { light })
    }
    /// Behind words the reader looks for, and the colour of the words. The
    /// place the reader went to stands out from the others.
    pub fn found(&self, here: bool) -> (Color, Option<Color>) {
        if here {
            return (self.gold, Some(self.bg));
        }
        (
            self.gold.scale_alpha(if self.dark { 0.3 } else { 0.24 }),
            None,
        )
    }
    /// The colour of a piece of code; None keeps the colour of the text.
    pub fn code(&self, role: Role) -> Option<Color> {
        let (dark, light) = match role {
            Role::Plain => return None,
            Role::Comment => return Some(self.muted),
            Role::Added => return Some(self.success),
            Role::Removed => return Some(self.red),
            Role::Text => (0xa5d6ad, 0x22683c),
            Role::Number => (0xe8bd8a, 0x8a4a10),
            Role::Word => (0xc9b4f7, 0x6b3fb0),
            Role::Name => (0x9cc7ef, 0x1f5d99),
        };
        Some(rgb(if self.dark { dark } else { light }))
    }
    /// A command, a name or a file in a sentence: the blue that names have in
    /// code. In quiet text it stays quiet.
    pub fn term(&self) -> Color {
        let own = self.code(Role::Name).filter(|_| self.fg != self.muted);
        own.unwrap_or(self.fg)
    }
    /// Words that open something. The neutral themes have no accent of their
    /// own, so their links get the blue as well.
    pub fn link(&self) -> Color {
        if self.fg == self.muted || self.mint != self.fg {
            self.mint
        } else {
            self.term()
        }
    }
    /// Behind selected text. As a colour of its own it covers tints below it,
    /// and the text on it stays as readable as everywhere else.
    pub fn chosen(self) -> Color {
        let part = |a: f32, b: f32| a + (b - a) * CHOSEN;
        Color::from_rgb(
            part(self.bg.r, self.own.r),
            part(self.bg.g, self.own.g),
            part(self.bg.b, self.own.b),
        )
    }
}
/// Which themes are dark. The first one is the choice of the system.
pub fn is_dark(id: u8) -> bool {
    Ink::palette(id, true).dark
}
impl crate::platform::Prefs {
    /// Whether it is dark now.
    pub fn dark(&self, system_dark: bool) -> bool {
        match self.theme {
            0 => system_dark,
            id => is_dark(id),
        }
    }
    /// The theme that is chosen for the dark or for the light half.
    pub fn half(&self, dark: bool) -> u8 {
        match self.theme {
            0 if dark => self.night,
            0 => self.day,
            id if is_dark(id) == dark => id,
            _ if dark => self.night,
            _ => self.day,
        }
    }
    pub fn paint(&self, dark: bool) -> Paint {
        self.paint[usize::from(!dark)]
    }
    pub fn accent_for(&self, dark: bool) -> u8 {
        if dark {
            self.accent
        } else {
            self.day_accent.unwrap_or(self.accent)
        }
    }
    /// The colours of one half, as they are chosen.
    pub fn ink(&self, dark: bool) -> Ink {
        let base = Ink::palette(self.half(dark), dark).accent(self.accent_for(dark));
        base.painted(self.paint(dark))
    }
}
/// The themes that are not ready ones and were in use, the newest first: with colours of the
/// user, and the one of the welcome page. Styles look for
/// them by what iced hands them.
static OWN: RwLock<Vec<(Ink, Theme)>> = RwLock::new(Vec::new());
fn same(c: &Ink, palette: Palette) -> bool {
    c.bg == palette.background && c.mint == palette.primary && c.fg == palette.text
}
fn made(name: &'static str, c: Ink) -> Theme {
    let palette = Palette {
        background: c.bg,
        text: c.fg,
        primary: c.mint,
        success: c.success,
        warning: c.gold,
        danger: c.red,
    };
    Theme::custom_with_fn(name, palette, move |palette| {
        let mut all = Extended::generate(palette);
        // This is what stands behind selected text.
        all.primary.weak.color = c.chosen();
        all
    })
}
impl App {
    pub fn ink(&self) -> Ink {
        self.prefs.ink(self.prefs.dark(self.system_dark))
    }
    pub fn theme(&self) -> Option<Theme> {
        // Extended palettes are expensive to derive. Theme::Custom is Arc backed.
        const ALL: usize = THEMES.len() * ACCENTS.len();
        static MADE: [OnceLock<Theme>; ALL] = [const { OnceLock::new() }; ALL];
        let dark = self.prefs.dark(self.system_dark);
        let (id, accent) = (
            self.prefs.half(dark) as usize,
            self.prefs.accent_for(dark) as usize,
        );
        if self.prefs.paint(dark).plain() {
            let make = || made(THEMES[id], self.ink());
            let place = id * ACCENTS.len() + accent;
            return Some(MADE.get(place)?.get_or_init(make).clone());
        }
        Some(kept(self.ink()))
    }
    /// The colours of the welcome page, and the theme that has them.
    pub(crate) fn greeting(&self) -> (Ink, Option<Theme>) {
        let (usual, c) = (self.ink(), self.ink().greeting());
        let theme = match c.mint == usual.mint {
            true => self.theme(),
            false => Some(kept(c)),
        };
        (c, theme)
    }
}
/// The theme with these colours, which are not those of a ready one.
fn kept(c: Ink) -> Theme {
    let own = |all: &[(Ink, Theme)]| {
        let found = all.iter().find(|(ink, _)| {
            (ink.bg, ink.mint, ink.fg, ink.panel, ink.own) == (c.bg, c.mint, c.fg, c.panel, c.own)
        });
        found.map(|(_, theme)| theme.clone())
    };
    if let Some(theme) = OWN.read().ok().and_then(|all| own(&all)) {
        return theme;
    }
    let theme = made("Özel", c);
    if let Ok(mut all) = OWN.write() {
        all.insert(0, (c, theme.clone()));
        all.truncate(24)
    }
    theme
}
/// The colours behind a theme of iced. Its ground, text and accent tell which one it is.
pub fn colors(theme: &Theme) -> Ink {
    static ALL: OnceLock<Vec<Ink>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let themes = (1..THEMES.len() as u8).map(|id| Ink::palette(id, false));
        let accents = |c: Ink| (0..ACCENTS.len() as u8).map(move |n| c.accent(n));
        themes.flat_map(accents).collect()
    });
    let palette = theme.palette();
    if let Some(c) = all.iter().find(|c| same(c, palette)) {
        return *c;
    }
    let own = OWN.read().ok().and_then(|own| {
        let found = own.iter().find(|(c, _)| same(c, palette));
        found.map(|(c, _)| *c)
    });
    own.unwrap_or_else(|| Ink::new(theme.extended_palette().is_dark))
}
/// Corner radius of buttons, inputs and rows; cards use a larger one.
pub const RADIUS: f32 = 8.;
pub fn surface(bg: Color, edge: Color, r: f32) -> container::Style {
    container::Style::default().background(bg).border(Border {
        color: edge,
        width: if edge == Color::TRANSPARENT { 0. } else { 1. },
        radius: r.into(),
    })
}
pub fn control(theme: &Theme, state: button::Status, active: bool) -> button::Style {
    let c = colors(theme);
    let hover = matches!(state, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(
            if active {
                c.active
            } else if hover {
                c.active.scale_alpha(0.7)
            } else {
                Color::TRANSPARENT
            }
            .into(),
        ),
        text_color: if active {
            c.mint
        } else if state == button::Status::Disabled {
            c.muted
        } else {
            c.fg
        },
        border: Border::default().rounded(RADIUS),
        ..Default::default()
    }
}

/// Whether shadows are drawn. Software partial redraws can repeatedly blend them into the
/// editor, and Windows can silently fall back to that renderer after an adapter failure.
fn shadows() -> bool {
    static SOFT: OnceLock<bool> = OnceLock::new();
    let backend = || std::env::var_os("ICED_BACKEND").is_some_and(|name| name == "tiny-skia");
    !cfg!(windows) && !*SOFT.get_or_init(backend)
}
pub fn raised(bg: Color, edge: Color, radius: f32, floating: bool) -> container::Style {
    if !shadows() {
        return surface(bg, edge, radius);
    }
    surface(bg, edge, radius).shadow(iced::Shadow {
        color: Color::BLACK.scale_alpha(if floating { 0.15 } else { 0.055 }),
        offset: iced::Vector::new(0., if floating { 5. } else { 2. }),
        blur_radius: if floating { 18. } else { 8. },
    })
}
/// The face of all text in this weight, or in the nearest one that it has.
pub fn weight(weight: iced::font::Weight) -> iced::Font {
    iced::Font {
        weight: crate::fonts::drawn(weight),
        ..face()
    }
}
/// The face for code.
pub fn mono() -> iced::Font {
    crate::fonts::mono()
}
/// The face of all text: the HUDDLEMUX_FONT candidate when one resolved, else the platform face.
pub fn face() -> iced::Font {
    crate::fonts::chosen().unwrap_or_else(system_face)
}
/// The face that Huddlemux draws with when none is chosen.
pub fn system_face() -> iced::Font {
    if cfg!(target_os = "windows") {
        crate::fonts::windows_face()
    } else if cfg!(target_os = "macos") {
        iced::Font::with_name("Helvetica Neue")
    } else {
        crate::fonts::plain()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) use super::paint::contrast;
    use super::*;
    use huddlemux_core::connection::Connection;

    /// The colour that is seen where `top` lies over `under`.
    fn mix(under: Color, top: Color) -> Color {
        let part = |a: f32, b: f32| a + (b - a) * top.a;
        Color::from_rgb(
            part(under.r, top.r),
            part(under.g, top.g),
            part(under.b, top.b),
        )
    }
    /// Every theme, by day and by night, with every accent.
    pub(crate) fn themes() -> impl Iterator<Item = (String, Ink)> {
        let all = |id: u8| (0..ACCENTS.len() as u8).map(move |n| (id, n));
        let ready = (0..THEMES.len() as u8).flat_map(all).flat_map(|(id, n)| {
            [false, true].map(|dark| {
                let (theme, accent) = (THEMES[id as usize], ACCENTS[n as usize].0);
                let name = format!("{theme} {dark} {accent}");
                (name, Ink::palette(id, dark).accent(n))
            })
        });
        let greeting = ("welcome page".to_owned(), Ink::new(true).greeting());
        ready.chain([greeting])
    }

    #[test]
    fn the_colours_of_a_theme_are_found_again() {
        let mut a = App::new().0;
        for id in 0..THEMES.len() as u8 {
            for (n, dark) in (0..ACCENTS.len() as u8).flat_map(|n| [(n, false), (n, true)]) {
                a.prefs.put(crate::preferences::Set::Theme(id));
                (a.prefs.accent, a.system_dark) = (n, dark);
                let (c, found) = (a.ink(), colors(&a.theme().unwrap()));
                assert_eq!(
                    (c.bg, c.mint, c.send, c.active),
                    (found.bg, found.mint, found.send, found.active)
                );
                // What stands on a full button.
                assert!(contrast(c.send, c.bg) >= 4.5);
            }
        }
    }

    #[test]
    fn the_welcome_page_is_orange_only_where_the_dark_theme_has_no_accent() {
        let mut a = App::new().0;
        a.prefs = Default::default();
        let mut orange = 0;
        for id in 0..THEMES.len() as u8 {
            for (n, dark) in (0..ACCENTS.len() as u8).flat_map(|n| [(n, false), (n, true)]) {
                a.prefs.put(crate::preferences::Set::Theme(id));
                (a.prefs.accent, a.system_dark) = (n, dark);
                let usual = a.ink();
                let (c, theme) = a.greeting();
                let changes = usual.dark && usual.mint == usual.fg;
                assert_eq!(c.mint == rgb(GLOW), changes, "{id} {n} {dark}");
                assert_eq!((c.send == usual.send, c.bg), (!changes, usual.bg));
                // Controls ask the theme for their colours.
                let found = colors(&theme.unwrap());
                assert_eq!((c.mint, c.send), (found.mint, found.send), "{id} {n}");
                orange += u8::from(changes);
            }
        }
        assert!(orange > 0);
    }
    /// The accent of the user can be the same orange. What lies behind selected words
    /// differs then, so the two are not one theme.
    #[test]
    fn the_orange_of_the_user_is_not_the_one_of_the_welcome_page() {
        let greeting = Ink::new(true).greeting();
        let twin = Ink {
            own: greeting.mint,
            ..greeting
        };
        let ground = |c: Ink| kept(c).extended_palette().primary.weak.color;
        assert_eq!(ground(greeting), greeting.chosen());
        assert_eq!(ground(twin), twin.chosen());
        assert_ne!(greeting.chosen(), twin.chosen());
    }
    /// The user gave the dark theme a ground and no accent.
    #[test]
    fn the_orange_can_be_read_on_a_ground_of_the_user() {
        for ground in [0x000000, 0x2e3440, 0x3a3030, 0x0f3a5f] {
            let paint = Paint {
                ground: Some(ground),
                ..Paint::default()
            };
            let c = Ink::new(true).painted(paint).greeting();
            assert!(c.mint != c.fg && contrast(c.send, c.bg) >= 4.5);
            for on in [c.bg, c.panel, c.layer, c.sunken, c.active] {
                assert!(contrast(c.mint, on) >= 4.5, "{ground:06x}");
            }
        }
    }

    #[test]
    fn names_and_links_have_a_colour_of_their_own_in_every_theme() {
        for (name, c) in themes() {
            for (i, surface) in [c.bg, c.panel, c.layer, c.sunken].into_iter().enumerate() {
                // Code in a sentence stands on a tint of the text colour.
                let boxed = mix(surface, c.fg.scale_alpha(0.09));
                for (role, color, under) in [("term", c.term(), boxed), ("link", c.link(), surface)]
                {
                    let ratio = contrast(color, under);
                    assert!(ratio >= 4.5, "{name}: {role} on surface {i} is {ratio:.2}");
                }
            }
            assert!(c.term() != c.fg && c.link() != c.fg, "{name}");
            assert_eq!(c.quiet().term(), c.quiet().fg, "{name}");
        }
    }
    #[test]
    fn agent_badges_are_legible_on_their_tinted_background() {
        for (name, c) in themes() {
            for base in [c.layer, c.panel, c.bg] {
                let tint = mix(base, c.gold.scale_alpha(crate::kit::TINT));
                let ratio = contrast(c.gold, tint);
                assert!(ratio >= 4.5, "{name}: contrast={ratio}");
                // The copper ones also stand on the card of another computer.
                for under in [base, mix(base, c.copper.scale_alpha(0.1))] {
                    let tone = c.copper_text();
                    let tint = mix(under, tone.scale_alpha(crate::kit::TINT));
                    let ratio = contrast(tone, tint);
                    assert!(ratio >= 4.5, "{name}: copper={ratio}");
                }
            }
        }
    }

    #[test]
    fn text_is_readable_on_every_surface_of_every_theme() {
        for (name, c) in themes() {
            let surfaces = [c.bg, c.panel, c.layer, c.sunken, c.active];
            let mut roles = vec![
                ("fg", c.fg),
                ("muted", c.muted),
                ("mint", c.mint),
                ("gold", c.gold),
                ("red", c.red),
                ("success", c.success),
            ];
            roles.extend(Connection::providers().map(|p| (p.bin(), c.provider(p))));
            let code = [Role::Text, Role::Number, Role::Word, Role::Name];
            roles.extend(code.map(|role| ("code", c.code(role).unwrap())));
            for (role, color) in roles {
                for (i, surface) in surfaces.into_iter().enumerate() {
                    let ratio = contrast(color, surface);
                    assert!(ratio >= 4.5, "{name}: {role} on surface {i} is {ratio:.2}");
                }
            }
            for surface in &surfaces[..4] {
                assert!(contrast(c.strong, *surface) >= 3., "{name}: strong");
            }
            // What lies over the page ends somewhere, also without a shadow.
            let line = mix(c.layer, c.line());
            for beside in [c.bg, c.panel, c.layer] {
                assert!(contrast(line, beside) >= 1.6, "{name}: line")
            }
            // A quiet tick is still one.
            assert!(contrast(c.bg, c.muted) >= 4.5, "{name}: tick");
        }
    }

    #[test]
    fn selected_words_stay_readable_in_every_theme() {
        let mut a = App::new().0;
        for id in 0..THEMES.len() as u8 {
            for dark in [false, true] {
                a.prefs.put(crate::preferences::Set::Theme(id));
                a.system_dark = dark;
                let (c, theme) = (a.ink(), a.theme().unwrap());
                let ground = theme.extended_palette().primary.weak.color;
                assert_eq!(ground, c.chosen());
                for (words, least) in [(c.fg, 7.), (c.red, 3.5), (c.muted, 3.5)] {
                    let ratio = contrast(words, ground);
                    let name = THEMES[id as usize];
                    assert!(ratio >= least, "{name} {dark}: {ratio:.2}");
                }
            }
        }
    }

    #[test]
    fn assistants_never_share_a_colour() {
        for (name, c) in themes() {
            let hues: Vec<_> = Connection::providers().map(|p| c.provider(p)).collect();
            for (i, a) in hues.iter().enumerate() {
                assert!(!hues[..i].contains(a), "{name}");
            }
        }
    }

    /// How red-blind and green-blind eyes see a colour (Machado, Oliveira and
    /// Fernandes, 2009), in linear light. The first row of all is normal sight.
    pub(crate) const SIGHT: [[[f32; 3]; 3]; 3] = [
        [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        [
            [0.152286, 1.052583, -0.204868],
            [0.114503, 0.786281, 0.099216],
            [-0.003882, -0.048116, 1.051998],
        ],
        [
            [0.367322, 0.860646, -0.227968],
            [0.280085, 0.672501, 0.047413],
            [-0.011820, 0.042940, 0.968881],
        ],
    ];
    /// A colour in OKLab, where equal distances look equal.
    pub(crate) fn seen(c: Color, sight: [[f32; 3]; 3]) -> [f32; 3] {
        let light = [c.r, c.g, c.b].map(|v| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        let times = |m: [[f32; 3]; 3], v: [f32; 3]| {
            m.map(|row| row.iter().zip(v).map(|(a, b)| a * b).sum::<f32>())
        };
        let light = times(sight, light).map(|v| v.clamp(0., 1.));
        let cones = times(
            [
                [0.412_221_46, 0.536_332_55, 0.051_445_995],
                [0.211_903_5, 0.680_699_5, 0.107_396_96],
                [0.088_302_46, 0.281_718_85, 0.629_978_7],
            ],
            light,
        );
        times(
            [
                [0.210_454_26, 0.793_617_8, -0.004_072_047],
                [1.977_998_5, -2.428_592_2, 0.450_593_7],
                [0.025_904_037, 0.782_771_77, -0.808_675_77],
            ],
            cones.map(f32::cbrt),
        )
    }
    /// How far apart two colours look, in hundredths of OKLab.
    fn apart(a: Color, b: Color, sight: [[f32; 3]; 3]) -> f32 {
        let (a, b) = (seen(a, sight), seen(b, sight));
        let far = a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
        far.sqrt() * 100.
    }
    /// Green-blind eyes need more than the colour, so a sign stands beside what
    /// failed.
    #[test]
    fn what_failed_does_not_look_like_an_assistant_at_work() {
        for (name, c) in themes() {
            for p in Connection::providers() {
                for tone in [c.provider(p), c.chart(p)] {
                    let far = apart(c.red, tone, SIGHT[0]);
                    assert!(far >= 9., "{name}: red and {p} are {far:.1} apart");
                }
            }
            let gold = apart(c.red, c.gold, SIGHT[0]);
            assert!(gold >= 14., "{name}: red and gold are {gold:.1} apart");
        }
    }
    #[test]
    fn the_colours_of_a_chart_can_be_told_apart() {
        for (name, c) in themes() {
            let tones: Vec<_> = Connection::providers().map(|p| (p, c.chart(p))).collect();
            for (i, &(p, a)) in tones.iter().enumerate() {
                for surface in [c.bg, c.layer] {
                    let ratio = contrast(a, surface);
                    assert!(ratio >= 3., "{name}: {p} is {ratio:.2}");
                }
                for &(q, b) in &tones[..i] {
                    for (sight, least) in SIGHT.into_iter().zip([15., 8., 8.]) {
                        let far = apart(a, b, sight);
                        assert!(far >= least, "{name}: {p} and {q} are {far:.1} apart");
                    }
                }
            }
        }
    }
}
