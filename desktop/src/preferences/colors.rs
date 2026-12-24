//! Whether Ortak is light or dark, its themes, and colours of the user's own.
use super::{Set, named, picture};
use crate::{
    app::{App, Msg},
    extra,
    kit::{self, field, group, setting, tip},
    layer::focusable,
    navigation::tool,
    theme::{
        ACCENTS, Ink, Paint, THEMES,
        paint::{self, READY},
        surface,
    },
    toast::Toast,
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Border, Color, Task,
    widget::{Row, button, column, container, row, space, tooltip},
};

/// A colour to choose.
const DOT: f32 = 20.;
/// Between a picture or a dot and the line around it.
const AROUND: f32 = 3.;
const CARD: f32 = 150.;
const ACCENT_HINT: &str = "Seçili olanlar, bağlantılar ve ana düğmeler bu rengi alır.";
/// The name of colours that are of no ready theme.
const OWN: &str = "Kendi renklerin";
/// Light first, as the pictures stand.
const MODES: [&str; 3] = ["Sistem", "Açık", "Koyu"];

/// One of the three colours that can be typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Accent,
    Ground,
    Text,
}
#[derive(Clone, Debug)]
pub enum Act {
    Typed(bool, Part, String),
    /// What was typed is done.
    Done,
    Copy(bool),
    Paste(bool),
    Pasted(bool, Option<String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Colors(act).into()
    }
}
/// What stands in a field while it is written in.
pub type Typed = Option<(bool, Part, String)>;

fn names(dark: bool) -> impl Iterator<Item = (String, Set)> {
    let own = (1..THEMES.len() as u8).filter(move |id| crate::theme::is_dark(*id) == dark);
    let own = own.map(move |id| (THEMES[id as usize].to_owned(), Set::Half(dark, id)));
    let ready = READY.iter().enumerate().filter(move |(_, r)| r.1 == dark);
    let ready = ready.map(move |(at, r)| (r.0.to_owned(), Set::Paint(dark, Paint::ready(at))));
    own.chain(ready)
}
impl App {
    pub(super) fn colors(&self, c: Ink) -> El<'_> {
        let p = &self.prefs;
        let dark = p.dark(self.system_dark);
        let mode = match p.theme {
            0 => 0,
            _ if dark => 2,
            _ => 1,
        };
        let cards = MODES.iter().enumerate().map(|(n, name)| {
            let (night, day) = (p.ink(true), p.ink(false));
            let drawn = match n {
                0 => picture::picture(day, Some(night)),
                1 => picture::picture(day, None),
                _ => picture::picture(night, None),
            };
            mode_card(name, drawn, mode == n, Set::Mode(n as u8), c)
        });
        let cards = Row::with_children(cards).spacing(12).wrap();
        let modes = named(
            "Renk modu",
            "tema koyu açık sistem",
            column![
                crate::lang::text("Renk modu").size(14).color(c.fg),
                small(
                    "Sistem seçiliyken Windows açık ya da koyu olunca Huddlemux da değişir.",
                    c.muted
                ),
                cards
            ]
            .spacing(8),
        );
        let halves: &[bool] = match mode {
            0 => &[false, true],
            1 => &[false],
            _ => &[true],
        };
        let themes = halves
            .iter()
            .map(|&half| Some(self.theme_row(half, mode == 0, c)));
        let rows = std::iter::once(Some(modes)).chain(themes);
        let own = match dark {
            true => "Koyu temanın renkleri",
            false => "Açık temanın renkleri",
        };
        let tones = [
            Some(self.accents(dark, c)),
            Some(self.tone_row(dark, Part::Ground, c)),
            Some(self.tone_row(dark, Part::Text, c)),
        ];
        column![group("Görsel stil", rows, c), group(own, tones, c)]
            .spacing(22)
            .into()
    }
    fn theme_row(&self, dark: bool, both: bool, c: Ink) -> El<'_> {
        let p = &self.prefs;
        let paint = p.paint(dark);
        let ready = (0..READY.len()).find(|at| Paint::ready(*at) == paint);
        let chosen = match ready {
            Some(at) => READY[at].0,
            None if !paint.plain() => OWN,
            None => THEMES[p.half(dark) as usize],
        };
        let mut all: Vec<String> = names(dark).map(|(name, _)| name).collect();
        if chosen == OWN {
            all.push(OWN.into())
        }
        let choose = move |name: String| {
            let found = names(dark).find(|(other, _)| *other == name);
            found.map_or(Msg::Seen, |(_, set)| set.into())
        };
        let title = match (both, dark) {
            (false, _) => "Tema",
            (_, true) => "Koyu tema",
            (_, false) => "Açık tema",
        };
        let control = row![
            tool("copy", "Temayı kopyala", Act::Copy(dark).into(), c),
            tool(
                "pull",
                "Kopyaladığın temayı uygula",
                Act::Paste(dark).into(),
                c
            ),
            kit::pick(all, Some(chosen.to_owned()), choose, c)
        ];
        let words =
            "Hazır renkler. Kopyaladığın bir temayı başka bir bilgisayarda yapıştırabilirsin.";
        setting(title, words, control.spacing(4).align_y(Center), c)
    }
    /// The colour of what is chosen and of what can be pressed.
    fn accents(&self, dark: bool, c: Ink) -> El<'_> {
        let own = self.prefs.paint(dark).accent.is_some();
        let plain = Ink::palette(self.prefs.half(dark), dark);
        let all = ACCENTS.iter().enumerate().map(|(n, (name, ..))| {
            let n = n as u8;
            let chosen = !own && self.prefs.accent == n;
            let msg = Msg::from(Set::Accent(n));
            let dot = button(swatch(plain.accent(n).send, Color::TRANSPARENT))
                .padding(AROUND)
                .on_press(msg.clone())
                .style(move |_, status| {
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    let edge = match (chosen, hot) {
                        (true, _) => c.fg,
                        (_, true) => c.strong,
                        _ => Color::TRANSPARENT,
                    };
                    button::Style {
                        background: None,
                        border: Border::default().rounded(DOT).width(2).color(edge),
                        ..Default::default()
                    }
                });
            tip(focusable(dot.into(), msg), *name, tooltip::Position::Top)
        });
        let dots = Row::with_children(all).spacing(4);
        let control = row![dots, self.tone_field(dark, Part::Accent, c)];
        let control = control.spacing(10).align_y(Center);
        setting("Vurgu rengi", ACCENT_HINT, control, c)
    }
    fn tone_row(&self, dark: bool, part: Part, c: Ink) -> El<'_> {
        let (title, words) = match part {
            Part::Ground => (
                "Arka plan",
                "Kenar çubuğu, kartlar ve kutular bu renkten türetilir.",
            ),
            _ => (
                "Ön plan",
                "Yazılar. Okunmayan bir renk okunana kadar açılır ya da koyulaşır.",
            ),
        };
        setting(title, words, self.tone_field(dark, part, c), c)
    }
    fn tone_field(&self, dark: bool, part: Part, c: Ink) -> El<'_> {
        let ink = self.prefs.ink(dark);
        let tone = match part {
            Part::Accent => ink.mint,
            Part::Ground => ink.bg,
            Part::Text => ink.fg,
        };
        let typed = self.extra.typed.as_ref();
        let typed = typed.filter(|(half, own, _)| (*half, *own) == (dark, part));
        let text = typed.map_or_else(|| paint::written(paint::number(tone)), |(.., t)| t.clone());
        let line = field("#RRGGBB", &text)
            .width(104)
            .font(crate::theme::mono())
            .on_input(move |s| Act::Typed(dark, part, s).into())
            .on_submit(Act::Done.into());
        row![swatch(tone, c.strong), line]
            .spacing(8)
            .align_y(Center)
            .into()
    }
    pub(crate) fn colors_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Typed(dark, part, text) => {
                let text: String = text.chars().take(9).collect();
                let tone = paint::read(&text).filter(|_| text.trim_start_matches('#').len() == 6);
                self.extra.typed = Some((dark, part, text));
                tone.map_or_else(Task::none, |tone| self.tone(dark, part, tone))
            }
            Act::Done => {
                let typed = self.extra.typed.take();
                let tone = typed.and_then(|(dark, part, text)| {
                    paint::read(&text).map(|tone| (dark, part, tone))
                });
                tone.map_or_else(Task::none, |(dark, part, tone)| self.tone(dark, part, tone))
            }
            Act::Copy(dark) => {
                let copied = iced::clipboard::write(self.prefs.ink(dark).shared());
                Task::batch([copied, self.toast(Toast::new("Tema kopyalandı."))])
            }
            Act::Paste(dark) => {
                iced::clipboard::read().map(move |text| Act::Pasted(dark, text).into())
            }
            Act::Pasted(dark, text) => {
                self.extra.typed = None;
                match text.as_deref().and_then(Paint::found) {
                    Some(paint) => self.set(Set::Paint(dark, paint)),
                    None => {
                        let words = "Panoda bir tema yok. Önce başka bir Huddlemux’ta “Temayı kopyala”ya bas.";
                        self.toast(Toast::error(words))
                    }
                }
            }
        }
    }
    fn tone(&mut self, dark: bool, part: Part, tone: u32) -> Task<Msg> {
        let mut paint = self.prefs.paint(dark);
        let place = match part {
            Part::Accent => &mut paint.accent,
            Part::Ground => &mut paint.ground,
            Part::Text => &mut paint.text,
        };
        *place = Some(tone);
        self.set(Set::Paint(dark, paint))
    }
}
fn swatch<'a>(tone: Color, edge: Color) -> El<'a> {
    container(space().width(DOT).height(DOT))
        .style(move |_| surface(tone, edge, DOT / 2.))
        .into()
}
fn mode_card<'a>(name: &'a str, drawn: El<'a>, chosen: bool, set: Set, c: Ink) -> El<'a> {
    let msg: Msg = set.into();
    let face = container(drawn).height(picture::HEIGHT).padding(AROUND);
    let face = button(face)
        .padding(0)
        .width(CARD)
        .on_press(msg.clone())
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (edge, width) = match (chosen, hot) {
                (true, _) => (c.mint, 2.),
                (_, true) => (c.strong, 1.),
                _ => (c.edge, 1.),
            };
            let border = Border::default().rounded(picture::CORNER + AROUND);
            button::Style {
                background: None,
                border: border.width(width).color(edge),
                ..Default::default()
            }
        });
    let name = small(name, if chosen { c.fg } else { c.muted });
    column![focusable(face.into(), msg), container(name).center_x(CARD)]
        .spacing(6)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{Page, SettingsTab},
        testing::Window,
    };

    fn app() -> App {
        let mut a = App::new().0;
        a.prefs = Default::default();
        a.system_dark = true;
        (a.page, a.preferences) = (Page::Settings, SettingsTab::Look);
        a
    }
    #[test]
    fn a_mode_brings_back_the_theme_that_was_chosen_for_it() {
        let mut a = app();
        let _ = a.update(Set::Theme(4).into());
        let _ = a.update(Set::Mode(1).into());
        assert_eq!((a.prefs.theme, a.ink().dark()), (2, false));
        let _ = a.update(Set::Half(false, 6).into());
        let _ = a.update(Set::Mode(2).into());
        assert_eq!(a.prefs.theme, 4);
        let _ = a.update(Set::Mode(0).into());
        assert_eq!(a.ink().bg, Ink::palette(4, true).bg);
        a.system_dark = false;
        assert_eq!(a.ink().bg, Ink::palette(6, true).bg);
        // Nobody makes a dark theme the light one.
        let _ = a.update(Set::Half(false, 3).into());
        assert_eq!(a.prefs.day, 6);
    }
    #[test]
    fn colours_that_are_typed_are_seen_everywhere_and_stay() {
        let mut a = app();
        let typed = |a: &mut App, part, text: &str| {
            let _ = a.update(Act::Typed(true, part, text.into()).into());
        };
        typed(&mut a, Part::Ground, "#18");
        assert!(a.prefs.paint(true).plain());
        typed(&mut a, Part::Ground, "#181818");
        typed(&mut a, Part::Accent, "5fb0ff");
        let _ = a.update(Act::Done.into());
        let ink = a.ink();
        assert_eq!(paint::number(ink.bg), 0x181818);
        let found = crate::theme::colors(&a.theme().unwrap());
        assert_eq!(
            (found.bg, found.mint, found.panel),
            (ink.bg, ink.mint, ink.panel)
        );
        let texts = Window::new().texts(&a);
        assert!(texts.iter().any(|t| t == "Görsel stil"), "{texts:?}");
        let read = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
        assert_eq!(read.paint, a.prefs.paint);
        // The light half keeps its own.
        assert!(a.prefs.paint(false).plain());
        let (_, first) = a.prefs.changed(SettingsTab::Look);
        a.prefs.put(Set::Several(first));
        assert_eq!(a.ink().bg, Ink::palette(1, true).bg);
    }
    #[test]
    fn a_pasted_theme_is_used_and_other_words_are_refused() {
        let mut a = app();
        let text = Ink::palette(5, true).shared();
        let _ = a.update(Act::Pasted(true, Some(text)).into());
        assert_eq!(a.ink().bg, Ink::palette(5, true).bg);
        let before = a.prefs.paint;
        let _ = a.update(Act::Pasted(true, Some("merhaba".into())).into());
        assert!(a.prefs.paint == before && a.toast.is_some());
        // A ready one takes all three places.
        let (_, set) = names(true).find(|(name, _)| name == "Nord").unwrap();
        let _ = a.update(set.into());
        assert_eq!(paint::number(a.ink().bg), 0x2e3440);
    }
}
