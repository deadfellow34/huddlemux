//! What goes on on the other computer without this one: its answers outlive the connection,
//! and it does not go to sleep meanwhile. Both are on until the user turns them off. An answer
//! that ran on while the window was closed is taken up again: its log only tells what is done,
//! and nobody could answer a permission there.
use super::*;
use crate::{
    kit::{group, setting, switch},
    preferences::Set,
    theme::Ink,
    view::El,
};
use huddlemux_core::json::Value as Raw;

/// In the hello of a host whose answers can go on without the connection.
pub(super) const RUNS: &str = "persistent-v1";
/// In the hello of a host where only one window can send a message of the queue.
pub(super) const CLAIMS: &str = "queue-claims-v1";

/// The choices for what runs on other computers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Far {
    /// Answers go on when the connection breaks.
    pub lasting: bool,
    /// The other computer stays awake while it works.
    pub awake: bool,
}
impl Default for Far {
    fn default() -> Self {
        Self {
            lasting: true,
            awake: true,
        }
    }
}
impl Far {
    /// The value of its field in the file of the settings.
    pub(crate) fn write(self) -> String {
        format!(r#"{{"lasting":{},"awake":{}}}"#, self.lasting, self.awake)
    }
    pub(crate) fn read(v: &Raw<'_>) -> Self {
        let on = |v: &Raw<'_>| !v.exists() || v.yes();
        Self {
            lasting: on(&v["lasting"]),
            awake: on(&v["awake"]),
        }
    }
}

impl App {
    /// On the page of the computers.
    pub(super) fn lasting_setting(&self, c: Ink) -> El<'_> {
        let far = self.prefs.far;
        let turned = Far {
            lasting: !far.lasting,
            ..far
        };
        let hint = "Bağlantı kopunca veya pencere kapanınca yanıt orada devam eder. Yeniden bağlanınca kaldığı yerden görünür, sorduğu izinler seni bekler. Sıradaki mesajlar ancak bağlıyken gider.";
        let row = setting(
            "Bağlantı kesilse de yanıt sürsün",
            hint,
            switch(far.lasting, Set::Far(turned).into(), c),
            c,
        );
        group("Bağlantı yokken", [Some(row)], c)
    }
    /// Beside the same choice for this computer.
    pub(crate) fn far_awake_setting(&self, c: Ink) -> El<'_> {
        let far = self.prefs.far;
        let turned = Far {
            awake: !far.awake,
            ..far
        };
        setting(
            "Çalışırken uzak bilgisayar uyumasın",
            "SSH ile açtığın bilgisayarda bir yanıt, alt ajan veya komut sürerken. Hepsi bitince yine uyuyabilir. Kapağı kapatınca uyur.",
            switch(far.awake, Set::Far(turned).into(), c),
            c,
        )
    }
    /// The answer to a message is to go on without the connection.
    pub(super) fn lasts(&self) -> bool {
        self.prefs.far.lasting && self.ssh_link().is_some_and(|l| l.knows(RUNS))
    }

    /// A chat whose answer runs over there while only its log is followed. Which process
    /// writes it is asked once for each turn. It may be a terminal.
    pub(super) fn runs_due(&mut self) -> Option<(u64, Op, Value)> {
        let links = &self.ssh.links;
        let able = |s: &Target| {
            let link = links.get(&s.space);
            link.filter(|l| l.write && !l.pipe.closed() && l.knows(RUNS))
        };
        let (id, turn, root) = self.tabs.iter().find_map(|t| {
            let s = t.ssh.as_ref().filter(|_| t.follows_a_run())?;
            (s.sought != t.turn).then_some(())?;
            Some((t.id, t.turn, able(s)?.root.clone()))
        })?;
        let t = self.tabs.iter_mut().find(|t| t.id == id)?;
        t.ssh.as_mut()?.sought = turn;
        Some((id, Op::Runs, json!({"op":"runs","project":root})))
    }
    /// The runs of the project are told. One of them can be the answer of this chat.
    pub(super) fn runs_told(&mut self, id: u64, told: &Value) -> Task<Msg> {
        let t = self.tabs.iter_mut().find(|t| t.id == id);
        let Some(t) = t.filter(|t| t.follows_a_run()) else {
            return Task::none();
        };
        let bin = t.chat.connection.provider().bin();
        let ours = |r: &&Value| {
            let runs = matches!(r["state"].as_str(), Some("starting" | "running"));
            // What an assistant says by itself has no message that it could be found by.
            runs && r["own"] != true
                && r["provider"] == bin
                && t.chat.id.as_ref().is_some_and(|id| r["session"] == *id)
        };
        let run = items(&told["runs"]).iter().find(ours);
        let Some(run) = run.map(|r| get(r, "delivery_id")) else {
            return Task::none();
        };
        let Some(s) = &mut t.ssh else {
            return Task::none();
        };
        if !s.delivery.takes_up(&run) {
            return Task::none();
        }
        let attach = s.delivery.attaches(&run);
        (s.uncertain, s.reattach) = (true, true);
        t.loading = true;
        self.ssh_request(id, Op::Reattach, attach)
    }
}
impl Tab {
    /// Something writes an answer over there, and this window does not know what.
    fn follows_a_run(&self) -> bool {
        let idle = |s: &Target| {
            s.terminal.is_empty() && !s.lost && !s.reattach && !s.uncertain && !s.polling
        };
        let last = self.docs.last().and_then(|d| d.attempt.as_ref());
        self.runs_there()
            && !self.busy
            && !self.loading
            && self.ssh.as_ref().is_some_and(idle)
            // The whole answer is told again, in the place of what its log has told.
            && last.is_some_and(|a| a.id == self.turn)
    }
    /// The answer comes from its own process now, so its log is not followed any more.
    pub(super) fn taken_up(&mut self) {
        self.log = None;
        if let Some(s) = &mut self.ssh {
            s.follow.step_back()
        }
    }
    /// It was over meanwhile, or belongs to somebody else. Nothing of it is in doubt.
    pub(super) fn not_taken_up(&mut self) {
        if let Some(s) = &mut self.ssh {
            (s.delivery.queue_went, s.left) = (false, None);
            s.uncertain &= !s.delivery.gives_up()
        }
    }
    /// What waits in the queue goes out by itself after this answer, which needs no
    /// connection.
    pub(super) fn queue_goes(&self) -> bool {
        let f = &self.followups;
        // A pending pause, removal or reorder may never reach the host.
        // Its unchanged snapshot cannot grant permission to send the old head.
        let waits = !f.queue.paused && !f.queue.rows().is_empty() && f.pending.is_none();
        let alone = self
            .ssh
            .as_ref()
            .is_some_and(|s| s.delivery.live_ticket().is_some());
        self.busy && !self.cancelled && waits && alone
    }
    /// The answer is followed again after a break. Its queue goes on as before, unless
    /// something in it is in doubt or was changed: then the user looks at it first.
    pub(super) fn queue_again(&mut self, there: &Value, safe: bool, unchanged: bool) {
        let Some(s) = &mut self.ssh else { return };
        let went = std::mem::take(&mut s.delivery.queue_went);
        // The host shows the queue as paused as long as nobody has read the message that it
        // has reserved, and tells beside it whether the queue goes on behind that one.
        let runs = match there["claimed"].as_str() {
            Some(id) if !id.is_empty() => there["resume"] == true,
            _ => there["paused"] == false,
        };
        let doubt = s.delivery.queue_uncertain() || !runs || !safe;
        let f = &mut self.followups;
        let open = f.editing.is_some() || f.pending.is_some();
        let lacks = f.queue.rows().iter().any(|row| f.missing_files(row));
        if went && self.busy && !self.cancelled && !doubt && !open && !lacks {
            if unchanged {
                f.queue.paused = false
            } else if !f.queue.rows().is_empty() {
                f.show = true;
                self.error = ahead::CHANGED.into();
            }
        }
    }
}

#[cfg(test)]
mod tests;
