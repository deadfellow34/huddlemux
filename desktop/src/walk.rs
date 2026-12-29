//! The keyboard moves through a chat: a page at a time, to its start or its end,
//! and from one message of the user to the next.
use crate::{
    app::{App, Doc, Msg, Page, Tab},
    palette::{End, Entry, Go, Item, Level, Sign},
    steady::LIST,
};
use huddlemux_core::time;
use iced::{
    Event, Subscription, Task,
    event::Status,
    keyboard::{self, Key, Modifiers, key::Named},
    widget::{operation, scrollable::AbsoluteOffset},
};

/// The menu of the chat and its list have this name.
pub const TITLE: &str = "Mesajlarım";
/// So much of a page is still in view after the next one was turned to.
const KEPT: f32 = 48.;
/// A message this close to the top of the view is the one that is read.
const NEAR: f32 = 16.;
/// Further from the end than any chat is long.
const START: f32 = 1e9;
/// Characters of a message in the list.
const LINE: usize = 120;
/// The row that reads more of the chat.
const OLDER: &str = "own:older";
const LOAD: &str = "Önceki mesajları yükle";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// One page down or up.
    Page(bool),
    /// To the end or the start.
    Edge(bool),
    /// To the next or the previous message of the user.
    Own(bool),
    /// To the message with this key in the chat of this tab.
    To(u64, u64),
    /// To a piece of such a message.
    Into(u64, u64, usize),
    /// Reads back until the list has older messages of the user.
    Older,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Walk(act)
    }
}

/// What the list was made from. It is made again when that changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Own {
    docs: usize,
    asked: usize,
    loading: bool,
    busy: bool,
    /// Older messages were asked for, and none of the user has come yet.
    seeks: bool,
}
/// What a key asks for. `free`: no message is being written, so the keys that
/// move the caret have nothing else to do.
pub fn pressed(key: &Key, m: Modifiers, free: bool) -> Option<Act> {
    let Key::Named(key) = key else {
        return None;
    };
    // Windows reports AltGr as Ctrl and Alt, so it has to be Alt alone.
    if m == Modifiers::ALT {
        return match key {
            Named::ArrowUp => Some(Act::Own(false)),
            Named::ArrowDown => Some(Act::Own(true)),
            _ => None,
        };
    }
    if !free || !m.is_empty() {
        return None;
    }
    Some(match key {
        Named::PageUp => Act::Page(false),
        Named::PageDown => Act::Page(true),
        Named::Home => Act::Edge(false),
        Named::End => Act::Edge(true),
        _ => return None,
    })
}
/// The keys that no field has taken for itself.
pub fn keys() -> Subscription<Msg> {
    iced::event::listen_with(|event, status, _| match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if status == Status::Ignored =>
        {
            pressed(&key, modifiers, true).map(Msg::from)
        }
        _ => None,
    })
}
/// Its first line with words.
fn line(text: &str) -> String {
    let text = huddlemux_core::handoff::own(text);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.map_or("Görsel".into(), |line| line.chars().take(LINE).collect())
}

impl Tab {
    /// How far the top of docs[i] is from the end of the list.
    fn starts_at(&self, i: usize) -> f32 {
        self.edge(i) + crate::busy_line::list_bottom(self.lined())
    }
    /// Where the view stands is known at once, so the next key goes on from there.
    pub(crate) fn stand_at(&mut self, i: usize) -> Task<Msg> {
        let show = self.show(i);
        self.scroll = (self.starts_at(i) - self.viewport).max(0.);
        show
    }
    /// The message at the top of the view. None while the end is followed.
    pub(crate) fn stands_at(&self) -> Option<usize> {
        // One of which not even this much shows does not count.
        let hair = 2.;
        let below = crate::busy_line::list_bottom(self.lined());
        let top = self
            .heights
            .first(self.scroll - below - hair, self.viewport);
        (!self.follow && top < self.docs.len()).then_some(top)
    }
    /// The nearest message of the user under or over the top of the view.
    fn own(&self, down: bool) -> Option<crate::own::Asked> {
        let anchor = if self.follow { 0. } else { self.scroll };
        let top = anchor + self.viewport;
        let mut all = (0..self.docs.len()).flat_map(|i| self.own_at(i));
        match down {
            true => all.find(|own| self.rise(own) < top - NEAR),
            false => all.rfind(|own| self.rise(own) > top + NEAR),
        }
    }
}
impl App {
    /// The chat is in view, and nothing in front of it wants the keys.
    pub(crate) fn walks(&self) -> bool {
        let covered = self.settings_open() || self.sheet() || self.arriving();
        let list = self.popup.is_some() || self.projects || self.menu.is_some();
        let chat = self.page == Page::Chat && !self.tasks_whole();
        chat && !covered && !list && !self.current().docs.is_empty()
    }
    pub(crate) fn walk(&mut self, act: Act) -> Task<Msg> {
        let to = match act {
            Act::To(tab, key) => Some((tab, key, None)),
            Act::Into(tab, key, piece) => Some((tab, key, Some(piece))),
            _ => None,
        };
        if let Some((tab, key, piece)) = to {
            let t = self.tab();
            let at = t.docs.iter().position(|d| d.key == key);
            return match at.filter(|_| t.id == tab) {
                Some(i) => {
                    let show = t.stand_on(i, piece);
                    self.show_chat();
                    show
                }
                None => Task::none(),
            };
        }
        if act == Act::Older {
            self.palette.own.seeks = true;
            return self.load(false);
        }
        if !self.walks() {
            return Task::none();
        }
        let t = self.tab();
        match act {
            Act::Page(down) => {
                // The list is counted from its end.
                let page = (t.viewport - KEPT).max(KEPT);
                let y = if down { -page } else { page };
                operation::scroll_by(LIST, AbsoluteOffset { x: 0., y })
            }
            Act::Edge(true) => self.update(Msg::Latest),
            Act::Edge(false) => {
                t.follow = false;
                t.scroll = (t.starts_at(0) - t.viewport).max(0.);
                operation::scroll_to(LIST, AbsoluteOffset { x: 0., y: START })
            }
            Act::Own(down) => match t.own(down) {
                Some(own) => t.stand_on(own.doc, own.piece),
                None if down => self.update(Msg::Latest),
                None => Task::none(),
            },
            Act::To(..) | Act::Into(..) | Act::Older => Task::none(),
        }
    }
    /// Keeps the open list in step with the chat.
    pub(crate) fn own_on(&mut self) -> Task<Msg> {
        if !self.palette_open() || self.palette.level != Level::Own {
            return Task::none();
        }
        let (t, was) = (self.current(), self.palette.own);
        let now = Own {
            docs: t.docs.len(),
            asked: t.docs.iter().map(|d| d.own_words().len()).sum(),
            loading: t.reads_older(),
            busy: t.busy,
            seeks: was.seeks,
        };
        if now == was {
            return Task::none();
        }
        let came = was.loading && !now.loading;
        // A part of the chat can hold nothing but the work of the assistant. When not even
        // that has come, something went wrong.
        let on = came && now.seeks && now.asked == was.asked && now.docs != was.docs;
        let on = on && t.has_older();
        self.palette.own = Own {
            seeks: now.seeks && (on || !came),
            ..now
        };
        let more = if on { self.load(false) } else { Task::none() };
        self.palette.own.loading = self.current().reads_older();
        let at = self.palette.at;
        let row = self.palette.items.get(at);
        let older = row.is_some_and(|row| row.id == OLDER);
        self.refill();
        if older {
            // The first of those that have come is where this row was.
            self.palette.at = at.min(self.palette.items.len().saturating_sub(1))
        }
        more
    }
    /// The messages of the user in this chat, the last one first.
    pub(crate) fn own_entries(&self) -> Vec<Entry> {
        let t = self.current();
        let now = time::now();
        let entry = |d: &Doc, piece: Option<usize>, text: &str| {
            // The time of an answer is not the time of a message that went into it.
            let at = d.at.filter(|_| d.user);
            let go = match piece {
                Some(piece) => Act::Into(t.id, d.key, piece),
                None => Act::To(t.id, d.key),
            };
            let item = Item {
                id: format!("own:{}:{}", d.key, piece.unwrap_or(0)),
                end: at.map_or(End::Nothing, |at| End::Text(time::told(at, now))),
                ..Item::say(Sign::Icon("chat"), line(text), go.into())
            };
            // Words further down find it too.
            let rest: String = text.chars().take(4 * LINE).collect();
            Entry::new(item).also(&rest, 0.4)
        };
        let own = |d: &Doc| {
            let inside = d.words().map(|(n, text)| entry(d, Some(n), text));
            let mut all: Vec<_> = match d.user {
                true => d
                    .own_words()
                    .iter()
                    .map(|text| entry(d, None, text))
                    .collect(),
                false => inside.collect(),
            };
            all.reverse();
            all
        };
        t.docs.iter().rev().flat_map(own).collect()
    }
    /// The last row while only the end of a long chat was read.
    pub(crate) fn older_own(&self) -> Option<Item> {
        let t = self.current();
        if !t.has_older() {
            return None;
        }
        let (title, go) = match (t.reads_older(), t.busy) {
            (true, _) => ("Önceki mesajlar yükleniyor…", Go::Not("")),
            (_, true) => (LOAD, Go::Not("Yanıt bitince yüklenebilir")),
            _ => (LOAD, Go::Stay(Box::new(Act::Older.into()))),
        };
        Some(Item {
            id: OLDER.into(),
            end: End::Text("Bu liste henüz tam değil".into()),
            ..Item::new(Sign::Icon("clock"), title, go)
        })
    }
    pub(crate) fn no_own(&self) -> Option<&'static str> {
        let t = self.current();
        let none = !t.has_older() && t.docs.iter().all(|d| d.own_words().is_empty());
        none.then_some("Sohbet henüz boş")
    }
}

#[cfg(test)]
mod tests;
