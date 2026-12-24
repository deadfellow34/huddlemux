//! What is known about each chat: an order that waits, a note that is shown.
use std::collections::VecDeque;

/// More chats than this do not have a note at the same time.
pub const MAX: usize = 64;

/// One entry per chat, the newest last.
pub struct Chats<T>(VecDeque<(u64, T)>);
impl<T> Default for Chats<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}
impl<T> Chats<T> {
    /// Puts `item` in place of an older one for the same chat. Returns the oldest
    /// entry if there was no room left.
    pub fn put(&mut self, chat: u64, item: T) -> Option<(u64, T)> {
        self.take(chat);
        let oldest = (self.0.len() >= MAX).then(|| self.first()).flatten();
        self.0.push_back((chat, item));
        oldest
    }
    pub fn take(&mut self, chat: u64) -> Option<T> {
        let at = self.0.iter().position(|(own, _)| *own == chat)?;
        self.0.remove(at).map(|(_, item)| item)
    }
    /// Removes the oldest entry.
    pub fn first(&mut self) -> Option<(u64, T)> {
        self.0.pop_front()
    }
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))] // Only Linux asks.
    pub fn get(&self, chat: u64) -> Option<&T> {
        let mut entries = self.0.iter();
        entries.find_map(|(own, item)| (*own == chat).then_some(item))
    }
    /// The chat of the entry that is `wanted`.
    #[cfg_attr(target_os = "macos", allow(dead_code))] // A name there says it.
    pub fn chat(&self, wanted: impl Fn(&T) -> bool) -> Option<u64> {
        let mut entries = self.0.iter();
        entries.find_map(|(chat, own)| wanted(own).then_some(*chat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_has_one_entry() {
        let mut chats = Chats::default();
        assert_eq!(chats.put(1, "a"), None);
        assert_eq!(chats.put(2, "b"), None);
        assert_eq!(chats.put(1, "c"), None);
        assert_eq!((chats.get(1), chats.get(3)), (Some(&"c"), None));
        let chat = |item| chats.chat(|own| *own == item);
        assert_eq!((chat("c"), chat("a")), (Some(1), None));
        assert_eq!(chats.put(3, "d"), None);
        assert_eq!(chats.take(3), Some("d"));
        assert_eq!(chats.take(3), None);
        // The renewed one is the newest now.
        assert_eq!(chats.first(), Some((2, "b")));
        assert_eq!(chats.first(), Some((1, "c")));
        assert_eq!(chats.first(), None)
    }
    #[test]
    fn the_oldest_makes_room() {
        let mut chats = Chats::default();
        for chat in 0..MAX as u64 {
            assert_eq!(chats.put(chat, ()), None)
        }
        // An entry that is only renewed needs no room.
        assert_eq!(chats.put(0, ()), None);
        assert_eq!(chats.put(900, ()), Some((1, ())));
        let left = std::iter::from_fn(|| chats.first());
        assert_eq!(left.count(), MAX)
    }
}
