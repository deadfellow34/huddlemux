//! Turns that Codex begins by itself. With a goal it goes on after its answer, turn after
//! turn, until the goal is reached, paused or blocked. Nobody has sent a message for them.
use super::Own;
use crate::{
    json::Value,
    stream::{Event, Sink},
};

/// Why Codex does not go on with a goal that is not reached.
const STOPS: [(&str, &str); 3] = [
    (
        "blocked",
        "Codex hedefte takıldı ve durdu. Son yanıtında nedenini yazmış olabilir.",
    ),
    (
        "usageLimited",
        "Codex hedefe devam edemedi, bu hesabın kotası doldu.",
    ),
    (
        "budgetLimited",
        "Codex hedefte durdu, hedefin token bütçesi bitti.",
    ),
];
/// Whether a notice says that.
pub(super) fn told(notice: &str) -> bool {
    STOPS.iter().any(|(_, says)| *says == notice)
}

/// Whether the thread has a goal that Codex works on.
#[derive(Default)]
pub(super) struct Goal {
    active: bool,
    /// Why it has stopped, until somebody is told.
    news: Option<&'static str>,
}
impl Goal {
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn tell(&mut self, out: &mut dyn Sink) {
        if let Some(news) = self.news.take() {
            out.event(Event::Notice(news.into()))
        }
    }
    pub fn see(&mut self, v: &Value<'_>, thread: &str) {
        let p = &v["params"];
        if p["threadId"].text() != thread {
            return;
        }
        match v["method"].text() {
            "thread/goal/updated" => {
                let status = p["goal"]["status"].text();
                let active = status == "active";
                // Codex also tells each step of the count, with the same status.
                if self.active || active {
                    let stop = STOPS.iter().find(|(name, _)| *name == status);
                    self.news = stop.map(|(_, says)| *says)
                }
                self.active = active
            }
            "thread/goal/cleared" => self.active = false,
            _ => (),
        }
    }
}
/// The turn of this line, when it begins or ends one of the main thread.
pub(super) fn turn<'a>(v: &'a Value<'_>, thread: &str) -> Option<&'a str> {
    let p = &v["params"];
    let edge = matches!(v["method"].text(), "turn/started" | "turn/completed");
    (edge && p["threadId"].text() == thread).then(|| p["turn"]["id"].text())
}
impl Own {
    /// A turn has begun or ended between two messages. True when the line is kept for
    /// somebody who listens.
    pub(super) fn codex(&mut self, v: &Value<'_>, heeded: bool) -> bool {
        *self = match (v["method"].text(), *self) {
            ("turn/started", Own::Unheard) => Own::Unheard,
            ("turn/started", _) if heeded => Own::Waits,
            ("turn/started", _) => Own::Unheard,
            _ => Own::None,
        };
        *self == Own::Waits
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::{
        agents::Roster,
        subscription::{Backend, codex_stop::tests::conn, window::Window},
    };
    use std::time::{Duration, Instant};

    /// Recorded: Codex sets a goal in the turn of the user and reaches it two turns later.
    const GOAL: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/subscription/codex_own/goal.txt"
    );
    const FIRST: &str = "Hedefi koydum, birinci adım bitti.\n";

    fn until(codex: &mut Backend, what: &str, done: impl Fn(&Backend) -> bool) {
        let start = Instant::now();
        while !done(codex) {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            codex.idle(&mut Roster::default());
        }
    }

    #[test]
    fn what_codex_does_for_a_goal_after_its_answer_is_heard_turn_by_turn() {
        let mut codex = conn(&format!("read ask; cat '{GOAL}'; read end"));
        codex.heeded = true;
        let mut window = Window::new();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.said, FIRST);
        // Something still comes, so the program has to stay.
        assert!(codex.attends());
        for words in ["İkinci adım (kendiliğinden).\n", "Hedef tamam.\n"] {
            until(&mut codex, words, Backend::speaks);
            assert!(codex.talks() && codex.attends());
            let mut window = Window::new();
            codex.listen(&mut window).unwrap();
            assert_eq!(window.said, words);
        }
        codex.idle(&mut Roster::default());
        assert!(!codex.talks() && !codex.attends(), "the goal is reached");
    }

    #[test]
    fn a_goal_that_stops_before_its_end_says_why() {
        let goal = |status: &str| {
            format!(
                r#"{{"method":"thread/goal/updated","params":{{"threadId":"d","goal":{{"status":"{status}"}}}}}}"#
            )
        };
        for (status, says) in [
            (
                "blocked",
                Some("Codex hedefte takıldı ve durdu. Son yanıtında nedenini yazmış olabilir."),
            ),
            (
                "usageLimited",
                Some("Codex hedefe devam edemedi, bu hesabın kotası doldu."),
            ),
            (
                "budgetLimited",
                Some("Codex hedefte durdu, hedefin token bütçesi bitti."),
            ),
            ("paused", None),
            ("complete", None),
        ] {
            let lines = [goal("active"), goal(status), goal(status)].join("\n");
            // During a turn, and between two of them.
            let mut codex = conn(&format!(
                r#"read ask; echo '{{"id":5,"result":{{"turn":{{"id":"t2"}}}}}}
{lines}
{{"method":"turn/completed","params":{{"threadId":"d","turn":{{"id":"t2","status":"completed"}}}}}}
{lines}
{{"method":"thread/goal/cleared","params":{{"threadId":"d"}}}}'; read end"#
            ));
            let mut window = Window::new();
            codex.codex_turn(Some("[]"), &mut window).unwrap();
            assert_eq!(window.take(), Vec::from_iter(says), "{status}");
            let start = Instant::now();
            while says.is_some() && window.told.is_empty() {
                assert!(start.elapsed() < Duration::from_secs(20), "{status}");
                codex.idle(&mut Roster::default());
                codex.pass_on(&mut window);
            }
            assert_eq!(window.take(), Vec::from_iter(says), "{status}");
            assert!(says.is_none_or(super::told));
        }
    }

    #[test]
    fn unheard_turns_for_a_goal_do_not_stand_in_front_of_the_next_answer() {
        let next = r#"{"id":6,"result":{"turn":{"id":"t3"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"d","turnId":"t3","itemId":"n","delta":"Yeni yanıt"}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t3","status":"completed"}}}"#;
        let mut codex = conn(&format!(
            "read ask; cat '{GOAL}'; read ask; echo '{next}'; read end"
        ));
        codex.codex_turn(Some("[]"), &mut Window::new()).unwrap();
        assert!(codex.attends());
        until(&mut codex, "the goal is reached", |codex| !codex.attends());
        let mut window = Window::new();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.said, "Yeni yanıt");
    }

    #[test]
    fn a_turn_for_a_goal_can_be_stopped() {
        let turn = |method: &str, status: &str| {
            format!(
                r#"echo '{{"method":"turn/{method}","params":{{"threadId":"d","turn":{{"id":"g1","status":"{status}"}}}}}}'"#
            )
        };
        let mut codex = conn(&format!(
            "{}; while read stop; do case $stop in *turn/interrupt*g1*) {};; esac; done",
            turn("started", "inProgress"),
            turn("completed", "interrupted")
        ));
        codex.heeded = true;
        until(&mut codex, "begins", Backend::speaks);
        let mut window = Window::new();
        window.stopped = true;
        assert!(codex.listen(&mut window).is_err());
        assert!(codex.turns.late("g1"));
        until(&mut codex, "ends", |codex| codex.turns.end("d").is_none());
    }

    #[test]
    fn a_goal_that_nobody_listens_to_comes_to_its_end_although_codex_tells_the_quota() {
        // Recorded as well: Codex tells the quota in every turn, here before its end.
        let quota = r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":21}}}}"#;
        let mut codex = conn(&format!(
            "read ask; while read -r line; do case $line in *turn/completed*) echo '{quota}';; esac; printf '%s\\n' \"$line\"; done < '{GOAL}'; read end"
        ));
        codex.heeded = true;
        codex.codex_turn(Some("[]"), &mut Window::new()).unwrap();
        for turn in ["first", "second"] {
            until(&mut codex, turn, Backend::speaks);
            codex.unheard();
        }
        until(&mut codex, "the goal is reached", |codex| !codex.attends());
    }
}
