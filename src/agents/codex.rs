//! The turns of the sub-agents of Codex. Each of those is a thread of its own. Nothing but
//! its turns tells that one has failed, or that a message has woken one that had ended.
use super::{Roster, Status, key, replace};
use crate::json::Value;
use std::collections::HashMap;

/// So many threads are remembered beside the rows.
const THREADS: usize = 256;
/// The item that tells the end of a turn is named after it.
const ENDED: &str = "subagent-completed-";

#[derive(Clone, Debug, Default)]
pub(super) struct Threads {
    /// The running turn of each thread.
    turns: HashMap<String, String>,
    /// Threads without a row that got a message, with its sender and their name. That alone
    /// does not mean that they work.
    spoken: HashMap<String, (String, String)>,
}
impl Threads {
    /// The item tells of a turn that ended before the one that runs now.
    pub(super) fn earlier(&self, thread: &str, item: &Value<'_>) -> bool {
        let ended = item["id"].text().strip_prefix(ENDED);
        let now = self.turns.get(thread);
        ended.is_some_and(|ended| now.is_some_and(|now| now != ended))
    }
}
fn room<T>(all: &HashMap<String, T>, thread: &str) -> bool {
    all.len() < THREADS || all.contains_key(thread)
}
impl Roster {
    /// One line of Codex. True when it changes what is known of a sub-agent.
    pub(crate) fn codex_turn(&mut self, root: &str, v: &Value<'_>) -> bool {
        let p = &v["params"];
        let (thread, turn) = (p["threadId"].text(), &p["turn"]);
        if thread == root || !key(thread) {
            return false;
        }
        match v["method"].text() {
            "turn/started" => {
                if room(&self.threads.turns, thread) {
                    let turn = turn["id"].text().to_owned();
                    self.threads.turns.insert(thread.to_owned(), turn);
                }
                self.wakes(thread)
            }
            "turn/completed" => {
                let turns = &mut self.threads.turns;
                if turns
                    .get(thread)
                    .is_some_and(|now| now != turn["id"].text())
                {
                    return false;
                }
                turns.remove(thread);
                match turn["status"].text() {
                    "interrupted" => self.ends(thread, Status::Stopped),
                    "failed" => self.ends(thread, Status::Failed),
                    // An item of its parent tells of a good end.
                    _ => false,
                }
            }
            _ => false,
        }
    }
    fn ends(&mut self, thread: &str, status: Status) -> bool {
        let row = self.find(thread).map(|i| &mut self.rows[i]);
        let Some(a) = row.filter(|a| a.status.live()) else {
            return false;
        };
        a.set(status, None);
        true
    }
    /// One that has no row, as it ended before this answer, got a message.
    pub(super) fn spoken_to(&mut self, thread: &str, sender: &str, name: &str) {
        if room(&self.threads.spoken, thread) {
            let about = (sender.to_owned(), name.to_owned());
            self.threads.spoken.insert(thread.to_owned(), about);
        }
        self.wakes(thread);
    }
    /// A turn of it runs, also when its row says that it had ended.
    fn wakes(&mut self, thread: &str) -> bool {
        if !self.threads.turns.contains_key(thread) {
            return false;
        }
        if !self.contains(thread) {
            let Some((sender, name)) = self.threads.spoken.remove(thread) else {
                return false;
            };
            let Some(a) = self.get(&[thread], "", true, &sender) else {
                return false;
            };
            a.named(thread);
            replace(&mut a.title, &name)
        }
        let row = self.find(thread).map(|i| &mut self.rows[i]);
        let Some(a) = row.filter(|a| a.status != Status::Running) else {
            return false;
        };
        a.set(Status::Running, None);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    /// The lines of codex-cli 0.179.0 for a sub-agent "c" of the thread "d".
    fn turn(method: &str, id: &str, status: &str) -> String {
        format!(
            r#"{{"method":"turn/{method}","params":{{"threadId":"c","turn":{{"id":"{id}","items":[],"status":"{status}","error":null}}}}}}"#
        )
    }
    fn item(kind: &str, id: &str) -> String {
        format!(
            r#"{{"method":"item/completed","params":{{"threadId":"d","turnId":"t","item":{{"type":"subAgentActivity","model":null,"reasoningEffort":null,"id":"{id}","kind":"{kind}","agentThreadId":"c","agentPath":"/root/isci"}}}}}}"#
        )
    }
    fn hear(r: &mut Roster, line: &str) {
        let v = parse(line.as_bytes()).unwrap();
        r.codex_turn("d", &v);
        r.codex("d", &v["params"])
    }
    fn begun() -> Roster {
        let mut r = Roster::default();
        hear(&mut r, &item("started", "call_a"));
        hear(&mut r, &turn("started", "u1", "inProgress"));
        assert_eq!(r.rows[0].status, Status::Running);
        r
    }
    fn done(r: &mut Roster, id: &str) {
        hear(r, &turn("completed", id, "completed"));
        hear(r, &item("completed", &format!("{ENDED}{id}")))
    }

    #[test]
    fn an_agent_whose_turn_failed_does_not_work_for_ever() {
        let mut r = begun();
        hear(&mut r, &turn("completed", "u1", "failed"));
        assert_eq!(r.rows[0].status, Status::Failed);
        assert!(!r.running());
    }
    #[test]
    fn an_agent_that_has_ended_works_again_after_a_follow_up() {
        let mut r = begun();
        done(&mut r, "u1");
        assert_eq!(r.rows[0].status, Status::Complete);
        // A message alone wakes nobody.
        hear(&mut r, &item("interacted", "call_s"));
        assert_eq!(r.rows[0].status, Status::Complete);
        hear(&mut r, &item("interacted", "call_f"));
        hear(&mut r, &turn("started", "u2", "inProgress"));
        assert!(r.works("c") && r.rows.len() == 1);
        done(&mut r, "u2");
        assert_eq!(r.rows[0].status, Status::Complete);
    }
    #[test]
    fn the_end_of_an_earlier_turn_does_not_end_the_next_one() {
        let mut r = begun();
        hear(&mut r, &turn("completed", "u1", "completed"));
        hear(&mut r, &turn("started", "u2", "inProgress"));
        hear(&mut r, &item("completed", &format!("{ENDED}u1")));
        assert!(r.works("c"));
        done(&mut r, "u2");
        assert!(!r.running());
    }
    #[test]
    fn an_agent_of_an_earlier_answer_is_shown_when_it_works_again() {
        let (said, woken) = (item("interacted", "call_f"), turn("started", "u2", "x"));
        for lines in [[&said, &woken], [&woken, &said]] {
            let mut r = begun();
            done(&mut r, "u1");
            r.move_on();
            assert!(r.rows.is_empty());
            for line in lines {
                hear(&mut r, line)
            }
            assert!(r.works("c"));
            assert_eq!(r.rows[0].title, "/root/isci");
            done(&mut r, "u2");
            assert!(!r.running());
        }
        // Nobody of this chat has spoken to it.
        let mut r = Roster::default();
        hear(&mut r, &woken);
        assert!(r.rows.is_empty());
        hear(
            &mut r,
            &woken.replace(r#""threadId":"c""#, r#""threadId":"d""#),
        );
        assert!(r.rows.is_empty());
    }
}
