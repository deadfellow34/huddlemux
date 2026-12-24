//! Notes between the lines that they are about, over the message box, and in a
//! window with all of them.
use super::{Act, Along, FIELD, Kept, Noting, Remark, talk};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    composer::MOST,
    dialog::Dialog,
    diff::{Between, Offer, Page},
    fit::fit,
    kit::{Look, press, press_small, sends, sheet, tip, writing},
    layer::focusable,
    navigation::small_tool,
    platform::Prefs,
    theme::{Ink, control, mono, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::Fill,
    Padding, Rectangle, Task,
    advanced::widget::{Id, Operation, operate, operation::Outcome},
    font::Weight,
    keyboard::{Key, key::Named},
    widget::{Column, Row, button, column, container, row, space, text_editor, tooltip},
};
use std::any::Any;

/// Widest note between the lines, and its room to both sides.
const CARD: f32 = 680.;
const SIDE: f32 = 14.;
/// Width of the window with all notes.
const WINDOW: f32 = 560.;

/// The notes of a chat, for a page that shows lines.
#[derive(Clone, Copy)]
pub(crate) struct Board<'a> {
    along: &'a Along,
    /// What a review found.
    finds: &'a [Remark],
    /// The review ran in this repository below the project, and names files from there.
    nest: Option<&'a str>,
    noting: Option<&'a Noting>,
    prefs: &'a Prefs,
    c: Ink,
}
impl<'a> Board<'a> {
    /// What stands between the lines of a file. The path is the one that the
    /// assistant finds it by.
    pub fn between(self, path: &str, page: &Page, room: f32) -> Between<'a> {
        let (mut cards, mut loose) = (Vec::new(), Vec::new());
        for remark in self.along.remarks.iter().filter(|r| r.path == path) {
            let open = self.noting.filter(|noting| noting.key == remark.key);
            let place = remark.place(page);
            let face = match open {
                Some(noting) => field(noting, remark.about(), self.prefs, self.c),
                None => card(remark, place.is_none(), self.c),
            };
            let face = between(face, room);
            match place {
                // Whoever writes goes on writing when other notes come and go.
                Some(lines) if open.is_some() => cards.insert(0, (lines, face)),
                Some(lines) => cards.push((lines, face)),
                None => loose.push(face),
            }
        }
        let own = match self.nest {
            Some(nest) => crate::git::inside(path, nest),
            None => Some(path),
        };
        for find in self.finds.iter().filter(|f| own == Some(&*f.path)) {
            match find.place(page) {
                Some(lines) => cards.push((lines, between(found(find, false, self.c), room))),
                // Somebody has written there since. Lines that are not shown say nothing.
                None if find.beside(page) => loose.push(between(found(find, true, self.c), room)),
                None => {}
            }
        }
        let path = path.to_owned();
        let take =
            move |page: &Page, lines| Act::New(Box::new(Remark::new(&path, page, lines))).into();
        Between {
            loose,
            cards,
            take: Some(Box::new(take)),
        }
    }
}
/// Something in its place between the lines.
pub(super) fn between(face: El<'_>, room: f32) -> El<'_> {
    let wide = (room - 2. * SIDE).min(CARD);
    container(container(face).width(wide))
        .padding(Padding::from([4., SIDE]).bottom(8))
        .into()
}
/// The keys of the field: those that send keep the note, Escape gives it up.
fn keys(press: text_editor::KeyPress, enter: bool) -> Option<text_editor::Binding<Msg>> {
    let focused = matches!(press.status, text_editor::Status::Focused { .. });
    if focused && press.key == Key::Named(Named::Escape) {
        return Some(text_editor::Binding::Custom(Act::Leave.into()));
    }
    sends(press, enter, Act::Done.into())
}
pub(super) fn field<'a>(noting: &'a Noting, about: String, prefs: &Prefs, c: Ink) -> El<'a> {
    let enter = prefs.enter;
    let hint = match noting.picks {
        true => "Bu satırlar için sorun (isteğe bağlı)",
        false => "Bu satırlarda ne değişsin?",
    };
    let words = writing(&noting.words, FIELD, c)
        .placeholder(crate::lang::say(hint))
        .max_height(160)
        .key_binding(move |press| keys(press, enter))
        .on_action(|action| Act::Write(action).into());
    let ready = noting.picks || !noting.words.text().trim().is_empty();
    let save = press_small("Ekle", Look::Primary, ready.then(|| Act::Done.into()));
    let when = match noting.picks {
        true => "Seçtiğin öbür satırlarla birlikte gider",
        false => "Mesajınla birlikte gider",
    };
    let when = format!("{when} ({})", prefs.send_keys());
    let save = tip(save, when, tooltip::Position::Bottom);
    let leave = press_small("Vazgeç", Look::Outline, Some(Act::Undo.into()));
    let bar = row![small(about, c.muted), space().width(Fill), leave, save];
    container(column![words, bar.spacing(6).align_y(Center)].spacing(8))
        .padding(8)
        .style(move |_| surface(c.bg, c.strong, 10.))
        .into()
}
fn words<'a>(words: &'a str, c: Ink) -> El<'a> {
    crate::lang::own(words.trim())
        .size(13)
        .line_height(1.45)
        .color(c.fg)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}
fn tools<'a>((change, drop): (Act, Act), c: Ink) -> El<'a> {
    row![
        small_tool("rename", "Düzenle", change.into(), false, c),
        small_tool("trash", "Sil", drop.into(), false, c)
    ]
    .into()
}
fn own(remark: &Remark) -> (Act, Act) {
    (Act::Change(remark.key), Act::Drop(remark.key))
}
/// `lost`: the lines that it is about are not in the diff any more.
fn card<'a>(remark: &'a Remark, lost: bool, c: Ink) -> El<'a> {
    let (about, tone) = match lost {
        true => (format!("{}, satır değişmiş", remark.about()), c.gold),
        false => (remark.about(), c.muted),
    };
    noted((about, tone), &remark.text, own(remark), c)
}
/// What a review says about a line.
fn found<'a>(find: &'a Remark, lost: bool, c: Ink) -> El<'a> {
    let (about, tone) = match lost {
        true => (
            format!("İnceleme, satır {}, satır değişmiş", find.line()),
            c.gold,
        ),
        false => (format!("İnceleme, satır {}", find.line()), c.muted),
    };
    let act = |takes| Some(Act::Find(find.key, takes).into());
    let head = row![
        glyph("eye", tone, 14.),
        container(small(about, tone)).width(Fill),
        press_small("Geç", Look::Plain, act(false)),
        press_small("Mesaja ekle", Look::Outline, act(true))
    ];
    let head = head.spacing(7).align_y(Center);
    let words = container(words(&find.text, c)).padding(Padding::ZERO.right(8));
    container(column![head, words].spacing(4))
        .padding(Padding::from([6, 6]).left(12).bottom(10))
        .width(Fill)
        .style(move |_| surface(c.layer, c.strong, 10.))
        .into()
}
/// Chosen lines, with the question about them if there is one.
pub(super) fn picked<'a>(key: usize, about: String, asked: &'a str, c: Ink) -> El<'a> {
    let asked = match asked.trim().is_empty() {
        true => "Seçildi, sorusuz gidecek.",
        false => asked,
    };
    let acts = (Act::Asked(key), Act::Unpick(key));
    noted((about, c.muted), asked, acts, c)
}
/// Why the line above cannot be chosen.
pub(super) fn held<'a>(why: &'a str, c: Ink) -> El<'a> {
    let line = row![glyph("info", c.muted, 13.), small(why, c.muted)];
    container(line.spacing(7).align_y(Center))
        .padding(Padding::from([3., SIDE]))
        .into()
}
fn noted<'a>((about, tone): (String, Color), said: &'a str, acts: (Act, Act), c: Ink) -> El<'a> {
    let head = row![
        glyph("write", tone, 14.),
        container(small(about, tone)).width(Fill),
        tools(acts, c)
    ];
    let words = container(words(said, c)).padding(Padding::ZERO.right(8));
    container(column![head.spacing(7).align_y(Center), words].spacing(2))
        .padding(Padding::from([4, 6]).left(12).bottom(10))
        .width(Fill)
        .style(move |_| surface(c.layer, c.edge, 10.))
        .into()
}
/// Looks for selected lines, on the page or in the window over it.
pub(super) fn selected() -> Task<Msg> {
    struct Find(Option<Msg>);
    impl Operation<Msg> for Find {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            each(self)
        }
        fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Any) {
            if let Some(offer) = state.downcast_mut::<Offer>() {
                self.0 = offer.0.take()
            }
        }
        fn finish(&self) -> Outcome<Msg> {
            Outcome::Some(Act::Selected(self.0.clone().map(Box::new)).into())
        }
    }
    operate(Find(None))
}

fn named<'a>(sign: &str, words: String, c: Ink) -> El<'a> {
    let words = row![glyph(sign, c.muted, 14.), small(words, c.fg)];
    words.spacing(7).align_y(Center).into()
}
/// Something that goes with the message: a press shows it, the cross takes it
/// away.
fn chip<'a>(
    face: El<'a>,
    (hint, show): (&'a str, Act),
    (away, off): (&'a str, Act),
    c: Ink,
) -> El<'a> {
    let face = button(container(face).center_y(Fill))
        .padding(Padding::ZERO.left(10).right(6))
        .height(Fill)
        .style(|theme, status| control(theme, status, false))
        .on_press(show.clone().into());
    let face = tip(
        focusable(face.into(), show.into()),
        hint,
        tooltip::Position::Top,
    );
    let off = small_tool("close", away, off.into(), false, c);
    container(row![face, off].align_y(Center))
        .height(30)
        .padding(1)
        .style(move |_| surface(c.sunken, c.edge, 10.))
        .into()
}
impl App {
    pub(crate) fn board(&self, c: Ink) -> Board<'_> {
        let t = self.current();
        Board {
            along: &t.along,
            finds: self.finds(),
            nest: t.nested(),
            // The window with all notes has the field.
            noting: t.noting.as_ref().filter(|n| !t.listing && !n.picks),
            prefs: &self.prefs,
            c,
        }
    }
    /// What goes with the message, over its words.
    pub(crate) fn beside_words(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let along = &t.along;
        if along.is_empty() {
            return None;
        }
        let notes = along.written().next().map(|_| {
            let words = named("write", along.noted(), c);
            let show = ("Göster veya değiştir", Act::List(true));
            chip(words, show, ("Notları çıkar", Act::Clear), c)
        });
        let pastes = along.pastes.iter().map(|paste| {
            let act = |act| Act::Paste(paste.key, act);
            let words = named("file", format!("{} yapıştırıldı", paste.much()), c);
            let show = ("Göster veya kutuya yaz", act(Kept::Show(true)));
            chip(words, show, ("Metni çıkar", act(Kept::Drop)), c)
        });
        let cuts = along.cuts(t.draft.text().trim_end().len());
        let talks = along.talks.iter().zip(cuts).map(|(talk, cut)| {
            let show = ("Eklenecek metni göster", talk::Do::Show(talk.key, true));
            let off = ("Sohbeti çıkar", talk::Do::Drop(talk.key));
            let act = |(hint, act)| (hint, Act::Talk(act));
            chip(talk.face(cut, c), act(show), act(off), c)
        });
        let list = Row::with_children(talks.chain(pastes).chain(notes));
        let list = list.spacing(8).wrap().vertical_spacing(8);
        // Nobody should find out by pressing a button that does nothing.
        let long = t.draft.text().len();
        let long = long + along.size(long);
        let long = (long > MOST).then(|| {
            let words = format!(
                "Mesaj {} KiB, en fazla {} KiB olabilir. Bir metni çıkar veya kısalt.",
                long.div_ceil(1024),
                MOST / 1024
            );
            let words = fit(words).size(12.).color(c.gold).width(Fill);
            row![glyph("warn", c.gold, 13.), words]
                .spacing(6)
                .align_y(Center)
        });
        Some(
            container(column![list, long].spacing(8))
                .padding(Padding::from([0, 4]).bottom(10))
                .into(),
        )
    }
    /// The way from the lines back to the message that the notes go with.
    pub(crate) fn notes_way<'a>(&self, c: Ink) -> Option<El<'a>> {
        let along = &self.current().along;
        let count = along.written().count();
        let msg = Msg::from(Act::Go);
        let face = row![
            glyph("write", c.fg, 15.),
            text(count)
                .size(13)
                .color(c.fg)
                .font(weight(Weight::Medium))
        ];
        let face = button(face.spacing(6).align_y(Center).height(Fill))
            .height(28)
            .padding([0, 9])
            .on_press(msg.clone())
            .style(move |theme, status| button::Style {
                border: Border::default().rounded(8).width(1).color(c.edge),
                ..control(theme, status, false)
            });
        let hint = format!("{} mesajını bekliyor. Mesaja dön", along.noted());
        let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom);
        (count > 0).then_some(face)
    }
    /// The window with all notes of the message.
    pub(crate) fn notes_window(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        if !t.listing {
            return None;
        }
        let what = "Mesajını gönderince satırlarıyla birlikte asistana gider.";
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let rows = t.along.remarks.iter().map(|remark| {
            let open = t.noting.as_ref().filter(|n| n.key == remark.key);
            open.map_or_else(
                || told(remark, c),
                |n| field(n, remark.about(), &self.prefs, c),
            )
        });
        let clear = press("Hepsini sil", Look::Danger, Some(Act::Clear.into()));
        let leave = Msg::from(Act::List(false));
        let dialog = Dialog {
            sign: glyph("write", c.muted, 18.),
            title: t.along.noted(),
            body: Column::new()
                .push(what)
                .push(sheet(rows, Padding::from([10, 12]), c)),
            bar: row![clear, press("Tamam", Look::Primary, Some(leave.clone()))],
            width: WINDOW,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
}
/// A note in the window: its file, the line that it is about, and its words.
fn told<'a>(remark: &'a Remark, c: Ink) -> El<'a> {
    let place = match remark.numbers() {
        Some(numbers) => format!("{}:{numbers}", remark.path),
        None => remark.path.clone(),
    };
    let head = row![
        fit(place)
            .size(13.)
            .font(weight(Weight::Medium))
            .color(c.fg)
            .width(Fill),
        tools(own(remark), c)
    ];
    let code = crate::fit::own(remark.code())
        .size(12.)
        .font(mono())
        .color(c.muted);
    let code = container(code.width(Fill))
        .padding([4, 8])
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 6.));
    column![head.align_y(Center), code, words(&remark.text, c)]
        .spacing(6)
        .into()
}
