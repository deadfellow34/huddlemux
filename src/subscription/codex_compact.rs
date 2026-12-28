//! A Codex chat that makes a summary of itself between two messages. Codex takes the
//! order at once and works on it as a turn of its own, so this reads on until that is over.
use super::{Backend, Own, codex_ask};
use crate::{
    failure::Kind,
    fork::Fork,
    json::{self, quote},
    model::clean,
    stream::{Event, Sink},
};
use std::time::{Duration, Instant};

pub(super) const PHASE: &str = "Konuşma özetleniyor";
pub(super) const DONE: &str = "Konuşma özetlendi, bağlamda yer açıldı.";
const ALONE: &str = "Codex özet için ek istek almıyor. Yazdığın diğer şeyler kullanılmadı.";
/// Far more than a summary takes. After it the process ends, and the chat goes on with
/// what Codex has saved.
const LIMIT: Duration = Duration::from_secs(300);
const LATE: &str =
    "Codex özeti beş dakikada bitiremedi. Sohbet olduğu gibi duruyor, biraz sonra yeniden dene.";
pub const UNSUMMED: &str =
    "Codex konuşmayı özetleyemedi. Sohbet olduğu gibi duruyor, biraz sonra yeniden dene.";
const ID: &str = "huddlemux-compact";

/// Whether these words say why there is no summary.
pub fn unsummed(words: &str) -> bool {
    [LATE, UNSUMMED].contains(&words)
}
/// Whether these words are about a summary at all.
pub(crate) fn told(words: &str) -> bool {
    words == ALONE || unsummed(words)
}

/// Steps for a goal that Codex worked on when the order came. It ends the one that runs and
/// only then begins the summary, so with a goal not every turn is that.
#[derive(Default)]
struct Steps {
    goal: bool,
    /// The turn that runs has shown itself as the summary.
    sums: bool,
    /// What the running step has said, and the steps that came to their end.
    said: Vec<Vec<u8>>,
    whole: Vec<Vec<u8>>,
}
impl Steps {
    /// Whether the turn that ends like this was only a step.
    fn ends(&self, status: &str) -> bool {
        // A step can make room for itself as well. Codex breaks off no summary.
        self.goal && (!self.sums || status == "interrupted")
    }
    /// One that was broken off is taken up again by the next step.
    fn over(&mut self, status: &str) {
        if status != "interrupted" {
            self.whole.append(&mut self.said)
        }
        self.said.clear();
        self.sums = false
    }
}

impl Backend {
    /// `more` says that the user wrote something behind the order.
    pub(super) fn codex_compact(&mut self, more: bool, out: &mut dyn Sink) -> Result<(), String> {
        let before = out.state().context;
        if more {
            out.event(Event::Notice(ALONE.into()))
        }
        out.state().progress.phase = PHASE.into();
        let id = self.id.clone().ok_or("Codex kimliği eksik.")?;
        self.turns.sent();
        self.pipe.send(&format!(
            r#"{{"method":"thread/compact/start","id":"{ID}","params":{{"threadId":{}}}}}"#,
            quote(&id)
        ))?;
        let most = self.summary(&id, LIMIT, out)?.max(before);
        // Codex can already have said how much is left. Else nobody knows until the next turn.
        let state = out.state();
        if state.context >= most {
            state.invalidate()
        }
        out.push(DONE);
        Ok(())
    }
    /// Gives the most of the context that was in use meanwhile.
    fn summary(
        &mut self,
        id: &str,
        limit: Duration,
        out: &mut dyn Sink,
    ) -> Result<Option<u64>, String> {
        let start = Instant::now();
        let mut most = None;
        let mut turn = String::new();
        // A request that waits is the next line, and no turn of the chat.
        let own = std::mem::take(&mut self.own);
        let mut steps = Steps {
            goal: matches!(own, Own::Waits | Own::Unheard),
            ..Default::default()
        };
        loop {
            out.refresh();
            if out.cancelled() {
                if turn.is_empty() {
                    self.turns.unnamed()
                }
                self.codex_stop();
                return Err(super::STOPPED.into());
            }
            if self.pipe.ignored(start) >= limit {
                out.event(Event::Notice(LATE.into()));
                return Err(LATE.into());
            }
            let Some(line) = self.pipe.tick()? else {
                continue;
            };
            let Some(v) = json::parse(&line) else {
                continue;
            };
            self.turns.see(&v);
            self.goal.see(&v, id);
            steps.goal |= self.goal.active();
            if self.chores.codex(&v) {
                out.event(Event::Chores(self.chores.rows().to_vec()))
            }
            self.commands.see(&v, Some(&mut *out));
            let crew = &mut out.state().progress.agents;
            let new = self.helpers.codex(id, &v, crew);
            let p = &v["params"];
            let theirs = crew.contains(p["threadId"].text());
            if new {
                out.agents()
            }
            if v["id"].exists() && v["method"].exists() {
                // The user is here, so a sub-agent gets an answer as in a turn. The summary
                // itself may do nothing, and a step for the goal ends before it.
                if theirs && self.helpers.crew.asks(&v) {
                    self.hear_request(&v, out)?
                } else {
                    codex_ask::control(&mut self.pipe, &v, None, None)?;
                }
            } else if v["id"].text() == ID && v["error"].exists() {
                return Err(self.no_summary(&v["error"], out));
            }
            if p["threadId"].text() != id {
                continue;
            }
            let of = p["turn"]["id"].text();
            let mut over = None;
            match v["method"].text() {
                "turn/started" if turn.is_empty() && !self.turns.late(of) => {
                    turn = of.into();
                    self.turns.named(of)
                }
                "thread/compacted" if p["turnId"].text() == turn => steps.sums = true,
                "item/started" | "item/completed"
                    if p["turnId"].text() == turn
                        && p["item"]["type"].text() == "contextCompaction" =>
                {
                    steps.sums = true
                }
                "thread/tokenUsage/updated" if p["turnId"].text() == turn => {
                    out.state().codex_usage(&p["tokenUsage"]);
                    most = most.max(out.state().context)
                }
                "turn/completed" if !turn.is_empty() && of == turn => {
                    let status = p["turn"]["status"].text();
                    if steps.ends(status) {
                        over = Some(status.to_owned())
                    } else if status == "completed" {
                        out.event(Event::Mark(Fork::new(id, Some(of))));
                        self.keep_steps(steps.whole);
                        return Ok(most);
                    } else {
                        return Err(self.no_summary(&p["turn"]["error"], out));
                    }
                }
                _ => (),
            }
            if steps.goal && !turn.is_empty() && [of, p["turnId"].text()].contains(&&*turn) {
                steps.said.push(line)
            }
            if let Some(status) = over {
                steps.over(&status);
                turn.clear();
                self.turns.sent()
            }
        }
    }
    /// Whoever listens still hears what was done for the goal before the summary.
    fn keep_steps(&mut self, lines: Vec<Vec<u8>>) {
        if self.heeded && !lines.is_empty() {
            self.own = Own::Waits;
            lines.into_iter().for_each(|line| self.pipe.keep(line))
        }
    }
    /// The card says what was wrong where that is known, and else that it was the summary.
    fn no_summary(&mut self, error: &json::Value<'_>, out: &mut dyn Sink) -> String {
        if self.codex_failed(error, out) != Kind::Unknown {
            return format!("Konuşma özetlenemedi. {}", clean(error["message"].text()));
        }
        out.event(Event::Notice(UNSUMMED.into()));
        UNSUMMED.into()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::subscription::{codex_stop::tests::conn, window::Window};

    #[test]
    fn nobody_waits_longer_than_the_limit() {
        // It says something all the time, but never comes to an end.
        let talks = r#"while :; do echo '{"method":"x","params":{}}'; sleep 0.01; done"#;
        let mut out = Window::new();
        let why = conn(talks).summary("d", Duration::from_millis(80), &mut out);
        assert_eq!(why.unwrap_err(), LATE);
        assert_eq!(out.take(), [LATE]);
    }

    fn edge(method: &str, turn: &str, status: &str) -> String {
        format!(
            r#"{{"method":"turn/{method}","params":{{"threadId":"d","turn":{{"id":"{turn}","status":"{status}"}}}}}}"#
        )
    }
    fn item(turn: &str, kind: &str) -> String {
        format!(
            r#"{{"method":"item/completed","params":{{"threadId":"d","turnId":"{turn}","item":{{"type":"{kind}","id":"i{turn}","text":"Adım {turn}."}}}}}}"#
        )
    }
    /// What Codex says when the order comes while it works on a goal, with `before` ahead.
    fn with_goal(before: &[String]) -> Backend {
        let goal = r#"{"method":"thread/goal/updated","params":{"threadId":"d","goal":{"status":"active"}}}"#;
        let after = [
            r#"{"id":"huddlemux-compact","result":{}}"#.into(),
            // Recorded: it ends the step that runs, and only then begins the summary.
            edge("started", "g2", "inProgress"),
            edge("completed", "g2", "interrupted"),
            edge("started", "c", "inProgress"),
            item("c", "contextCompaction"),
            edge("completed", "c", "completed"),
            edge("started", "g3", "inProgress"),
            item("g3", "agentMessage"),
            edge("completed", "g3", "completed"),
        ];
        let mut codex = conn(&format!(
            "echo '{goal}\n{}'; read order; echo '{}'; read end",
            before.join("\n"),
            after.join("\n")
        ));
        codex.heeded = true;
        codex
    }
    fn heard(codex: &mut Backend) -> String {
        let start = Instant::now();
        while !codex.speaks() {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing comes");
            codex.idle(&mut Default::default());
        }
        let mut window = Window::new();
        codex.listen(&mut window).unwrap();
        window.said
    }

    #[test]
    fn a_step_for_a_goal_that_the_order_ends_is_not_taken_for_the_summary() {
        let mut codex = with_goal(&[]);
        let mut out = Window::new();
        assert_eq!(codex.codex_compact(false, &mut out), Ok(()));
        assert_eq!(out.said, DONE);
        assert!(out.told.is_empty());
        assert_eq!(heard(&mut codex), "Adım g3.\n");
    }

    #[test]
    fn a_step_for_a_goal_that_was_done_before_the_summary_is_heard_after_it() {
        let mut codex = with_goal(&[
            edge("started", "g1", "inProgress"),
            item("g1", "agentMessage"),
            edge("completed", "g1", "completed"),
        ]);
        let start = Instant::now();
        while !codex.speaks() {
            assert!(start.elapsed() < Duration::from_secs(20), "it begins");
            codex.idle(&mut Default::default());
        }
        let mut out = Window::new();
        assert_eq!(codex.codex_compact(false, &mut out), Ok(()));
        assert_eq!(out.said, DONE);
        assert!(out.told.is_empty());
        assert_eq!(heard(&mut codex), "Adım g1.\n");
        assert_eq!(heard(&mut codex), "Adım g3.\n");
    }

    #[test]
    fn a_command_that_ends_during_the_summary_does_not_stay_in_the_list() {
        let command = |method: &str| {
            format!(
                r#"{{"method":"item/{method}","params":{{"threadId":"d","turnId":"t","item":{{"type":"commandExecution","id":"x","command":"make","processId":"7"}}}}}}"#
            )
        };
        let before = [command("started"), edge("completed", "t", "completed")];
        let after = [
            edge("started", "c", "inProgress"),
            command("completed"),
            edge("completed", "c", "completed"),
        ];
        let mut codex = conn(&format!(
            "echo '{}'; read order; echo '{}'; read end",
            before.join("\n"),
            after.join("\n")
        ));
        let start = Instant::now();
        while codex.chores.rows().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(20), "it runs on");
            codex.idle(&mut Default::default());
        }
        codex.codex_compact(false, &mut Window::new()).unwrap();
        assert!(codex.chores.rows().is_empty() && !codex.attends());
    }
}
