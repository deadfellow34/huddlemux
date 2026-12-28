//! A connection that broke and comes back by itself. An automation waits for it: its reply goes
//! on over there, and beginning it again would let two of them change the same files.
use super::*;
use std::time::Duration;

/// How often it is tried while an automation waits, about once in a minute.
const PATIENT: u8 = 60;

impl App {
    /// How many tries a lost connection gets without the user.
    pub(super) fn ssh_most(&self, space: &str) -> u8 {
        most(self.automation_waits_for(space))
    }
    /// Where a lost connection may come back without disturbing the user.
    pub(super) fn ssh_may_return(&self, waited: bool) -> bool {
        use crate::app::Page;
        let quiet = self.popup.is_none() && self.extra.card.is_none();
        self.page == Page::Chat && quiet
            || waited && !matches!(self.page, Page::Remote | Page::Connections)
    }
    /// The connection of this chat is on its way back, or its reply is not here again yet.
    pub(crate) fn ssh_returns(&self, t: &Tab) -> bool {
        let Some((s, link)) = t
            .ssh
            .as_ref()
            .and_then(|s| Some((s, self.ssh.links.get(&s.space)?)))
        else {
            return false;
        };
        if !link.pipe.closed() {
            return link.write_asked || s.reattach;
        }
        let id = link.profile.id();
        let tries = self.ssh.auto_retries.get(&id).map_or(0, |(n, _)| *n);
        // The last try is still on its way.
        let dials = self.ssh.testing && self.ssh.form.id() == id;
        !self.ssh.disconnected.contains(&id) && (dials || tries < self.ssh_most(&s.space))
    }
}
pub(super) fn most(waited: bool) -> u8 {
    if waited { PATIENT } else { TRIES }
}
pub(super) fn backoff(tries: u8) -> Duration {
    Duration::from_secs(match tries {
        0 => 2,
        1 => 6,
        2 => 15,
        _ => 60,
    })
}
