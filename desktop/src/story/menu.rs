//! The menu behind the dots of a message.
use crate::lang::text;
use crate::{
    app::{App, Doc, Menu, Msg, Page, Popup},
    beside::{self, beside},
    branch::{self, EDIT, HERE},
    fit::fit,
    kit::{mark, tip},
    layer::held,
    navigation::{card, entry, toggle},
    side,
    theme::Ink,
    titles,
    touched::BARE,
    turn::Attempt,
    view::{El, line},
};
use huddlemux_core::failure::{Failure, Kind};
use iced::{
    Alignment::Center,
    Length::Fill,
    Rectangle, Task,
    advanced::widget::Id,
    widget::{Column, container, hover, row, tooltip},
};

const WIDTH: f32 = 260.;

fn name(i: usize) -> Id {
    Id::from(format!("dots-{i}"))
}
/// Looks where the dots of a message are, so that its menu can open there.
pub(crate) fn find(i: usize) -> Task<Msg> {
    beside::find(name(i)).map(Msg::PopupAt)
}
fn note<'a>(words: &'a str, c: Ink) -> El<'a> {
    let words = text(words).size(12).line_height(1.45).color(c.muted);
    container(words).padding([6, 9]).into()
}

impl App {
    /// The dots of a message. They stay pressed while their menu is open.
    pub(crate) fn dots(&self, i: usize, hint: &'static str, c: Ink) -> El<'_> {
        let what = Popup::Message(i);
        let dots = toggle("more", hint, Msg::Popup(Some(what)), self.dotted(i), c);
        container(dots).id(name(i)).into()
    }
    /// The menu of this message is open.
    fn dotted(&self, i: usize) -> bool {
        self.popup == Some(Popup::Message(i))
    }
    /// The actions of a message, seen while the pointer is on it or its menu is open.
    pub(crate) fn uncovered<'a>(
        &self,
        i: usize,
        message: impl Into<El<'a>>,
        actions: impl Into<El<'a>>,
    ) -> El<'a> {
        held(hover(message, actions), self.dotted(i))
    }
    pub(crate) fn message_menu(&self, i: usize, at: Option<Rectangle>, c: Ink) -> El<'_> {
        let doc = self.current().docs.get(i);
        let rows = doc.map_or_else(Column::new, |d| self.message_rows(i, d, c));
        beside(card(rows, WIDTH, c), at)
    }
    fn message_rows<'a>(&'a self, i: usize, d: &'a Doc, c: Ink) -> Column<'a, Msg> {
        let mut rows = Column::new().spacing(2);
        if let Some(a) = &d.attempt {
            rows = rows.push(who(a, c)).push(line(c));
            if let Some(f) = &a.failure {
                for row in self.failure_rows(i, a, f, c) {
                    rows = rows.push(row)
                }
            }
        }
        if d.answered() {
            rows = rows.push(entry("copy", "Kopyala", Msg::Copy(i), false, c));
            if self.extra.suite.pro.speaks() {
                rows = rows.push(entry(
                    "stop",
                    "Sesli okumayı durdur",
                    crate::suite::Act::SpeakStop.into(),
                    false,
                    c,
                ));
            }
        }
        if !d.raw.is_empty() {
            let words = if d.raw_view {
                "Biçimli göster"
            } else {
                "Biçimsiz metni göster"
            };
            rows = rows.push(entry("file", words, Msg::Select(i), false, c))
        }
        if d.user && !d.raw.trim().is_empty() {
            for (sign, words, anew) in [("write", EDIT, true), ("branch", HERE, false)] {
                let msg = branch::Act::From(i, anew).into();
                rows = rows.push(entry(sign, words, msg, false, c))
            }
            let msg = crate::returned::Act::Ask(i).into();
            rows = rows.push(entry("undo", crate::returned::HERE, msg, false, c));
            let msg = crate::shelf::Act::New(Some(i)).into();
            rows = rows.push(entry("quote", "İstem olarak kaydet…", msg, false, c))
        }
        if d.answered() || d.user {
            let msg = crate::remind::Act::Open(Some(i)).into();
            rows = rows.push(entry("bell", crate::remind::HERE, msg, false, c))
        }
        if d.answered() && self.asks_aside() {
            let msg = side::Act::Open(Some(i)).into();
            rows = rows.push(entry("ask", "Yan soru sor…", msg, false, c))
        }
        let touched = d.attempt.as_ref().and_then(|a| a.touched.as_ref());
        if let Some(why) = touched.and_then(|t| t.unknown.as_ref()) {
            rows = rows.push(line(c)).push(note(why, c));
            if why == BARE {
                let msg = Msg::Page(Page::Git);
                rows = rows.push(entry("git", "Git sayfasını aç", msg, false, c))
            }
        }
        rows
    }
    fn failure_rows<'a>(&self, i: usize, a: &Attempt, f: &Failure, c: Ink) -> Vec<El<'a>> {
        let t = self.current();
        let row = |sign, words, msg, on| entry(sign, words, msg, on, c);
        let mut rows = Vec::new();
        if f.kind == Kind::Quota {
            rows.push(row(
                "swap",
                "Yedek asistanla sürdür",
                crate::suite::Act::FailoverNow.into(),
                false,
            ));
            rows.push(row("link", "Asistan seç", Msg::Menu(Menu::Model), false));
            rows.push(row("bars", "Kullanımı aç", Msg::Page(Page::Usage), false))
        }
        let asked = t.asked_by(a.input);
        let ready = asked && i + 1 == t.docs.len() && a.remaining() == 0;
        if ready && matches!(f.kind, Kind::Login | Kind::Missing) {
            let msg = Msg::Retry(t.id, a.id);
            rows.push(row("refresh", "Yeniden dene", msg, false))
        }
        let links = Msg::Page(Page::Connections);
        rows.push(row("link", "Bağlantılar", links, false));
        if asked {
            rows.push(row("write", "Düzenle", Msg::EditAgain(a.input), false))
        }
        let more = Msg::Details(a.id);
        rows.push(row("pulse", "Teknik ayrıntılar", more, a.details));
        rows
    }
}
/// Which model answered. The tip has the name a command takes.
fn who(a: &Attempt, c: Ink) -> El<'_> {
    let words = match a.model.as_str() {
        "" => "Model bildirilmedi".to_owned(),
        id => titles::model(id),
    };
    let words = fit(words).size(12.5).color(c.muted).width(Fill);
    let who = row![mark(a.connection.provider(), 14., c), words].spacing(9);
    let who = container(who.align_y(Center)).padding([6, 9]);
    if a.model.is_empty() {
        return who.into();
    }
    tip(who, a.model.clone(), tooltip::Position::Top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{WINDOW, Window};

    const GAP: f32 = 4.;

    /// A conversation longer than the window.
    fn app() -> App {
        let (mut a, _) = App::new();
        for n in 0..12 {
            a.tab().add_doc(Doc::new(true, format!("Soru {n}")));
            a.tab().add_doc(Doc::new(false, format!("Yanıt {n}")))
        }
        a
    }
    fn open(w: &mut Window, a: &mut App, i: usize) -> Rectangle {
        let task = a.update(Msg::Popup(Some(Popup::Message(i))));
        assert!(
            a.popup_at.is_none(),
            "nothing is drawn before the place is known"
        );
        for msg in w.carry(a, task) {
            let _ = a.update(msg);
        }
        a.popup_at.unwrap_or_else(|| panic!("no place for {i}"))
    }

    #[test]
    fn the_menu_opens_at_the_dots_of_its_message() {
        let mut a = app();
        let mut w = Window::new();
        w.texts(&a);
        w.settle(&mut a);
        let last = a.current().docs.len() - 1;
        let under = |row: Rectangle, dots: Rectangle| {
            // The words of a row begin about 46 points into the menu.
            let menu = row.x - 46.;
            assert!(
                (menu - 2. ..menu + WIDTH).contains(&dots.x),
                "{row:?} {dots:?}"
            );
            let below = row.y - dots.y - dots.height;
            assert!((GAP..130.).contains(&below), "{row:?} {dots:?}")
        };
        let dots = open(&mut w, &mut a, last);
        under(w.spot(&a, "Kopyala").unwrap(), dots);
        // The dots are found where the list has moved them.
        let _ = a.update(Msg::Escape);
        assert!(a.popup.is_none());
        w.wheel(&mut a, 60.);
        let lower = open(&mut w, &mut a, last);
        assert!((lower.y - dots.y - 60.).abs() < 2., "{lower:?} {dots:?}");
        // A message of the user has a menu too.
        let _ = a.update(Msg::Escape);
        let dots = open(&mut w, &mut a, last - 5);
        under(w.spot(&a, "Biçimsiz metni göster").unwrap(), dots);
        // Another size moves everything, so the menu closes.
        let _ = a.update(Msg::Size(iced::Size::new(WINDOW.width, 560.)));
        assert!(a.popup.is_none());
    }

    #[test]
    fn a_message_out_of_view_opens_its_menu_under_the_header() {
        let mut a = app();
        let mut w = Window::new();
        w.texts(&a);
        let _ = a.update(Msg::Popup(Some(Popup::Message(99))));
        let _ = a.update(Msg::PopupAt(None));
        let at = a.popup_at.unwrap();
        assert!(at.x > WINDOW.width - 40. && at.y < 60., "{at:?}");
        // The message is gone, and nothing falls over it.
        assert!(w.spot(&a, "Kopyala").is_none());
    }
}
