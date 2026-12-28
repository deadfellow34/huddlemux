//! How Ortak looks: colours, sizes and what stands beside the messages.
use super::{Set, named, set::ZOOMS};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    fonts,
    kit::{self, Look, group, press, segmented, setting, stepper, switch},
    platform::Prefs,
    theme::Ink,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, row},
};

/// The face that Ortak draws with by itself.
const REGULAR: &str = "Varsayılan";

impl App {
    pub(super) fn look_settings(&self, c: Ink) -> El<'_> {
        let p = &self.prefs;
        let zooms = ZOOMS.map(|n| (percent(n), n == p.zoom, Set::Zoom(n).into()));
        let zooms = segmented(zooms.iter().map(|(t, on, m)| (*t, *on, Msg::clone(m))), c);
        let font = stepper(
            format!("{} px", p.font),
            (p.font > 13).then(|| Set::Font(p.font - 1).into()),
            (p.font < 22).then(|| Set::Font(p.font + 1).into()),
            c,
        );
        let first = Prefs::default().font;
        let normal = (p.font != first)
            .then(|| press("Sıfırla", Look::Outline, Some(Set::Font(first).into())));
        let gauges = [(0, "Geniş"), (1, "Dar"), (2, "Gizli")]
            .map(|(n, title)| (title, p.gauges == n, Set::Gauges(n).into()));
        let spacing = [(0, "Sıkı"), (1, "Normal"), (2, "Rahat")]
            .map(|(n, title)| (title, p.line_spacing == n, Set::LineSpacing(n).into()));
        let density = [
            ("Rahat", !p.compact, Set::Compact(false).into()),
            ("Kompakt", p.compact, Set::Compact(true).into()),
        ];
        let widths = [(0, "Dar"), (1, "Normal"), (2, "Geniş"), (3, "Tam")]
            .map(|(n, title)| (title, p.chat_width == n, Set::ChatWidth(n).into()));
        let sizes = [
            Some(setting(
                "Arayüz boyutu",
                "Yazılar, düğmeler ve boşluklar birlikte büyür.",
                zooms,
                c,
            )),
            Some(setting(
                "Mesaj yazısı",
                "Yalnızca sohbetteki yazıyı ve mesaj kutusunu değiştirir.",
                row![normal, font].spacing(10).align_y(Center),
                c,
            )),
            Some(setting(
                "Satır aralığı",
                "Mesaj ve kod bloklarındaki satır yüksekliği.",
                segmented(spacing, c),
                c,
            )),
            Some(setting(
                "Mesaj yoğunluğu",
                "Sohbet içindeki mesajlar arasındaki dikey boşluk.",
                segmented(density, c),
                c,
            )),
            Some(setting(
                "Sohbet genişliği",
                "Geniş ekranlarda okuma sütununun en fazla genişliği.",
                segmented(widths, c),
                c,
            )),
        ];
        let beside = [
            Some(setting(
                "Sade arayüz",
                "Araçlar, dikte, plan, çaba ve alt ajan düğmeleri gizlenir. Aramadan ve komutlarla yine açılırlar.",
                switch(p.simple, Set::Simple(!p.simple).into(), c),
                c,
            )),
            Some(setting(
                "Belirgin kaydırma çubukları",
                "Kaydırma çubuklarının kalınlığını ve kontrastını artırır.",
                switch(
                    p.bold_scrollbars,
                    Set::BoldScrollbars(!p.bold_scrollbars).into(),
                    c,
                ),
                c,
            )),
            Some(setting(
                "Saatleri göster",
                "Mesaj saatleri, gün ayraçları ve yanıt süresi.",
                switch(p.clock, Set::Clock(!p.clock).into(), c),
                c,
            )),
            Some(setting(
                "Bağlam ve kota",
                "Mesaj kutusunun altındaki göstergeler.",
                segmented(gauges, c),
                c,
            )),
        ];
        let still = if self.calm {
            "Sistemde hareketi azalt seçili, geçişler bu yüzden kapalı."
        } else {
            "Menüler ve pencereler yerine kayarak gelir. Sistemde hareketi azalt seçiliyse gelmez."
        };
        let motion = switch(p.motion, Set::Motion(!p.motion).into(), c);
        let motion = [Some(setting("Geçişler", still, motion, c))];
        column![
            self.colors(c),
            group("Yazı tipi", self.faces(c), c),
            group("Boyut", sizes, c),
            group("Sohbetin çevresi", beside, c),
            group("Hareket", motion, c)
        ]
        .spacing(22)
        .into()
    }
    /// The faces for text and for code, with 5 curated visual quick-pick cards + full dropdown.
    fn faces(&self, c: Ink) -> [Option<El<'_>>; 3] {
        let p = &self.prefs;
        let offer = fonts::offer();
        let one = |title,
                   sample,
                   glyph_preview: &'static str,
                   own: &str,
                   all: &[&'static str],
                   plain: iced::Font,
                   set: fn(String) -> Set| {
            let names = std::iter::once(REGULAR).chain(all.iter().copied());
            // One that is gone stays chosen, so that it can be seen and changed.
            let gone = (!own.is_empty() && !all.contains(&own)).then(|| own.to_owned());
            let names: Vec<_> = names.map(str::to_owned).chain(gone).collect();
            let chosen = Some(if own.is_empty() { REGULAR } else { own }.to_owned());
            let choose = move |name: String| {
                let own = if name == REGULAR { String::new() } else { name };
                set(own).into()
            };
            let face = fonts::sample(own).unwrap_or(plain);
            let words = column![
                text(title).size(14).color(c.fg),
                text(sample).size(13).font(face).color(c.muted)
            ];
            let words = words.spacing(3).width(Fill);
            let head = row![words, kit::pick(names, chosen, choose, c)]
                .spacing(24)
                .align_y(Center);

            // Top 5 curated quick-pick visual cards rendered in their own real font face.
            let quick: Vec<&'static str> = std::iter::once(REGULAR)
                .chain(all.iter().copied().take(4))
                .collect();
            let cards = quick.into_iter().map(|name| {
                let active = (name == REGULAR && own.is_empty()) || own == name;
                let preview_font = if name == REGULAR {
                    plain
                } else {
                    fonts::sample(name).unwrap_or(plain)
                };
                let short = if name == "Segoe UI Variable Text" {
                    "Segoe Variable"
                } else {
                    name
                };
                let target = if name == REGULAR {
                    String::new()
                } else {
                    name.to_owned()
                };
                let title = if name == REGULAR {
                    text(REGULAR)
                } else {
                    crate::lang::own(short.to_owned())
                };
                let card_body = column![
                    iced::widget::text(glyph_preview)
                        .size(18)
                        .font(preview_font)
                        .color(if active { c.fg } else { c.muted }),
                    title
                        .size(11.5)
                        .font(crate::theme::weight(if active {
                            iced::font::Weight::Semibold
                        } else {
                            iced::font::Weight::Normal
                        }))
                        .color(if active { c.fg } else { c.muted }),
                ]
                .spacing(2)
                .align_x(Center);
                El::from(
                    iced::widget::button(card_body)
                        .padding([6, 10])
                        .style(move |theme, status| {
                            let c = crate::theme::colors(theme);
                            let hot = matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            );
                            let (bg, border) = if active {
                                (c.copper.scale_alpha(0.14), c.copper.scale_alpha(0.6))
                            } else if hot {
                                (c.active, c.strong)
                            } else {
                                (c.sunken, c.edge)
                            };
                            iced::widget::button::Style {
                                background: Some(bg.into()),
                                text_color: if active { c.fg } else { c.muted },
                                border: iced::Border::default().rounded(8.).width(1).color(border),
                                ..Default::default()
                            }
                        })
                        .on_press(set(target).into()),
                )
            });
            let strip = iced::widget::Row::with_children(cards)
                .spacing(6)
                .wrap()
                .vertical_spacing(6);
            El::from(column![head, strip].spacing(10))
        };
        let system = crate::theme::system_face();
        let words = "Pijamalı hasta yağız şoföre çabucak güvendi. 0123456789";
        let code = "let ağırlık = [0, 1, 2]; // İşçi, ürün O0 l1";
        let waits = fonts::waits(&p.face, &p.code_face);
        let note = "Yeni yazı tipi, Huddlemux’u kapatıp açtığında her yere uygulanır.";
        let mono = fonts::system_mono();
        [
            Some(named(
                "Arayüz ve mesaj yazı tipi",
                "font",
                one(
                    "Arayüz ve mesajlar",
                    words,
                    "Aa",
                    &p.face,
                    &offer.text,
                    system,
                    Set::Face,
                ),
            )),
            Some(named(
                "Kod yazı tipi",
                "font",
                one(
                    "Kod",
                    code,
                    "{}",
                    &p.code_face,
                    &offer.code,
                    mono,
                    Set::CodeFace,
                ),
            )),
            waits.then(|| {
                row![glyph("info", c.gold, 14.), small(note, c.muted)]
                    .spacing(7)
                    .align_y(Center)
                    .into()
            }),
        ]
    }
}
fn percent(n: u16) -> &'static str {
    match n {
        90 => "%90",
        110 => "%110",
        125 => "%125",
        150 => "%150",
        _ => "%100",
    }
}
