//! What a chat on another computer has used. The program there reads the log.
use super::*;
use huddlemux_core::{
    archive::ledger::Ledger,
    remote::bridge::ledger::{FEATURE, decode},
};

/// The answer, with times of the clock of this computer, and whether all was read.
fn read(v: &Value) -> (Option<Box<Ledger>>, bool) {
    let whole = v["whole"] != false;
    let told = huddlemux_core::json::parse(v.to_string().as_bytes()).and_then(|v| decode(&v));
    let clock = steps::Clock::of(v);
    let told = told.map(|mut told| {
        for turn in &mut told.turns {
            turn.at = clock.here(&json!(turn.at)).unwrap_or(turn.at)
        }
        Box::new(told)
    });
    (told, whole)
}
impl App {
    /// Asks when it is time to. It waits while anything else is asked of that computer.
    pub(crate) fn ssh_ledger(&mut self) -> Task<Msg> {
        let t = &mut self.tabs[self.active];
        let Some(s) = &t.ssh else {
            return Task::none();
        };
        let ready = s.key != 0 && !s.starting && !s.lost && !t.loading;
        let link = self.ssh.links.get(&s.space);
        let open = link.is_some_and(|link| {
            let idle = Arc::strong_count(&link.pipe) == 1 && !link.pipe.closed();
            idle && link.knows(FEATURE)
        });
        if !ready || !open || !t.book_asked() {
            return Task::none();
        }
        let id = t.id;
        self.ssh_request(id, Op::Ledger, json!({"op":FEATURE}))
    }
    pub(super) fn ledger_told(&mut self, id: u64, answer: Result<Value, String>) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let (told, whole) = answer.as_ref().map_or((None, true), read);
        t.book_told(told, whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_by_the_clock_here() {
        let now = huddlemux_core::time::now();
        let stats = json!([1, 2, 0, 0, 3, 0, 1, 0.5, false]);
        let v = json!({
            "whole":false, "now":now - 500, "stats":stats, "agents":0, "seconds":4,
            "tools":[["Bash", 2]], "turns":[[now - 600, 2, stats]]
        });
        let (told, whole) = read(&v);
        let told = told.unwrap();
        assert!(!whole && (told.turns[0].at - (now - 100)).abs() <= 1);
        assert_eq!((told.calls(), told.stats.tokens.total), (2, 3));
        // One that still reads says no more than that.
        assert_eq!(read(&json!({"whole":false})), (None, false));
        assert_eq!(read(&json!({"whole":true})), (None, true));
    }
}
