//! Words that somebody marks in the chat. A small bar beside them takes them into
//! the message as a quote, asks an assistant beside the chat about them or copies
//! them.
mod hold;
mod part;
#[cfg(feature = "visual-test")]
mod scenes;
#[cfg(test)]
mod tests;

use crate::lang::text;
use crate::{
    app::{App, Msg, Page},
    kit::tip,
    layer::focusable,
    shortcuts::spelled,
    side,
    theme::{Ink, control, raised},
    toast::Toast,
    view::{El, glyph},
};
pub(crate) use hold::hold;
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{button, container, row, tooltip},
};
pub(crate) use part::{Drag, Key, part};
#[cfg(feature = "visual-test")]
pub(crate) use scenes::SCENES;
use std::sync::Arc;

/// Why there is nothing to quote.
pub(crate) const FIRST: &str = "Önce bir yanıtta yazı seç";

/// Words that are marked, and the chat that they are marked in.
pub type Marked = (u64, Arc<str>);
#[derive(Clone, Debug)]
pub enum Act {
    /// These words are marked now, or none are.
    Marked(u64, Option<Arc<str>>),
    Add,
    Aside,
    /// An assistant beside the chat translates them, or says them in plain words.
    Reword(side::Reword),
    Copy,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Quote(act)
    }
}
/// The words as a quote in Markdown, with room below for what is said about them.
pub(crate) fn quoted(words: &str) -> String {
    let line = |line: &str| match line.trim_end() {
        "" => ">\n".to_owned(),
        line => format!("> {line}\n"),
    };
    let lines: String = words.trim_matches('\n').lines().map(line).collect();
    format!("{lines}\n")
}

impl App {
    /// The words that are marked in the chat in view.
    pub(crate) fn marked(&self) -> Option<&str> {
        let here = |(tab, _): &&Marked| *tab == self.current().id && self.page == Page::Chat;
        let marked = self.marked.as_ref().filter(here);
        marked.map(|(_, words)| &**words)
    }
    pub(crate) fn quote_act(&mut self, act: Act) -> Task<Msg> {
        if let Act::Marked(tab, words) = act {
            self.marked = words.map(|words| (tab, words));
            return Task::none();
        }
        let Some(words) = self.marked().map(str::to_owned) else {
            return self.toast(Toast::new(format!("{FIRST}.")));
        };
        // They stay marked for whoever can add them only later.
        if !matches!(act, Act::Add) || self.no_adding().is_none() {
            self.marked = None
        }
        match act {
            Act::Marked(..) => Task::none(),
            Act::Add => self.add_to_message(&quoted(&words)),
            Act::Aside => self.update(side::Act::About(words).into()),
            Act::Reword(how) => self.reword(words, how),
            Act::Copy => self.update(Msg::CopyText(words)),
        }
    }
    /// What can be done with the marked words.
    pub(crate) fn marked_bar<'a>(&self, c: Ink) -> Option<El<'a>> {
        self.marked()?;
        let way = |sign, words, hint: String, act: Option<Act>| -> El<'a> {
            let ink = if act.is_some() { c.fg } else { c.muted };
            let face = row![glyph(sign, c.muted, 14.), text(words).size(12.5).color(ink)];
            let face = button(face.spacing(6).align_y(Center).height(Fill))
                .height(28)
                .padding([0, 9])
                .style(|theme, status| control(theme, status, false))
                .on_press_maybe(act.clone().map(Msg::from));
            let face = match act {
                Some(act) => focusable(face.into(), act.into()),
                None => face.into(),
            };
            tip(face, hint, tooltip::Position::Top)
        };
        let (add, adds) = match self.no_adding() {
            None => (
                format!("Mesaj kutusuna alıntıla ({})", spelled(hold::KEYS)),
                Some(Act::Add),
            ),
            Some(why) => (why.into(), None),
        };
        let (ask, aside) = match self.no_side() {
            None => (
                "Ayrı bir asistana sorulur, bu sohbet değişmez",
                Some(Act::Aside),
            ),
            Some(why) => (why, None),
        };
        let reword = |how: side::Reword| {
            let hint = aside.as_ref().map_or(ask, |_| how.hint());
            let act = aside.as_ref().map(|_| Act::Reword(how));
            way(how.sign(), how.name(), hint.into(), act)
        };
        let bar = row![
            way("write", "Mesaja ekle", add, adds),
            way("ask", "Yan soru sor", ask.into(), aside.clone()),
            reword(side::Reword::Translate),
            reword(side::Reword::Simplify),
            way("copy", "Kopyala", "Panoya kopyala".into(), Some(Act::Copy))
        ];
        let bar = container(bar.spacing(2)).padding(3);
        Some(
            bar.style(move |_| raised(c.layer, c.edge, 10., true))
                .into(),
        )
    }
}
