//! Colours that the user gives a theme: the ground, the text and the accent. All others are
//! made from these three, and each of them is moved until it can be read.
use super::Ink;
use iced::Color;
use serde_json::Value;

/// The colours of the user for one half of the day. None keeps the one of the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Paint {
    pub ground: Option<u32>,
    pub text: Option<u32>,
    pub accent: Option<u32>,
}
/// Ready colours: the name, whether they are dark, the ground, the text and the accent.
pub const READY: [(&str, bool, u32, u32, u32); 8] = [
    ("Siyah", true, 0x000000, 0xf2f2f2, 0x9ac8ff),
    ("Grafit", true, 0x181818, 0xffffff, 0x5fb0ff),
    ("Nord", true, 0x2e3440, 0xeceff4, 0x88c0d0),
    ("Dracula", true, 0x282a36, 0xf8f8f2, 0xbd93f9),
    ("Orman", true, 0x131a16, 0xe8efe9, 0x8fd6a4),
    ("Solarized", false, 0xfdf6e3, 0x37474d, 0x1b6aa5),
    ("Buz", false, 0xf4f8fc, 0x1b2733, 0x1c5fae),
    ("Gül", false, 0xfdf5f6, 0x33232a, 0xa02c5a),
];
/// How light a dark ground may be, and how dark a light one.
const DARKEST: f32 = 0.7;
const LIGHTEST: f32 = 0.036;

pub(crate) fn luminance(c: Color) -> f32 {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn mix(a: Color, b: Color, share: f32) -> Color {
    let part = |a: f32, b: f32| a + (b - a) * share;
    let round = |v: f32| (v * 255.).round() / 255.;
    Color::from_rgb(
        round(part(a.r, b.r)),
        round(part(a.g, b.g)),
        round(part(a.b, b.b)),
    )
}
/// The nearest colour to `c` on the way to `end` that `fits`.
fn towards(c: Color, end: Color, fits: impl Fn(Color) -> bool) -> Color {
    let steps = (0..=50).map(|i| mix(c, end, i as f32 / 50.));
    steps.into_iter().find(|c| fits(*c)).unwrap_or(end)
}
fn reach(c: Color, on: &[Color], ratio: f32, dark: bool) -> Color {
    let end = if dark { Color::WHITE } else { Color::BLACK };
    towards(c, end, |c| on.iter().all(|s| contrast(c, *s) >= ratio))
}
/// The number of a colour, as it is written.
pub fn number(c: Color) -> u32 {
    let [r, g, b, _] = c.into_rgba8();
    u32::from_be_bytes([0, r, g, b])
}
pub fn written(n: u32) -> String {
    format!("#{n:06X}")
}
/// A colour as people write it: "#1c1e20", "1C1E20" or "#fff".
pub fn read(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        6 => u32::from_str_radix(digits, 16).ok(),
        3 => {
            let twice: String = digits.chars().flat_map(|c| [c, c]).collect();
            u32::from_str_radix(&twice, 16).ok()
        }
        _ => None,
    }
}

impl Paint {
    pub fn plain(self) -> bool {
        self == Self::default()
    }
    pub fn ready(at: usize) -> Self {
        let (_, _, ground, text, accent) = READY[at];
        Self {
            ground: Some(ground),
            text: Some(text),
            accent: Some(accent),
        }
    }
    /// For the file of the settings.
    pub fn encode(self) -> String {
        let word = |n: Option<u32>| n.map_or(String::new(), |n| format!("{n:06x}"));
        let words = [self.ground, self.text, self.accent].map(|n| format!("\"{}\"", word(n)));
        format!("[{}]", words.join(","))
    }
    pub fn decode(v: &huddlemux_core::json::Value<'_>) -> Self {
        let mut words = v.items().iter().map(|word| read(word.text()));
        let mut word = || words.next().flatten();
        Self {
            ground: word(),
            text: word(),
            accent: word(),
        }
    }
    /// A theme that somebody copied, of Ortak or of another program that names the same
    /// three colours. Anything else gives none.
    pub fn found(text: &str) -> Option<Self> {
        if text.len() > 16 * 1024 {
            return None;
        }
        let from = text.find('{')?;
        let v: Value = serde_json::from_str(text[from..].trim()).ok()?;
        let one = |names: [&str; 3]| {
            let at = [&v, &v["theme"], &v["colors"]];
            let mut all = at
                .iter()
                .flat_map(|v| names.iter().map(move |name| &v[name]));
            all.find_map(|v| read(v.as_str()?))
        };
        let paint = Self {
            ground: one(["ground", "surface", "background"]),
            text: one(["text", "ink", "foreground"]),
            accent: one(["accent", "primary", "tint"]),
        };
        paint.ground.is_some().then_some(paint)
    }
}
impl Ink {
    pub fn dark(&self) -> bool {
        self.dark
    }
    /// This theme for somebody else to paste.
    pub fn shared(&self) -> String {
        let one = |c| written(number(c));
        format!(
            r#"huddlemux-tema:{{"ground":"{}","text":"{}","accent":"{}"}}"#,
            one(self.bg),
            one(self.fg),
            one(self.mint)
        )
    }
    /// The nearest colour that can be read on every surface of this theme.
    pub(super) fn seen_on_all(&self, c: Color) -> Color {
        let on = [self.bg, self.panel, self.layer, self.sunken, self.active];
        reach(c, &on, 4.6, self.dark)
    }
    /// The copper for the words of a badge, which stand on a tint of their own colour. The
    /// badge can be on the card of another computer, which has a tint as well.
    pub(crate) fn copper_text(&self) -> Color {
        let plain = [self.bg, self.panel, self.layer, self.sunken];
        let cards = plain.map(|under| mix(under, self.copper, 0.1));
        let end = if self.dark {
            Color::WHITE
        } else {
            Color::BLACK
        };
        towards(self.copper, end, |c| {
            let mut on = plain.iter().chain(&cards);
            on.all(|under| contrast(c, mix(*under, c, crate::kit::TINT)) >= 4.6)
        })
    }
    /// The same theme with the colours of the user.
    pub fn painted(self, paint: Paint) -> Self {
        if paint.plain() {
            return self;
        }
        let ground = paint.ground.map_or(self.bg, super::rgb);
        let dark = luminance(ground) < 0.18;
        let bg = match dark {
            true => towards(ground, Color::BLACK, |c| luminance(c) <= LIGHTEST),
            false => towards(ground, Color::WHITE, |c| luminance(c) >= DARKEST),
        };
        let mut c = if dark == self.dark {
            self
        } else {
            Self::new(dark)
        };
        let neutral = c.mint == c.fg;
        if paint.ground.is_some() {
            let deep = luminance(bg) < 0.004;
            c.bg = bg;
            (c.panel, c.layer, c.edge, c.active) = match dark {
                true if deep => (
                    mix(bg, Color::WHITE, 0.045),
                    mix(bg, Color::WHITE, 0.085),
                    mix(bg, Color::WHITE, 0.17),
                    mix(bg, Color::WHITE, 0.15),
                ),
                true => (
                    mix(bg, Color::BLACK, 0.2),
                    mix(bg, Color::WHITE, 0.045),
                    mix(bg, Color::WHITE, 0.11),
                    mix(bg, Color::WHITE, 0.11),
                ),
                false => (
                    mix(bg, Color::BLACK, 0.04),
                    mix(bg, Color::WHITE, 0.6),
                    mix(bg, Color::BLACK, 0.13),
                    mix(bg, Color::BLACK, 0.11),
                ),
            };
            c.sunken = c.panel;
        }
        let on = [c.bg, c.panel, c.layer, c.sunken, c.active];
        c.fg = reach(paint.text.map_or(c.fg, super::rgb), &on, 7., dark);
        c.muted = reach(mix(c.fg, c.bg, 0.36), &on, 4.6, dark);
        c.strong = reach(mix(c.bg, c.fg, 0.4), &on[..4], 3.1, dark);
        let accent = paint.accent.map(super::rgb);
        if let Some(own) = accent.or((!neutral).then_some(c.mint)) {
            c.mint = reach(own, &on, 4.6, dark);
            c.send = c.mint
        } else {
            c.mint = c.fg;
            c.send = reach(c.send, &on[..1], 4.6, dark)
        }
        for tone in [&mut c.gold, &mut c.red, &mut c.success, &mut c.copper] {
            *tone = reach(*tone, &on, 4.6, dark)
        }
        c.own = c.mint;
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readable(name: &str, c: Ink) {
        let on = [c.bg, c.panel, c.layer, c.sunken, c.active];
        for (role, tone) in [
            ("fg", c.fg),
            ("muted", c.muted),
            ("mint", c.mint),
            ("red", c.red),
        ] {
            for (i, ground) in on.iter().enumerate() {
                let ratio = contrast(tone, *ground);
                assert!(ratio >= 4.5, "{name}: {role} on {i} is {ratio:.2}");
            }
        }
        for ground in &on[..4] {
            let tone = c.copper_text();
            let ratio = contrast(tone, mix(*ground, tone, crate::kit::TINT));
            assert!(ratio >= 4.5, "{name}: copper is {ratio:.2}");
        }
        assert!(contrast(c.send, c.bg) >= 4.5, "{name}: button");
        assert!(contrast(c.strong, c.layer) >= 3., "{name}: strong");
        for provider in huddlemux_core::connection::Connection::providers() {
            let ratio = contrast(c.provider(provider), c.bg);
            assert!(ratio >= 4.5, "{name}: {provider} is {ratio:.2}");
        }
        assert!(c.panel != c.bg && c.layer != c.panel, "{name}: alike");
    }
    #[test]
    fn ready_colours_are_readable_and_stay_as_they_are_written() {
        for (at, (name, dark, ground, _, _)) in READY.iter().enumerate() {
            for base in 1..7 {
                let c = Ink::palette(base, true).painted(Paint::ready(at));
                assert_eq!((c.dark, number(c.bg)), (*dark, *ground), "{name}");
                readable(name, c)
            }
        }
    }
    #[test]
    fn any_colour_that_is_typed_gives_a_theme_that_can_be_read() {
        // Not chosen by chance: every corner, and what lies between them.
        let steps = [0x00, 0x40, 0x80, 0xbf, 0xff_u32];
        let all = steps
            .iter()
            .flat_map(|r| steps.iter().map(move |g| (r << 16) | (g << 8)));
        let all: Vec<u32> = all.flat_map(|rg| steps.map(|b| rg | b)).collect();
        for (i, &ground) in all.iter().enumerate() {
            let paint = Paint {
                ground: Some(ground),
                text: Some(all[(i * 7) % all.len()]),
                accent: Some(all[(i * 13) % all.len()]),
            };
            for base in [1, 2] {
                readable(&written(ground), Ink::palette(base, true).painted(paint))
            }
            let only = Paint {
                text: Some(ground),
                ..Paint::default()
            };
            readable("text", Ink::palette(3, true).painted(only));
        }
    }
    #[test]
    fn a_colour_is_read_as_people_write_it() {
        assert_eq!(read("#181818"), Some(0x181818));
        assert_eq!(read(" fF00aa "), Some(0xff00aa));
        assert_eq!(read("#fa0"), Some(0xffaa00));
        for wrong in ["", "#", "#12", "#12345", "kırmızı", "#gggggg", "#1234567"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        assert_eq!(written(0xab), "#0000AB");
    }
    #[test]
    fn a_theme_is_copied_and_pasted() {
        let c = Ink::palette(3, true);
        let paint = Paint::found(&c.shared()).unwrap();
        assert_eq!(paint.ground, Some(number(c.bg)));
        assert_eq!(paint.accent, Some(number(c.mint)));
        let other = r##"theme-v1:{"theme":{"surface":"#101112","ink":"#ffffff","accent":"#0af"}}"##;
        let paint = Paint::found(other).unwrap();
        assert_eq!(
            (paint.ground, paint.accent),
            (Some(0x101112), Some(0x00aaff))
        );
        for wrong in [
            "",
            "merhaba",
            "{}",
            r#"{"accent":"\#fff"}"#,
            r#"{"ground":5}"#,
        ] {
            assert_eq!(Paint::found(wrong), None, "{wrong}");
        }
    }
}
