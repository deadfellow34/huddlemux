//! A connection that broke and comes back by itself. A router that starts again takes minutes,
//! so it is tried for an hour. An automation waits for it: its reply goes on over there, and
//! beginning it again would let two of them change the same files.
use super::*;
use std::time::Duration;

/// How often it is tried while an automation waits, about once in a minute.
const PATIENT: u8 = 60;
/// How often it is tried otherwise, in the end once in two minutes, for about an hour.
pub(super) const STEADY: u8 = 33;

impl App {
    /// How many tries a lost connection gets without the user.
    pub(super) fn ssh_most(&self, space: &str) -> u8 {
        let link = self.ssh.links.get(space);
        let ends = link.is_some_and(|l| self.ssh.retry_errors.contains_key(&l.profile.id()));
        most(self.automation_waits_for(space), ends)
    }
    /// Where a lost connection may come back without disturbing the user.
    pub(super) fn ssh_may_return(&self, waited: bool) -> bool {
        use crate::app::Page;
        let quiet = self.popup.is_none() && self.extra.card.is_none();
        // A form that was left open on the page of the computers holds nothing back.
        let here = self.page == Page::Chat && quiet
            || waited && !matches!(self.page, Page::Remote | Page::Connections);
        !self.ssh.busy() && here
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
/// `ends`: what went wrong the last time does not pass by itself.
pub(super) fn most(waited: bool, ends: bool) -> u8 {
    match (waited, ends) {
        (true, _) => PATIENT,
        (_, true) => TRIES,
        _ => STEADY,
    }
}
pub(super) fn backoff(tries: u8, waited: bool) -> Duration {
    Duration::from_secs(match tries {
        0 => 2,
        1 => 6,
        2 => 15,
        _ if waited => 60,
        3 => 30,
        4 => 60,
        _ => 120,
    })
}
