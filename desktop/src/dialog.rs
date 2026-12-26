//! A question or a form in front of the page: a card in the middle of the
//! window. A press beside it says no. Its buttons are always in view: what
//! stands above them scrolls when the window is too low for it.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{more_below, scroll_beside},
    theme::{Ink, raised, weight},
    view::El,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    font::Weight,
    widget::{Column, Row, column, container, opaque, row, space, stack},
};

pub(crate) const BODY: &str = "dialog-body";
const INSIDE: f32 = 18.;
const OUTSIDE: f32 = 24.;
/// Height that everything but the body takes: the margins, the title and the
/// buttons with the gaps between them.
const AROUND: f32 = 2. * (OUTSIDE + INSIDE) + 22. + 36. + 2. * 14.;
const LOWEST: f32 = 80.;

pub(crate) struct Dialog<'a> {
    pub sign: El<'a>,
    pub title: String,
    /// What it says and asks for, from top to bottom.
    pub body: Column<'a, Msg>,
    /// Its buttons, at the right end of the last line.
    pub bar: Row<'a, Msg>,
    pub width: f32,
    /// What a press beside it does.
    pub leave: Msg,
}

impl App {
    pub(crate) fn dialog<'a>(&'a self, dialog: Dialog<'a>, c: Ink) -> El<'a> {
        self.dialog_with_toolbar(dialog, None, c)
    }
    /// Keep optional controls within the same height budget as the scrolling list.
    pub(crate) fn dialog_with_toolbar<'a>(
        &'a self,
        dialog: Dialog<'a>,
        toolbar: Option<El<'a>>,
        c: Ink,
    ) -> El<'a> {
        let title = text(dialog.title)
            .size(16)
            .font(weight(Weight::Semibold))
            .color(c.fg)
            .width(Fill);
        let head = row![dialog.sign, title].spacing(10).align_y(Center);
        let bar = row![space().width(Fill), dialog.bar.spacing(8).align_y(Center)];
        let body = scroll_beside(dialog.body.spacing(14), 6.).width(Fill);
        let body = more_below(body, BODY, 0., c.layer, c);
        let room = (self.height - AROUND).max(LOWEST);
        // Keep search and dismissal in place while a query narrows the results.
        let body = match toolbar {
            Some(tools) => container(column![tools, body].spacing(14)).height(room),
            None => container(body).max_height(room),
        };
        let card = column![head, body, bar].spacing(14);
        let card = container(card)
            .padding(INSIDE)
            .width(Fill)
            .style(move |_| raised(c.layer, c.rim(), 16., true));
        let card = self.arrives(opaque(card), 10.);
        let place = container(container(card).max_width(dialog.width))
            .padding(OUTSIDE)
            .center(Fill);
        opaque(stack![self.scrim(dialog.leave, true), place].width(Fill))
    }
}
