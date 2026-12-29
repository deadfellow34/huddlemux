//! Several chats of the list at once: Ctrl or Shift and a press choose them, and what
//! the bar over the list says is done with all of them.
use super::{SCOPE_H, act::Act};
use crate::{
    app::{App, ArchiveRow, Msg, Tab, focus},
    fit::fit,
    navigation::tool,
    sidebar::act::Which,
    theme::{Ink, weight},
    toast::Toast,
    view::{El, icon},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    keyboard::Modifiers,
    widget::{container, row},
};
use std::{borrow::Cow, collections::HashSet, sync::Arc};

/// Chats that nobody has used for so many days are old.
const OLD: i64 = 30;

/// The chats that were chosen in the list, by their keys.
#[derive(Default)]
pub struct Picked {
    keys: Vec<String>,
    /// A press with Shift chooses all from here on.
    from: Option<String>,
    held: Modifiers,
}
impl Picked {
    /// These keys are held down now.
    pub(crate) fn held(&mut self, keys: Modifiers) {
        self.held = keys
    }
    /// A press chooses now and opens nothing. True with Shift.
    pub(crate) fn picks(&self) -> Option<bool> {
        let only = |keys: Modifiers| self.held == keys;
        match () {
            _ if only(Modifiers::SHIFT) => Some(true),
            _ if only(Modifiers::COMMAND) => Some(false),
            _ => None,
        }
    }
    /// False when none was chosen.
    pub(crate) fn clear(&mut self) -> bool {
        self.from = None;
        !std::mem::take(&mut self.keys).is_empty()
    }
    pub(crate) fn has(&self, key: &str) -> bool {
        self.keys.iter().any(|k| k == key)
    }
    pub(crate) fn none(&self) -> bool {
        self.keys.is_empty()
    }
}
fn counted(n: usize, done: &str) -> String {
    match n {
        1 => format!("Sohbet {done}."),
        n => format!("{n} sohbet {done}."),
    }
}

impl App {
    pub(super) fn row_key(&self, row: ArchiveRow) -> Option<Cow<'_, str>> {
        match row {
            ArchiveRow::Open(_, Some(i)) | ArchiveRow::Session(i) => {
                Some(Cow::Borrowed(&self.library.rows.get(i)?.key))
            }
            ArchiveRow::Open(id, None) => self
                .key_of(Which {
                    tab: Some(id),
                    row: None,
                })
                .map(Cow::Owned),
            _ => None,
        }
    }
    /// Chooses a chat or gives it back. `range`: all from the last chosen one on.
    pub(super) fn pick_chat(&mut self, key: String, range: bool) {
        if range {
            // Without a chosen one the open chat is where it begins.
            let from = self.picked.from.clone().filter(|_| !self.picked.none());
            let from = from.or_else(|| self.key_of(self.this_chat()));
            let place = |key: &str| {
                self.rows
                    .iter()
                    .position(|r| self.row_key(*r).as_deref() == Some(key))
            };
            if let Some((a, b)) = from.and_then(|from| Some((place(&from)?, place(&key)?))) {
                let mut seen: HashSet<_> = self
                    .picked
                    .keys
                    .iter()
                    .map(|k| Cow::Borrowed(k.as_str()))
                    .collect();
                let more: Vec<_> = self.rows[a.min(b)..=a.max(b)]
                    .iter()
                    .filter_map(|r| self.row_key(*r))
                    .filter(|k| seen.insert(k.clone()))
                    .map(Cow::into_owned)
                    .collect();
                self.picked.keys.extend(more);
                return;
            }
        }
        if self.picked.has(&key) {
            self.picked.keys.retain(|k| *k != key)
        } else {
            self.picked.keys.push(key.clone())
        }
        self.picked.from = Some(key)
    }
    /// Chosen chats that left the list are not chosen any longer.
    pub(super) fn keep_picked(&mut self) {
        if self.picked.none() {
            return;
        }
        let mut chosen = std::mem::take(&mut self.picked.keys);
        let mut missing: HashSet<_> = chosen.iter().map(String::as_str).collect();
        for row in &self.rows {
            if let Some(key) = self.row_key(*row) {
                missing.remove(key.as_ref());
                if missing.is_empty() {
                    break;
                }
            }
        }
        if !missing.is_empty() {
            let removed: HashSet<_> = missing.into_iter().map(str::to_owned).collect();
            chosen.retain(|key| !removed.contains(key));
        }
        self.picked.keys = chosen;
    }
    fn tab_of(&self, key: &str) -> Option<&Tab> {
        let mut tabs = self.tabs.iter().filter(|t| t.ssh.is_none());
        tabs.find(|t| crate::notes::key(&t.chat).as_deref() == Some(key))
    }
    /// Puts these chats away, all but those at work.
    pub(super) fn put_all_away(&mut self, keys: Vec<String>) -> Task<Msg> {
        (self.popup, self.projects) = (None, false);
        let works = |key: &String| {
            let tab = self.tab_of(key);
            let tab = tab.is_some_and(|t| t.needs_a_yes() || t.waiting() || t.makes());
            tab || self.live.works(key)
        };
        let (busy, keys): (Vec<_>, Vec<_>) = keys.into_iter().partition(works);
        let _ = self.picked.clear();
        if keys.is_empty() {
            let words = "İşi süren sohbet arşivlenmez. Önce bitmesini bekle ya da durdur.";
            return self.toast(Toast::error(words));
        }
        let tabs = keys.iter().filter_map(|key| self.tab_of(key));
        let tabs: Vec<_> = tabs.map(|t| t.id).collect();
        let before = keys
            .iter()
            .map(|key| (key.clone(), self.notes.archived_at(key)))
            .collect();
        let now = time::now();
        for key in &keys {
            self.notes.put_away(key, Some(now))
        }
        self.arrange();
        let mut words = counted(keys.len(), "arşivlendi");
        if !busy.is_empty() {
            words.push_str(&format!(" İşi süren {} sohbet listede kaldı.", busy.len()))
        }
        let undo = Act::BringAllBack(Arc::new(before)).into();
        let toast = self.toast(Toast::new(words).action("Geri al", undo));
        let close = tabs.into_iter().map(|id| self.update(Msg::Close(id)));
        let close = Task::batch(close.collect::<Vec<_>>());
        Task::batch([close, toast, self.save_notes()])
    }
    pub(super) fn bring_all_back(&mut self, before: &[(String, Option<i64>)]) -> Task<Msg> {
        self.toast = None;
        for (key, at) in before {
            self.notes.put_away(key, *at)
        }
        self.arrange();
        Task::batch([focus(), self.save_notes()])
    }
    /// Pins the chosen chats, or takes the pins away when all have one.
    fn pin_all(&mut self, keys: Vec<String>) -> Task<Msg> {
        let pinned = |key: &String| self.prefs.pinned.contains(key);
        let words = if keys.iter().all(pinned) {
            self.prefs.pinned.retain(|key| !keys.contains(key));
            counted(keys.len(), "artık sabit değil")
        } else {
            let new: Vec<_> = keys.iter().filter(|k| !pinned(k)).cloned().collect();
            self.prefs.pinned.extend(new);
            counted(keys.len(), "sabitlendi")
        };
        self.filter();
        Task::batch([self.toast(Toast::new(words)), self.save()])
    }
    fn read_all(&mut self, keys: &[String]) -> Task<Msg> {
        for key in keys {
            self.notes.mark(key, false)
        }
        for t in self.tabs.iter_mut().filter(|t| t.ssh.is_none()) {
            if crate::notes::key(&t.chat).is_some_and(|key| keys.contains(&key)) {
                (t.fresh, t.unread) = (false, false)
            }
        }
        self.filter();
        self.save_notes()
    }
    /// What the bar over the list does with the chosen chats.
    pub(super) fn with_picked(&mut self, what: What) -> Task<Msg> {
        let keys = std::mem::take(&mut self.picked.keys);
        self.picked.from = None;
        match what {
            What::Pin => self.pin_all(keys),
            What::Read => self.read_all(&keys),
            What::PutAway => self.put_all_away(keys),
            What::Nothing => focus(),
        }
    }
    /// Listed chats that were not used for a month. A pinned one never counts as old.
    pub(super) fn old_chats(&self) -> Vec<String> {
        let border = time::now() - OLD * time::DAY;
        let old = self.library.rows.iter().filter(|r| {
            let open = self.tab_of(&r.key).is_some();
            r.last < border
                && !open
                && self.in_scope(&r.chat.cwd, false)
                && !self.prefs.pinned.contains(&r.key)
                && !self.notes.away(&r.key, r.last)
                && !self.live.works(&r.key)
        });
        old.map(|r| r.key.clone()).collect()
    }
    /// Takes the place of the project over the list while chats are chosen.
    pub(super) fn picked_bar(&self, c: Ink) -> Option<El<'_>> {
        if self.picked.none() {
            return None;
        }
        let act = |what| Msg::from(Act::Chosen(what));
        let words = fit(format!("{} seçildi", self.picked.keys.len()));
        let words = words.size(13.).font(weight(Weight::Medium)).color(c.fg);
        let pinned = |key: &String| self.prefs.pinned.contains(key);
        let pin = match self.picked.keys.iter().all(pinned) {
            true => "Sabitlemeyi kaldır",
            false => "Sabitle",
        };
        let bar = row![
            container(words.width(Fill)).padding(Padding::ZERO.left(9)),
            tool("pin", pin, act(What::Pin), c),
            tool("check", "Okundu yap", act(What::Read), c),
            tool("archive", "Arşivle", act(What::PutAway), c),
            tool("close", "Seçimi bırak (Esc)", act(What::Nothing), c)
        ];
        Some(bar.height(SCOPE_H).align_y(Center).into())
    }
}
/// What is done with the chosen chats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Pin,
    Read,
    PutAway,
    Nothing,
}
/// In place of the mark of its assistant: this chat is chosen.
pub(super) fn sign<'a>(c: Ink) -> El<'a> {
    icon("check", c.copper)
}

#[cfg(test)]
mod tests;
