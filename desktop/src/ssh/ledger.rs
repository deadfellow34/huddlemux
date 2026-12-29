//! What a chat on another computer has used. The program there reads the log.
use super::*;
use crate::ledger::past::Way;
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
    /// How to read what a chat has used that the open one went on from. The host tells it for
    /// every chat in its list.
    pub(crate) fn past_there(&self, key: &str) -> Way {
        let space = self.current().ssh.as_ref().map(|s| &s.space);
        let link = space.and_then(|space| Some((space, self.ssh.links.get(space)?)));
        let Some((space, link)) = link.filter(|(_, link)| !link.pipe.closed()) else {
            return Way::Later;
        };
        if !link.knows(FEATURE) {
            return Way::Never;
        }
        let same = |row: &&Value| {
            let conn = provider(&get(row, "provider"));
            let own = conn.and_then(|conn| list::note_key(space, conn, &get(row, "session")));
            own.is_some_and(|own| own == key)
        };
        // A chat that began in this window is not in the list yet.
        let change = self.current().continuation.as_ref();
        let left = || change?.number(key, space, link.generation);
        let row = link.rows.iter().find(same).map(|row| number(row, "key"));
        let Some(row) = row.or_else(left) else {
            return match link.rows.is_empty() {
                true => Way::Later,
                false => Way::Never,
            };
        };
        // Whatever else is asked of that computer goes first.
        if Arc::strong_count(&link.pipe) > 1 {
            return Way::Later;
        }
        let ask = json!({"op":FEATURE, "project":link.root, "key":row});
        let pipe = link.pipe.clone();
        Way::Read(Box::new(move || match pipe.exchange(ask) {
            Ok((_, told)) => read(&told),
            Err(_) => (None, false),
        }))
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
    fn a_chat_that_was_left_is_asked_for_by_its_own_row() {
        let mut a = App::new().0;
        a.far("Ofis", std::env::temp_dir());
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        let key = list::note_key(&space, Connection::Codex, "b2").unwrap();
        assert!(matches!(a.past_there(&key), Way::Never), "an older host");
        let link = a.ssh.links.get_mut(&space).unwrap();
        link.features.push(FEATURE.into());
        assert!(matches!(a.past_there(&key), Way::Later), "no list yet");
        let link = a.ssh.links.get_mut(&space).unwrap();
        link.rows = vec![json!({"key":9, "provider":"claude", "session":"b2"})];
        assert!(matches!(a.past_there(&key), Way::Never), "nobody has it");
        let (tx, asked) = std::sync::mpsc::channel();
        let link = a.ssh.links.get_mut(&space).unwrap();
        link.rows
            .push(json!({"key":12, "provider":"codex", "session":"b2"}));
        link.pipe = Pipe::to(move |v| {
            tx.send((v["op"].clone(), v["key"].clone())).unwrap();
            let stats = json!([1, 2, 0, 0, 3, 0, 1, 0.5, false]);
            Ok(json!({"whole":true, "stats":stats, "agents":0, "seconds":4}))
        });
        let Way::Read(read) = a.past_there(&key) else {
            panic!("it can be read")
        };
        let (told, whole) = read();
        assert_eq!(asked.recv().unwrap(), (json!(FEATURE), json!(12)));
        assert!(whole && told.unwrap().stats.tokens.total == 3);
    }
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
