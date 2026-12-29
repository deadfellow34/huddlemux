//! Up in an empty message box brings back what was sent before, Down goes the
//! other way. A message that was changed is a draft like any other.
use crate::{
    app::{App, Msg, Tab, focus},
    toast::Toast,
};
use iced::{
    Task,
    widget::text_editor::{Action, Content, Edit, Motion},
};
use std::sync::Arc;

/// Longest message, as the core takes it.
const MOST: usize = 96 * 1024;

/// The message that stands in the box, counted from the last one.
#[derive(Clone, Debug, PartialEq)]
pub struct Recall {
    back: usize,
    text: String,
}

impl Tab {
    /// Messages of this chat, the last one first and none twice in a row.
    pub(crate) fn sent(&self) -> Vec<&str> {
        let own = self.docs.iter().flat_map(|d| d.own_words()).rev();
        let mut sent: Vec<_> = own.map(str::trim_end).collect();
        sent.retain(|text| !text.is_empty());
        sent.dedup();
        sent
    }
    /// Whether an arrow walks through the messages: the box is empty or holds
    /// one of them, and the pointer is on its first or last line.
    pub(super) fn walks(&self, up: bool) -> bool {
        let last = self.draft.line_count().saturating_sub(1);
        let line = self.draft.cursor().position.line;
        match &self.recall {
            Some(r) if r.text == self.draft.text() => line == if up { 0 } else { last },
            _ => up && self.draft.is_empty(),
        }
    }
    fn recall(&mut self, up: bool) {
        let now = self.recall.take().filter(|r| r.text == self.draft.text());
        let sent = self.sent();
        let next = match (now.map(|r| r.back), up) {
            (None, true) => Some(0),
            (None, false) => None,
            (Some(n), true) => Some((n + 1).min(sent.len().saturating_sub(1))),
            (Some(n), false) => n.checked_sub(1),
        };
        let text = next.and_then(|n| sent.get(n)).map(|s| (*s).to_owned());
        self.draft = match &text {
            Some(text) => Content::with_text(text),
            None => Content::new(),
        };
        // The next press of the same key goes on, also over a long message.
        let end = if up {
            Motion::DocumentStart
        } else {
            Motion::DocumentEnd
        };
        self.draft.perform(Action::Move(end));
        let text = self.draft.text();
        self.recall = next
            .filter(|_| !text.is_empty())
            .map(|back| Recall { back, text })
    }
}
impl App {
    pub(crate) fn recall(&mut self, up: bool) -> Task<Msg> {
        self.tab().recall(up);
        self.mention = None;
        focus()
    }
    /// Letters that were typed while nothing had the keyboard belong into
    /// the message.
    pub(crate) fn type_on(&mut self, text: &str) -> Task<Msg> {
        if let Some(task) = self.sought_typed(text) {
            return task;
        }
        let t = self.current();
        let behind = self.settings_open()
            || self.page != crate::app::Page::Chat
            || self.tasks_whole()
            || self.panel_whole()
            || self.popup.is_some()
            || self.projects
            || self.menu.is_some()
            || self.naming.is_some()
            || self.sheet()
            || t.approval.is_some()
            || t.followups.editing.is_some();
        if behind || text.trim().is_empty() || text.chars().any(char::is_control) {
            return Task::none();
        }
        if let Some(pick) = self.digit(text) {
            return self.update(pick);
        }
        if let Some(task) = self.add_secret(text) {
            return task;
        }
        let typed = Action::Edit(Edit::Paste(Arc::new(text.to_owned())));
        Task::batch([focus(), self.update(Msg::Edit(typed))])
    }
    /// Puts text under what stands in the message, and goes there.
    pub(crate) fn add_to_message(&mut self, words: &str) -> Task<Msg> {
        if let Some(why) = self.no_adding() {
            return self.toast(Toast::new(format!("{why}.")));
        }
        let old = self.current().draft.text();
        if old.trim_end().len() + words.len() > MOST {
            return self.toast(Toast::error(
                "Mesaj 96 KiB sınırını aşardı, metin eklenmedi.",
            ));
        }
        self.put_below(words)
    }
    /// The same for words that have just left a box and are kept nowhere else.
    /// They come back at any length: the limit is looked at when they are sent.
    pub(crate) fn put_below(&mut self, words: &str) -> Task<Msg> {
        let old = self.current().draft.text();
        let old = old.trim_end();
        let gap = if old.is_empty() { "" } else { "\n\n" };
        let mut draft = Content::with_text(&format!("{old}{gap}{words}"));
        draft.perform(Action::Move(Motion::DocumentEnd));
        self.tab().draft = draft;
        self.activate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Doc, Page};

    fn app(sent: &[&str]) -> App {
        let (mut a, _) = App::new();
        for text in sent {
            a.tab().add_doc(Doc::new(true, (*text).into()));
            a.tab().add_doc(Doc::new(false, "Yanıt".into()));
        }
        a
    }
    fn draft(a: &App) -> String {
        a.current().draft.text()
    }

    #[test]
    fn arrows_walk_through_what_was_sent() {
        let mut a = app(&["bir", "iki", "iki", "üç"]);
        assert!(a.current().walks(true) && !a.current().walks(false));
        let mut seen = Vec::new();
        for up in [true, true, true, true, false, false, false] {
            let _ = a.update(Msg::Recall(up));
            seen.push(draft(&a))
        }
        assert_eq!(seen, ["üç", "iki", "bir", "bir", "iki", "üç", ""]);
        assert!(a.current().recall.is_none());
    }

    #[test]
    fn what_went_into_an_answer_was_sent_too() {
        let mut a = app(&["bir"]);
        a.tab().docs.last_mut().unwrap().word("Testi de ekle");
        let _ = a.update(Msg::Recall(true));
        assert_eq!(draft(&a), "Testi de ekle");
        let _ = a.update(Msg::Recall(true));
        assert_eq!(draft(&a), "bir");
        assert_eq!(a.own_entries().len(), 2);
    }

    #[test]
    fn a_changed_message_is_a_draft() {
        let mut a = app(&["bir", "iki"]);
        let _ = a.update(Msg::Recall(true));
        assert!(a.current().walks(true) && a.current().walks(false));
        let _ = a.update(Msg::Edit(Action::Edit(Edit::Insert('x'))));
        assert!(!a.current().walks(true) && !a.current().walks(false));
        // Its text is safe from the arrows.
        a.tab().draft = Content::with_text("taslak");
        assert!(!a.current().walks(true));
    }

    #[test]
    fn a_long_message_is_read_line_by_line_the_other_way() {
        let mut a = app(&["ilk", "bir\niki"]);
        let _ = a.update(Msg::Recall(true));
        assert!(a.current().walks(true) && !a.current().walks(false));
        let _ = a.update(Msg::Edit(Action::Move(Motion::DocumentEnd)));
        assert!(!a.current().walks(true) && a.current().walks(false));
    }

    #[test]
    fn nothing_was_sent_yet() {
        let mut a = app(&[]);
        let _ = a.update(Msg::Recall(true));
        assert!(draft(&a).is_empty() && a.current().recall.is_none());
    }

    /// The subscription passes on only what no field took, so a letter is
    /// never written twice.
    #[test]
    fn a_letter_typed_into_the_box_is_taken_there() {
        use crate::testing::{WINDOW, Window};
        use iced::keyboard::Modifiers;
        let mut a = app(&["bir"]);
        let _ = a.update(Msg::Size(WINDOW));
        a.tab().chat.cwd = "/proje".into();
        let mut w = Window::new();
        w.focused(&a);
        assert!(w.press(&a, "s", Modifiers::empty()).is_empty() && !w.taken);
        w.focus(&a);
        for msg in w.press(&a, "s", Modifiers::empty()) {
            let _ = a.update(msg);
        }
        assert!(w.taken);
        assert_eq!(draft(&a), "s");
    }

    #[test]
    fn typing_anywhere_writes_the_message() {
        let mut a = app(&["bir"]);
        let _ = a.update(Msg::TypeOn("s".into()));
        let _ = a.update(Msg::TypeOn("ş".into()));
        assert_eq!(draft(&a), "sş");
        for text in [" ", "\r", "\u{8}"] {
            let _ = a.update(Msg::TypeOn(text.into()));
        }
        a.page = Page::Settings;
        let _ = a.update(Msg::TypeOn("x".into()));
        assert_eq!(draft(&a), "sş");
    }
}
