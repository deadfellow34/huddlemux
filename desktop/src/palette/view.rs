//! How the palette looks: a field, the rows it finds, and the keys that work.
use super::{End, FIELD, Go, Item, LIST, Level, Move, Sign};
use crate::{
    app::{App, Msg},
    fit::fit,
    kit::{bare_field, keys, mark, scroll, scroll_beside},
    layer::pointed,
    navigation::tool,
    shortcuts::spelled,
    sidebar::order::when,
    theme::{Ink, RADIUS, control, raised, surface, weight},
    view::{El, glyph, icon, line, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Border, Color, Length,
    Length::Fill,
    Padding, Task,
    border::{Radius, left, right},
    font::Weight,
    widget::{Column, button, column, container, opaque, operation, row, scrollable, space, stack},
};

const WIDTH: f32 = 608.;
const EDGE: f32 = 16.;
/// Room around the rows, so their tint stays off the outline of the card.
const INSET: f32 = 8.;
const HEAD: f32 = 52.;
const FOOT: f32 = 38.;
pub(super) const ROW: f32 = 36.;
/// A row with a line from a message under its title.
const TALL: f32 = 56.;
pub(super) const GROUP: f32 = 30.;
const MOST: f32 = 400.;
/// Widest a note beside a title gets.
const NOTE: f32 = 210.;
const SIGN: f32 = 16.;

fn height(items: &[Item], i: usize) -> f32 {
    let headed = !items[i].head.is_empty();
    let first = i == 0 || items[i].head != items[i - 1].head;
    let row = if items[i].quote.is_some() { TALL } else { ROW };
    row + if headed && first { GROUP } else { 0. }
}

impl App {
    fn palette_place(&self) -> (f32, f32) {
        let top = (self.height * 0.13).clamp(EDGE, 120.);
        let room = self.height - top - EDGE - HEAD - FOOT - 2. * INSET - 2.;
        (top, room.clamp(ROW, MOST))
    }
    /// Scrolls just as far as the highlighted row needs.
    pub(super) fn palette_reveal(&mut self) -> Task<Msg> {
        let (_, room) = self.palette_place();
        let p = &mut self.palette;
        if p.items.is_empty() {
            return Task::none();
        }
        let tops = |n: usize| (0..n).map(|i| height(&p.items, i)).sum::<f32>();
        let (above, total) = (tops(p.at), tops(p.items.len()));
        let below = above + height(&p.items, p.at);
        let shown = room.min(total);
        let y = if above < p.offset {
            above
        } else if below > p.offset + shown {
            below - shown
        } else {
            return Task::none();
        };
        p.offset = y;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y })
    }

    pub(crate) fn palette_view(&self, c: Ink) -> El<'_> {
        let p = &self.palette;
        let (top, room) = self.palette_place();
        let deep = p.level != Level::All;
        let lead: El = if deep {
            tool("back", "Geri", Move::Back.into(), c)
        } else {
            container(icon("search", c.muted)).center(34).into()
        };
        let place = deep.then(|| {
            container(small(p.level.title(), c.fg))
                .padding([3, 9])
                .style(move |_| surface(c.active, Color::TRANSPARENT, 7.))
        });
        let hint = if p.level == Level::Chats {
            self.chat_search_hint()
        } else {
            p.level.ask()
        };
        let field = bare_field(hint, &p.typed)
            .id(FIELD)
            .size(16)
            .on_input(|s| Move::Typed(s).into())
            .on_submit(Move::Enter.into());
        let head = row![lead, place, field]
            .spacing(6)
            .align_y(Center)
            .height(HEAD)
            .padding([0, 10]);

        let total: f32 = (0..p.items.len()).map(|i| height(&p.items, i)).sum();
        let mut list = Column::new().width(Fill);
        for (i, item) in p.items.iter().enumerate() {
            let new = i == 0 || p.items[i - 1].head != item.head;
            if new && !item.head.is_empty() {
                list = list.push(group(item.head, c))
            }
            list = list.push(self.palette_row(i, item, c))
        }
        let body: El = if p.items.is_empty() {
            self.palette_empty(c)
        } else if total > room {
            scroll_beside(list, 4.)
                .id(LIST)
                .on_scroll(|v| Move::Scrolled(v.absolute_offset().y).into())
                .height(room)
                .into()
        } else {
            scroll(list).id(LIST).height(Length::Shrink).into()
        };
        let card = column![
            head,
            line(c),
            container(body).padding(INSET),
            line(c),
            self.palette_foot(c)
        ];
        let card = opaque(
            container(card)
                .width(WIDTH.min(self.width - 2. * EDGE))
                .style(move |_| raised(c.layer, c.rim(), 14., true)),
        );
        let place = container(card)
            .center_x(Fill)
            .padding(Padding::ZERO.top(top));
        stack![self.scrim(Msg::Popup(None), true), place].into()
    }
    fn palette_empty(&self, c: Ink) -> El<'_> {
        let p = &self.palette;
        let (title, more) = if self.palette.hunting() {
            (
                "Mesajlar aranıyor…",
                "Son kullandığın sohbetten geriye doğru.",
            )
        } else if self.scanning && self.library.rows.is_empty() {
            ("Geçmiş okunuyor…", "Sohbetler birazdan burada olur.")
        } else if p.level == Level::Files && self.project_files().is_none() {
            match self.files_trouble() {
                "" => (
                    "Dosyalar okunuyor…",
                    "Büyük bir projede birkaç saniye sürebilir.",
                ),
                why => ("Dosyalar okunamadı.", why),
            }
        } else if p.typed.trim().is_empty() {
            ("Burada henüz bir şey yok.", "Esc ile geri dönebilirsin.")
        } else {
            let words = match p.level {
                Level::Chats if p.hunt.is_some() => "Ne başlıklarda ne mesajlarda geçiyor.",
                Level::Merge => "Dal adı veya son commit’inin başlığını yaz.",
                Level::Files => "Dosyanın adından ya da yolundan birkaç harf yaz.",
                _ => "Sohbet başlığı, proje, asistan, komut veya ayar adı yaz.",
            };
            ("Eşleşme yok.", words)
        };
        let words = column![
            crate::lang::text(title).size(14).color(c.fg),
            small(more, c.muted)
        ];
        container(words.spacing(5).align_x(Center))
            .center_x(Fill)
            .padding([34, 12])
            .into()
    }
    fn palette_foot(&self, c: Ink) -> El<'_> {
        let p = &self.palette;
        let key = |combo: &str, words: &'static str| {
            row![keys(combo, c), small(words, c.muted)]
                .spacing(7)
                .align_y(Center)
        };
        let enter = match p.items.get(p.at).map(|i| &i.go) {
            Some(Go::Into(_)) => "listeyi aç",
            Some(Go::With(_)) => "mesajlarda ara",
            Some(Go::Not(_)) | None => "seç",
            Some(Go::Say(_) | Go::Stay(_)) => "seç",
        };
        let out = if p.way.is_empty() { "kapat" } else { "geri" };
        let mut foot = row![key("↑ ↓", "gez"), key("Enter", enter), key("Esc", out)]
            .push(space().width(Fill))
            .spacing(18)
            .align_y(Center)
            .height(FOOT)
            .padding([0, 14]);
        if self.palette.hunting() && !p.items.is_empty() {
            foot = foot.push(small("Mesajlar aranıyor…", c.muted))
        } else if let Some(scope) = self.hunt_scope() {
            foot = foot.push(small(scope, c.muted))
        } else if p.rest > 0 {
            foot = foot.push(small(format!("{} sonuç daha var", p.rest), c.muted))
        } else if p.level == Level::All && p.typed.is_empty() {
            foot = foot.push(key(">", "yalnızca komutlar"))
        }
        foot.into()
    }
    fn palette_row(&self, i: usize, item: &Item, c: Ink) -> El<'_> {
        let on = i == self.palette.at;
        let can = item.can();
        let sign: El = match item.sign {
            Sign::Icon(name) => glyph(name, if on && can { c.fg } else { c.muted }, SIGN),
            Sign::Mark(provider) => mark(provider, SIGN, c),
            Sign::Theme(0) => both(c),
            Sign::Theme(id) => swatch(Ink::palette(id, self.system_dark), c),
        };
        let title = match item.named() {
            true => crate::fit::own(&item.title),
            false => fit(&item.title),
        };
        let title = title
            .size(14.)
            .width(Fill)
            .color(if can { c.fg } else { c.muted });
        let note = (!item.note.is_empty())
            .then(|| container(fit(&item.note).size(12.5).color(c.muted)).max_width(NOTE));
        let body = row![sign, title, note, self.palette_end(item, c)]
            .spacing(11)
            .align_y(Center);
        let (body, height): (El, f32) = match &item.quote {
            None => (body.height(Fill).into(), ROW),
            Some(quote) => {
                let line = crate::fit::own(&quote.text)
                    .size(13.)
                    .width(Fill)
                    .color(c.muted)
                    .lit(quote.at.clone(), c.gold);
                let line = container(line).padding(Padding::ZERO.left(SIGN + 11.));
                (column![body, line].spacing(4).into(), TALL)
            }
        };
        let face = button(container(body).center_y(Fill))
            .width(Fill)
            .height(height)
            .padding([0, 10])
            .style(move |t, s| control(t, s, on && can))
            .on_press_maybe(can.then(|| Move::Run(i).into()));
        pointed(face.into(), (!on).then(|| Move::Over(i).into()))
    }
    fn palette_end(&self, item: &Item, c: Ink) -> Option<El<'_>> {
        if let Go::Not(why) = item.go {
            return Some(small(why, c.muted));
        }
        Some(match &item.end {
            End::Nothing if matches!(item.go, Go::Into(_)) => glyph("next", c.muted, 14.),
            End::Nothing => return None,
            End::Keys(combo) => small(spelled(combo), c.muted),
            End::Text(words) => small(words, c.muted),
            End::On => icon("check", c.fg),
            End::Chat(tab, last) => {
                let tab = tab.and_then(|id| self.tabs.iter().find(|t| t.id == id));
                match tab.and_then(|t| t.standing(c)) {
                    Some(state) => state.view(),
                    None if *last > 0 => small(when(*last, time::now()), c.muted),
                    None => return None,
                }
            }
            End::Here => small(crate::lang::pick("Açık", "Open"), c.muted),
        })
    }
}
fn group<'a>(name: &'static str, c: Ink) -> El<'a> {
    let name = crate::lang::text(name)
        .size(12)
        .font(weight(Weight::Medium))
        .color(c.muted);
    container(name)
        .padding(Padding::ZERO.left(10).bottom(6))
        .align_bottom(GROUP)
        .into()
}
/// The theme that follows the system: half of each.
fn both<'a>(c: Ink) -> El<'a> {
    let half = |dark, round: Radius| {
        let page = Ink::palette(0, dark).bg;
        let half = container(space()).width(SIGN / 2.).height(SIGN);
        half.style(move |_| {
            container::Style::default()
                .background(page)
                .border(Border::default().rounded(round))
        })
    };
    let round = RADIUS.min(5.);
    let halves = row![half(false, left(round)), half(true, right(round))];
    let edge = container(space())
        .width(SIGN)
        .height(SIGN)
        .style(move |_| surface(Color::TRANSPARENT, c.strong, round));
    stack![halves, edge].into()
}
/// The page of a theme with its accent on it.
fn swatch<'a>(theme: Ink, c: Ink) -> El<'a> {
    let dot = container(space()).width(6).height(6).style(move |_| {
        container::Style::default()
            .background(theme.mint)
            .border(Border::default().rounded(3))
    });
    container(dot)
        .center(SIGN)
        .style(move |_| surface(theme.bg, c.strong, RADIUS.min(5.)))
        .into()
}
