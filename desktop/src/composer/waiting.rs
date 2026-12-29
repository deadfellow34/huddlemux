//! What can be done with a message that waits in the queue. The button that hands it to the
//! running answer stands in one column, editing and removing are always there, and where the
//! message stands in the queue is changed in the menu behind the dots.
use crate::lang::text;
use crate::{
    app::{App, Msg, Popup},
    beside::{self, beside},
    follow::{Action, State},
    kit::tip,
    layer::focusable,
    navigation::{SMALL, card, entry, small_tool},
    theme::{Ink, control, weight},
    view::{El, glyph, small},
};
use huddlemux_core::queue::Entry;
use iced::{
    Alignment::Center,
    Length::Fill,
    Rectangle, Task,
    advanced::widget::Id,
    font::Weight,
    widget::{Column, button, container, row, space, tooltip},
};

/// The one name of handing a message to the answer that runs.
pub(crate) const INTO: &str = "Yanıta ilet";
const HINT: &str = "Yanıtı kesmeden asistana iletir";
/// It goes there when the assistant has read the one before it.
pub(crate) const GOES: &str = "İletilecek";
const GOES_HINT: &str = "Önceki mesaj okununca gider. Yanıt bitince göndermek için bas.";
/// The column of that button, with its word and without it.
const WIDE: f32 = 108.;
const MENU: f32 = 220.;

fn name(id: u64) -> Id {
    Id::from(format!("waiting-{id}"))
}
/// Looks where the dots of a waiting message are, so that its menu can open there.
pub(crate) fn find(id: u64) -> Task<Msg> {
    beside::find(name(id)).map(Msg::PopupAt)
}
/// How the rows of the queue are drawn, all in the same way.
#[derive(Clone, Copy)]
pub(super) struct Lanes {
    /// Some of them can go into the answer, so all keep the room for the button.
    pub steers: bool,
    /// There is more than one, so they can be moved.
    pub moves: bool,
    /// The button has room for its word.
    pub roomy: bool,
}
impl Lanes {
    /// What stands at the end of a row.
    pub fn tools<'a>(self, f: &State, one: &Entry, open: bool, c: Ink) -> El<'a> {
        let id = one.id;
        let tool = |sign, hint, action| small_tool(sign, hint, Msg::Queue(action), false, c);
        let dots = self.moves.then(|| {
            let msg = Msg::Popup(Some(Popup::Waiting(id)));
            container(small_tool("more", "Sıradaki yeri", msg, open, c)).id(name(id))
        });
        row![
            self.steers.then(|| self.lead(f, one, c)),
            tool("rename", "Düzenle", Action::Edit(id)),
            tool("close", "Sıradan çıkar", Action::Remove(id)),
            dots
        ]
        .spacing(4)
        .align_y(Center)
        .into()
    }
    /// The button that hands the message to the answer, or its room.
    fn lead<'a>(self, f: &State, one: &Entry, c: Ink) -> El<'a> {
        let width = if self.roomy { WIDE } else { SMALL };
        let (words, hint, msg, on) = if f.wants_steer(one.id) {
            (GOES, GOES_HINT, Msg::Queue(Action::Keep(one.id)), true)
        } else if f.goes_in(one) {
            (INTO, HINT, Msg::Queue(Action::Into(one.id)), false)
        } else {
            return space().width(width).into();
        };
        let tone = c.link();
        let label = self.roomy.then(|| {
            let words = text(words).size(12).font(weight(Weight::Medium));
            words.color(tone).wrapping(text::Wrapping::None)
        });
        let face = row![glyph("push", tone, 14.), label].spacing(5);
        let face = button(container(face.align_y(Center)).center(Fill))
            .width(width)
            .height(SMALL)
            .padding(0)
            .style(move |t, s| {
                let mut style = control(t, s, false);
                if s == button::Status::Active {
                    let tint = if on { 0.2 } else { 0.08 };
                    style.background = Some(tone.scale_alpha(tint).into());
                }
                style.border = style.border.width(1).color(tone.scale_alpha(0.35));
                style
            })
            .on_press(msg.clone());
        tip(focusable(face.into(), msg), hint, tooltip::Position::Top)
    }
}
impl App {
    /// The menu behind the dots of a waiting message.
    pub(crate) fn waiting_menu(&self, id: u64, at: Option<Rectangle>, c: Ink) -> El<'_> {
        let rows = self.current().followups.queue.rows();
        let place = rows.iter().position(|e| e.id == id);
        let mut list = Column::new().spacing(2);
        match place {
            None => list = list.push(small("Bu mesaj artık sırada değil.", c.muted)),
            Some(i) => {
                let last = i + 1 == rows.len();
                let ways = [
                    (i > 0, "rise", "Öne al", Action::Earlier(id)),
                    (!last, "down", "Bir aşağı taşı", Action::Later(id)),
                    (!last, "queue", "Sona al", Action::End(id)),
                ];
                for (_, sign, title, action) in ways.into_iter().filter(|(may, ..)| *may) {
                    list = list.push(entry(sign, title, Msg::Queue(action), false, c))
                }
            }
        }
        beside(card(list, MENU, c), at)
    }
}
