//! The chats that can go with a message. The list of the palette has all of this
//! computer, a typed "@" only a few under the files.
use super::{End, Entry, Go, Item, MOST, search};
use crate::{along::talk::Do, app::App, seek::Query};

/// So many stand under a typed "@", and so many before a name was begun.
const FOUND: usize = 5;
const LAST: usize = 3;

impl App {
    /// Every chat but the one in view, last used first.
    pub(super) fn talk_entries(&self) -> Vec<Entry> {
        if self.current().ssh.is_some() {
            return self
                .quotable_ssh_tabs()
                .map(|t| {
                    let id = format!("tab:{}", t.id);
                    let last = t.last_used().unwrap_or_else(huddlemux_core::time::now);
                    let item = Item {
                        id: id.clone(),
                        note: crate::view::short_name(t.chat.connection).into(),
                        end: End::Chat(Some(t.id), last),
                        ..Item::say(
                            super::Sign::Mark(t.chat.connection.provider()),
                            t.title.clone(),
                            Do::Add(id).into(),
                        )
                    };
                    let names = vec![(crate::seek::plain(&t.title), 1.0)];
                    Entry { item, names }
                })
                .collect();
        }
        let mut all = self.near_chats();
        all.retain(|e| e.item.end != End::Here);
        for Item { id, go, .. } in all.iter_mut().map(|e| &mut e.item) {
            *go = match self.can_quote(id) {
                true => Go::Say(Box::new(Do::Add(id.clone()).into())),
                false => Go::Not("Mesajları bu bilgisayarda yok"),
            }
        }
        all
    }
    /// The chats whose titles have what was typed, those of this project first. Without a
    /// word only the last ones of the project.
    pub(crate) fn talks_called(&self, typed: &str) -> Vec<Item> {
        let query = Query::new(typed);
        if query.is_empty() && !typed.is_empty() {
            return Vec::new();
        }
        let mut all = self.talk_entries();
        all.retain(|e| e.item.can());
        let (mut near, others): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|e| self.is_near(&e.item.id));
        if query.is_empty() {
            let kept = near.into_iter().map(|e| e.item);
            let kept = kept.filter(|item| !matches!(item.end, End::Text(_)));
            return kept.take(LAST).map(bare).collect();
        }
        near.iter_mut().for_each(|e| e.item.note.clear());
        near.extend(others);
        // Only the title counts: whoever types "@claude" wants a file or a name.
        near.iter_mut().for_each(|e| e.names.truncate(1));
        let found = search(&near, &query, false, MOST, "");
        let found = found.into_iter().flat_map(|group| group.items);
        found.take(FOUND).collect()
    }
}
/// Without the name of the project that is open anyway.
fn bare(item: Item) -> Item {
    Item {
        note: String::new(),
        ..item
    }
}
