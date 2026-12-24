//! The place where the context of a chat was full: one line, and behind it what
//! Claude Code wrote down to go on with.
use super::step::pressed;
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg},
    navigation::tool,
    theme::{Ink, surface},
    view::{El, glyph, line, small},
};
use iced::{
    Alignment::{Center, End},
    Color,
    Length::Fill,
    widget::{column, container, row},
};

/// Height of the line.
pub(crate) const HEIGHT: f32 = 28.;
const TITLE: &str = "Konuşma özetlendi";
const WHY: &str = "Bağlam dolunca konuşmanın buraya kadarki bölümünün yerini bu özet alır.";

/// The line. Behind it there is more to read.
pub(crate) fn divider<'a>(open: bool, at: Option<i64>, msg: Msg, c: Ink) -> El<'a> {
    let at = at.map(|at| small(huddlemux_core::time::clock(at), c.muted));
    let words = row![
        text(TITLE).size(13).color(c.muted),
        at,
        glyph(if open { "down" } else { "next" }, c.muted, 13.)
    ];
    let words = words.spacing(7).align_y(Center).height(HEIGHT);
    let rule = || container(line(c)).width(Fill);
    row![rule(), pressed(words, 0., msg), rule()]
        .spacing(12)
        .align_y(Center)
        .into()
}

impl App {
    pub(crate) fn recap<'a>(&'a self, i: usize, d: &'a Doc, c: Ink) -> El<'a> {
        let at = d.at.filter(|_| self.prefs.clock);
        let head = divider(d.open, at, Msg::Unfold(i), c);
        if !d.open {
            return head;
        }
        let copy = tool("copy", "Özeti kopyala", Msg::Copy(i), c);
        let foot = row![container(small(WHY, c.muted)).width(Fill), copy];
        let texts = (0..d.pieces.len()).map(|n| self.prose(i, d, n, c));
        let body = column(texts).push(line(c)).push(foot.align_y(Center));
        let sheet = container(body.spacing(12)).padding([14, 18]).width(Fill);
        let sheet = sheet.style(move |_| surface(c.sunken, Color::TRANSPARENT, 12.));
        column![head, sheet].spacing(6).align_x(End).into()
    }
}
