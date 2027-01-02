//! The input and the output of the sub-agents. The lines of Claude Code name one number for
//! each, so the parts are counted from the logs while they grow.
use super::{Crew, own_log};
use crate::{
    agents::{Agent, Roster},
    archive::{aide, crew::Spent},
};
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

const PAUSE: Duration = Duration::from_secs(2);
/// The last lines of a log can come a moment after the news of the end.
const LATE: Duration = Duration::from_secs(1);
/// What is read at one look, of all logs together.
const PORTION: u64 = 4 * 1024 * 1024;
/// The log of the chat is looked for among all others, so not for ever.
const TRIES: u8 = 5;

#[derive(Default)]
pub(super) struct Logs {
    looked: Option<Instant>,
    /// How often the log of the chat was not found.
    missed: u8,
    known: HashMap<String, Log>,
}
#[derive(Default)]
struct Log {
    spent: Option<Spent>,
    /// It worked at the last look.
    live: bool,
    /// It has ended and was read to its end.
    over: bool,
}
impl Logs {
    /// `turn`: the pause since the last look is over.
    fn due(&self, a: &Agent, turn: bool) -> bool {
        let live = a.status.live();
        // Another assistant keeps its log elsewhere, and its parts are known.
        let own = !a.id().is_empty() && a.by.is_none() && !a.outside;
        own && match self.known.get(a.id()) {
            // A message can wake one again.
            Some(log) if log.over => turn && live,
            // Nobody may look again after the end of the turn.
            Some(log) => turn || log.live && !live,
            None => turn,
        }
    }
}
impl Crew {
    /// Reads on in the logs of those that work, and once more when one has ended. True when
    /// a row has changed.
    pub(in crate::subscription) fn count(
        &mut self,
        chat: Option<&str>,
        cwd: &Path,
        crew: &mut Roster,
    ) -> bool {
        let logs = &mut self.logs;
        let turn = logs.looked.is_none_or(|at| at.elapsed() >= PAUSE);
        if !crew.rows.iter().any(|a| logs.due(a, turn)) {
            return false;
        }
        if turn {
            logs.looked = Some(Instant::now());
            let there = |id: &String| crew.rows.iter().any(|a| a.id() == id);
            logs.known.retain(|id, _| there(id))
        }
        if self.log.is_none() && logs.missed < TRIES {
            self.log = chat.and_then(|id| own_log(id, cwd));
            logs.missed += u8::from(self.log.is_none())
        }
        let (mut left, mut new) = (PORTION, false);
        for a in &mut crew.rows {
            if !logs.due(a, turn) {
                continue;
            }
            let log = logs.known.entry(a.id().to_owned()).or_default();
            (log.live, log.over) = (a.status.live(), false);
            if log.spent.is_none() {
                let path = self.log.as_ref().and_then(|log| aide::beside(log, a.id()));
                log.spent = path.map(Spent::of)
            }
            if let Some(spent) = &mut log.spent {
                left = spent.read(left);
                let steps = spent.tokens();
                // While more is to be read, the last sum stays. One that cannot be told any
                // more does not.
                if spent.caught() && steps != a.steps {
                    a.steps = steps;
                    new = true
                }
            }
            let caught = log.spent.as_ref().is_none_or(Spent::caught);
            if !log.live && caught && a.updated.elapsed() >= LATE {
                (log.spent, log.over) = (None, true)
            }
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{json::parse, model::Tokens};
    use std::{fs, io::Write, path::PathBuf};

    struct Disk(PathBuf);
    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Disk {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hx-spent-{name}-{}", std::process::id()));
            fs::create_dir_all(dir.join("s1/subagents")).unwrap();
            Self(dir)
        }
        fn add(&self, text: &str) {
            let path = self.0.join("s1/subagents/agent-a1.jsonl");
            let file = fs::OpenOptions::new().create(true).append(true).open(path);
            file.unwrap().write_all(text.as_bytes()).unwrap()
        }
        fn crew(&self) -> Crew {
            Crew {
                log: Some(self.0.join("s1.jsonl")),
                ..Crew::default()
            }
        }
    }
    fn answer(id: &str, input: u64, read: u64, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"id":"{id}","usage":{{"input_tokens":{input},"cache_read_input_tokens":{read},"output_tokens":{output}}}}}}}"#
        ) + "\n"
    }
    fn tell(r: &mut Roster, kind: &str, more: &str) {
        let line = format!(
            r#"{{"type":"system","subtype":"{kind}","task_id":"a1","task_type":"local_agent"{more}}}"#
        );
        r.claude(&parse(line.as_bytes()).unwrap())
    }
    fn parts(r: &Roster) -> Option<(u64, u64, u64)> {
        let parts = |t: Tokens| (t.input - t.read, t.read, t.output);
        r.rows[0].steps.map(parts)
    }
    /// The next look comes after the pause.
    fn later(crew: &mut Crew) {
        crew.logs.looked = None
    }

    #[test]
    fn the_parts_of_a_sub_agent_are_counted_while_its_log_grows() {
        let disk = Disk::new("grows");
        let (mut crew, mut r) = (disk.crew(), Roster::default());
        let look = |crew: &mut Crew, r: &mut Roster| crew.count(None, Path::new("/"), r);
        tell(&mut r, "task_started", "");
        assert!(!look(&mut crew, &mut r), "its log is not there yet");
        disk.add("{\"type\":\"user\",\"message\":{\"content\":\"Bak\"}}\n");
        disk.add(&answer("m1", 100, 0, 1));
        assert!(!look(&mut crew, &mut r), "not at every line");
        later(&mut crew);
        assert!(look(&mut crew, &mut r));
        assert_eq!(parts(&r), Some((100, 0, 1)));

        // The rest of the same answer takes the place of its beginning.
        disk.add(&(answer("m1", 100, 0, 9) + &answer("m2", 10, 100, 5)));
        let half = answer("m3", 20, 110, 7);
        disk.add(&half[..40]);
        tell(
            &mut r,
            "task_progress",
            r#","usage":{"total_tokens":124,"tool_uses":1}"#,
        );
        later(&mut crew);
        assert!(look(&mut crew, &mut r));
        assert_eq!(parts(&r), Some((110, 100, 14)));
        assert_eq!(r.rows[0].tokens, Some(124), "what Claude Code says stays");
        assert_eq!(r.rows[0].breakdown, None);
        later(&mut crew);
        assert!(!look(&mut crew, &mut r), "nothing new");

        // The end is not left to the next pause.
        disk.add(&half[40..]);
        tell(&mut r, "task_notification", r#","status":"completed""#);
        assert!(look(&mut crew, &mut r));
        assert_eq!(parts(&r), Some((130, 210, 21)));
    }
    #[test]
    fn one_that_has_ended_is_read_once_more_and_again_when_it_is_woken() {
        let disk = Disk::new("ends");
        let (mut crew, mut r) = (disk.crew(), Roster::default());
        let look = |crew: &mut Crew, r: &mut Roster| {
            later(crew);
            crew.count(None, Path::new("/"), r)
        };
        tell(&mut r, "task_started", r#","run_id":"a""#);
        disk.add(&answer("m1", 100, 0, 1));
        tell(
            &mut r,
            "task_notification",
            r#","run_id":"a","status":"completed""#,
        );
        assert!(look(&mut crew, &mut r));
        disk.add(&answer("m2", 10, 100, 5));
        r.rows[0].updated = Instant::now().checked_sub(LATE).unwrap();
        assert!(look(&mut crew, &mut r), "its last line came late");
        assert!(crew.logs.known["a1"].spent.is_none(), "nothing is kept");
        disk.add(&answer("m3", 1, 110, 5));
        assert!(!look(&mut crew, &mut r));
        assert_eq!(parts(&r), Some((110, 100, 6)));

        tell(&mut r, "task_started", r#","run_id":"b""#);
        assert!(look(&mut crew, &mut r));
        assert_eq!(parts(&r), Some((111, 210, 11)));
        // A call that does not say all of it: what was counted before is no sum any more.
        disk.add("{\"type\":\"assistant\",\"message\":{\"id\":\"m4\",\"usage\":{\"input_tokens\":5,\"output_tokens\":1}}}\n");
        later(&mut crew);
        assert!(look(&mut crew, &mut r));
        assert_eq!(parts(&r), None);
        r.rows.clear();
        tell(&mut r, "task_started", "");
        r.rows[0].named("a2");
        assert!(!look(&mut crew, &mut r) && !crew.logs.known.contains_key("a1"));
    }
}
