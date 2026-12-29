//! The bell with the number of chats that have something for the user, and the list under it.
use super::{Act, Row};
use crate::{
    app::{App, Msg, Popup},
    beside, fit,
    kit::{scroll, tip},
    layer::focusable,
    navigation::{MENU_LIST, SMALL, card},
    sidebar::heading,
    stand::Stand,
    theme::{Ink, control, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::{Fill, Shrink},
    Padding, Task,
    advanced::widget::Id,
    font::Weight,
    widget::{Column, button, column, container, row, stack, tooltip},
};

const NAME: &str = "bell";
pub(crate) const TITLE: &str = "Seni bekleyenler";
const WIDTH: f32 = 380.;
const ROW: f32 = 50.;

impl App {
    /// The same press closes it again.
    pub(super) fn open_bell(&mut self) -> Task<Msg> {
        let open = self.popup == Some(Popup::Bell);
        self.close_popup();
        self.bar_shuts();
        (self.menu, self.projects, self.popup_at) = (None, false, None);
        if open {
            return crate::app::focus();
        }
        self.popup = Some(Popup::Bell);
        beside::find(Id::new(NAME)).map(Msg::PopupAt)
    }
    /// `side`: that of a button beside it.
    pub(crate) fn bell(&self, side: f32, c: Ink) -> El<'_> {
        let rows = self.all_waiting();
        let calls = rows.iter().filter(|(_, row)| row.calls()).count();
        let urgent = rows.iter().any(|(_, row)| row.stand == Stand::Waits);
        let tone = if urgent { c.gold } else { c.muted };
        let size = if side > SMALL { 17. } else { 15. };
        let count = (calls > 0).then(|| {
            let words = crate::lang::text(calls.min(99)).size(12.);
            words.font(weight(Weight::Semibold)).color(c.fg)
        });
        let wide = if count.is_some() { Shrink } else { side.into() };
        let face = row![glyph("bell", tone, size), count];
        let face = container(face.spacing(5).align_y(Center));
        let open = self.popup == Some(Popup::Bell);
        let msg = Msg::from(Act::Bell);
        let face = button(face.center_x(wide).center_y(side))
            .padding([0., if calls > 0 { 7. } else { 0. }])
            .style(move |t, s| control(t, s, open))
            .on_press(msg.clone());
        let hint = match calls {
            0 => TITLE.to_owned(),
            n => format!("{n} sohbet seni bekliyor"),
        };
        let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom);
        container(face).id(NAME).into()
    }
    pub(crate) fn bell_menu(&self, c: Ink) -> El<'_> {
        let rows = self.all_waiting();
        let (calls, runs): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(_, row)| row.calls());
        let title = fit::fit(TITLE).size(14.).color(c.fg);
        let title = title.font(weight(Weight::Semibold)).width(Fill);
        let title = container(title).padding(Padding::from([6, 10]));
        let mut list = Column::new().spacing(1);
        if calls.is_empty() {
            let none = small("Seni bekleyen sohbet yok.", c.muted);
            list = list.push(container(none).padding([4, 10]))
        }
        for (window, row) in calls {
            list = list.push(self.bell_row(window, row, c))
        }
        if !runs.is_empty() {
            list = list.push(heading("Çalışanlar", c))
        }
        for (window, row) in runs {
            list = list.push(self.bell_row(window, row, c))
        }
        let list = scroll(list).id(MENU_LIST).height(Shrink);
        let list = container(list).max_height((self.height - 120.).max(3. * ROW));
        let menu = card(column![title, list].spacing(2), WIDTH, c);
        let menu = beside::beside(menu, self.popup_at);
        stack![self.scrim(Msg::Escape, false), menu].into()
    }
    fn bell_row(&self, window: String, row: Row, c: Ink) -> El<'static> {
        let mut home = row.home();
        // In the window of another computer the name of this one would be missed.
        if row.place.is_empty() && self.there().is_some() {
            let here = crate::lang::say("Bu bilgisayar");
            home = match home.is_empty() {
                true => here.into_owned(),
                false => format!("{home} · {here}"),
            }
        }
        let state = row.standing(window.is_empty(), c).view();
        let hint = Self::row_hint(&row);
        let msg = Msg::from(Act::Go(window, row.key));
        let words = column![
            fit::own(row.title).size(13.5).color(c.fg).width(Fill),
            row![state, fit::raw(home).size(12.).color(c.muted).width(Fill)]
                .spacing(8)
                .align_y(Center)
        ];
        let face = button(container(words.spacing(3)).center_y(Fill))
            .width(Fill)
            .height(ROW)
            .padding([0, 10])
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
    }
}
