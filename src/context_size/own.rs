//! The size of one chat, from the moment it is picked until the chat is opened again.
use super::{Shelf, Size};
use crate::connection::Connection;

#[derive(Clone, Debug, Default)]
pub struct Own {
    /// None: nobody has picked one for this chat.
    pub picked: Option<Size>,
    /// Picked here, and the other computer has not heard it yet.
    fresh: bool,
    of: Option<(Connection, Option<String>)>,
}
impl Own {
    /// For a chat that begins with what another one had.
    pub fn with(picked: Option<Size>) -> Self {
        Self {
            fresh: picked.is_some(),
            picked,
            of: None,
        }
    }
    /// What counts for the next message. `new`: the chat has not begun, so it takes what new
    /// chats begin with. One that went on without a size never gets it that way: a smaller
    /// one would cut it short.
    pub fn now(&self, new: bool, usual: Size) -> Size {
        self.picked.unwrap_or(if new { usual } else { Size::Auto })
    }
    /// The chat begins with this message. It keeps what it begins with.
    pub fn begins(&mut self, usual: Size) {
        if self.picked.is_none() && usual != Size::Auto {
            (self.picked, self.fresh) = (Some(usual), true)
        }
    }
    pub fn pick(
        &mut self,
        size: Size,
        id: Option<&str>,
        space: &str,
        shelf: &Shelf,
    ) -> Result<(), String> {
        (self.picked, self.fresh) = (Some(size), true);
        match (&self.of, id) {
            (Some((conn, _)), Some(id)) => shelf.keep(*conn, id, space, Some(size)),
            _ => Ok(()),
        }
    }
    /// Which chat stands here now. One that has got its name keeps its size under it, and one
    /// that was opened gets back what it had.
    pub fn follow(
        &mut self,
        conn: Connection,
        id: Option<&str>,
        space: &str,
        shelf: &Shelf,
    ) -> Result<(), String> {
        let same = |(c, old): &(Connection, Option<String>)| *c == conn && old.as_deref() == id;
        if self.of.as_ref().is_some_and(same) {
            return Ok(());
        }
        let before = self.of.replace((conn, id.map(str::to_owned)));
        if !conn.subscription() {
            (self.picked, self.fresh) = (None, false);
            return Ok(());
        }
        // It had no name until now, or was picked before anybody asked for one.
        let nameless = |before: &Option<(Connection, Option<String>)>| match before {
            Some((old, was)) => *old == conn && was.is_none(),
            None => true,
        };
        match (before, id) {
            (before, Some(id)) if self.picked.is_some() && nameless(&before) => {
                // The other computer keeps what it was told.
                if space.is_empty() || self.fresh {
                    return shelf.keep(conn, id, space, self.picked);
                }
            }
            (before, Some(id)) => {
                let found = shelf.of(conn, id, space);
                // The same chat under another name, as after /clear, goes on as it was.
                if let (None, Some((old, Some(_))), Some(size)) = (found, before, self.picked)
                    && old == conn
                {
                    return shelf.keep(conn, id, space, Some(size));
                }
                (self.picked, self.fresh) = (found, found.is_some())
            }
            // What was picked for one assistant says nothing about another.
            (Some(_), None) => (self.picked, self.fresh) = (None, false),
            (None, None) => (),
        }
        Ok(())
    }
    /// What the other computer has not heard yet.
    pub fn waiting(&self) -> Option<Size> {
        self.picked.filter(|_| self.fresh)
    }
    /// The other computer has the size now, and keeps it for whoever opens the chat.
    pub fn arrived(&mut self, space: &str, shelf: &Shelf) -> Result<(), String> {
        if !std::mem::take(&mut self.fresh) {
            return Ok(());
        }
        match &self.of {
            Some((conn, Some(id))) => shelf.keep(*conn, id, space, None),
            _ => Ok(()),
        }
    }
    /// What the other computer keeps for this chat. A choice that it has not heard yet stays.
    pub fn told(&mut self, size: Option<Size>) {
        if !self.fresh {
            self.picked = size
        }
    }
}
