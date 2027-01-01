//! Per-tab, receive-side timestamps. None means the peer hasn't supplied this
//! source on this connection. Opening this panel starts no background jobs.
use super::*;
use crate::{
    kit::{Look, press_small},
    lang::pick,
    theme::Ink,
    view::{El, small},
};
use iced::widget::{column, row};

/// A turn that runs is asked for far more often.
const SILENT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct SyncStatus {
    pub(super) requested: bool,
    pub(super) chat: Option<Instant>,
    pub(super) agents: Option<Instant>,
    pub(super) permissions: Option<Instant>,
    pub(super) queue: Option<Instant>,
}
impl SyncStatus {
    /// What is in view may be older than what is there: it comes from the disk of this
    /// computer, from the connection before, or something runs and nothing was heard of it.
    /// A chat that rests is told of by the host, so its age says nothing.
    pub(super) fn stale(&self, t: &Tab) -> bool {
        let Some(s) = &t.ssh else { return false };
        let runs = t.busy || !s.terminal.is_empty() && !s.released;
        let quiet = self.chat.is_some_and(|at| at.elapsed() >= SILENT);
        s.key != 0 && (s.cache_pending || !s.previous_agents.is_empty() || runs && quiet)
    }

    fn available(t: &Tab, link: &Link, history: bool) -> bool {
        let Some(s) = &t.ssh else { return false };
        if t.loading
            || s.asks()
            || s.polling
            || s.lost
            || s.key == 0
            || s.starting
            || s.reattach
            || link.pipe.closed()
            || s.cache_pending
        {
            return false;
        }
        if history {
            return t.chat.id.is_some()
                && !t.busy
                && s.terminal.is_empty()
                && t.followups.pending.is_none()
                && t.followups.editing.is_none()
                && !t.followups.staged
                && !s.delivery.queue_pending()
                && !t.waiting();
        }
        t.busy || (!s.terminal.is_empty() && !s.released) || t.can_refresh_log(link)
    }

    pub(super) fn panel(&self, t: &Tab, link: &Link, c: Ink) -> Option<El<'static>> {
        let s = t.ssh.as_ref()?;
        if s.lost || link.pipe.closed() || s.key == 0 {
            return None;
        }
        let mut labels = row![].spacing(12);
        let mut empty = true;
        for (name, stamp) in [
            (pick("Sohbet", "Chat"), self.chat),
            (pick("Alt ajanlar", "Subagents"), self.agents),
            (pick("İzinler", "Permissions"), self.permissions),
            (pick("Sıra", "Queue"), self.queue),
        ] {
            let Some(stamp) = stamp else { continue };
            empty = false;
            let age = stamp.elapsed().as_secs();
            let when = match age {
                0..=4 => pick("şimdi", "now").to_owned(),
                n @ 5..=59 => format!("{n} {}", pick("sn önce", "s ago")),
                n => format!("{} {}", n / 60, pick("dk önce", "min ago")),
            };
            let stale = age >= 30;
            labels = labels.push(small(
                format!("{name} · {when}"),
                if stale { c.gold } else { c.muted },
            ));
        }
        if empty {
            labels = labels.push(small("Bu bağlantıda henüz veri alınmadı.", c.muted));
        }
        let refresh = |history| {
            Self::available(t, link, history).then(|| message(Ui::SyncNow(t.id, history)))
        };
        let mut second = row![
            press_small(
                pick("Canlı akışı yenile", "Refresh live data"),
                Look::Outline,
                refresh(false)
            ),
            (!t.busy && s.terminal.is_empty()).then(|| press_small(
                pick("Sohbeti ve sırayı yenile", "Refresh chat and queue"),
                Look::Outline,
                refresh(true)
            )),
        ]
        .spacing(8);
        if !s.previous_agents.is_empty() {
            second = second.push(small(
                pick(
                    "Önceki bağlantının alt ajanları gösteriliyor.",
                    "Showing subagents from the last connection.",
                ),
                c.gold,
            ));
        }
        Some(
            column![small("Eşitleme", c.fg), labels.wrap(), second.wrap()]
                .spacing(10)
                .into(),
        )
    }
}

impl App {
    /// Reopen the request without accepting it, changing the draft, or
    /// resending the message. A poll already on the wire will do just as well.
    pub(crate) fn review_requests(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let pending = !self.tabs[i].pending.is_empty();
        if !pending && (!self.tabs[i].busy || self.tabs[i].ssh.is_none()) {
            return Task::none();
        }
        self.active = i;
        let open = self.activate();
        self.tasks = false;
        self.right = false;
        let t = self.tab();
        t.follow_card(false);
        t.reply.reviewing = t.pending.first().is_some_and(|r| r.ask.permission());
        if let Some(s) = &mut t.ssh {
            s.last_poll = None;
            s.quiet_polls = 0;
            s.sync.requested = !pending;
            return Task::batch([open, self.ssh_pulse()]);
        }
        open
    }

    pub(super) fn sync_now(&mut self, id: u64, history: bool) -> Task<Msg> {
        let t = self.current();
        let Some(s) = &t.ssh else { return Task::none() };
        if t.id != id
            || !self
                .ssh_link()
                .is_some_and(|link| SyncStatus::available(t, link, history))
        {
            return Task::none();
        }
        if history {
            return self.ssh_read(id, false);
        }
        if t.busy || !s.terminal.is_empty() {
            self.tab().ssh.as_mut().unwrap().last_poll = None;
            return self.ssh_pulse();
        }
        self.ssh_wake_tab(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::follow::tests::app;

    #[test]
    fn sync_controls_need_a_capable_peer_and_an_idle_queue() {
        let ready =
            |a: &App, history| SyncStatus::available(a.current(), a.ssh_link().unwrap(), history);
        let (mut a, _) = app(true);
        assert!(ready(&a, false));
        assert!(ready(&a, true));
        a.tab().followups.staged = true;
        assert!(!ready(&a, true));
        a.tab().followups.staged = false;
        a.tab().chat.id = None;
        assert!(!ready(&a, false));
        assert!(!ready(&a, true));
        let (a, _) = app(false);
        assert!(!ready(&a, false));
        assert!(ready(&a, true));
    }
}
