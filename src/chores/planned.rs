//! What Claude Code has planned for later: that it wakes up, or a job that comes again and
//! again. That lives in its process alone, and nothing but the result of the call tells of
//! it. An assistant that is ended because it rests would never come back to it.
use super::{Chore, Chores, TITLE};
use crate::{json::Value, model::clean, time};
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

const WAKES: &str = "ScheduleWakeup";
const REPEATS: &str = "CronCreate";
const DROPS: &str = "CronDelete";
/// Calls whose results are awaited, and plans that are kept.
const MOST: usize = 32;

#[derive(Debug, Default)]
pub(super) struct Planned {
    /// Calls without a result yet, each with its name and what it is about.
    asked: HashMap<String, (&'static str, String)>,
    rows: Vec<Plan>,
}
#[derive(Debug)]
struct Plan {
    chore: Chore,
    /// It comes once, at this time in milliseconds. None when it comes again and again.
    once: Option<i64>,
}
impl Planned {
    pub(super) fn chores(&self) -> impl Iterator<Item = Chore> {
        self.rows.iter().map(|plan| plan.chore.clone())
    }
    fn owns(&self, id: &str) -> bool {
        self.rows.iter().any(|plan| plan.chore.id == id)
    }
    fn asks(&mut self, part: &Value<'_>) {
        let (id, args) = (part["id"].text(), &part["input"]);
        let call = match part["name"].text() {
            WAKES => (WAKES, args["reason"].text()),
            REPEATS => (REPEATS, args["prompt"].text()),
            DROPS => (DROPS, args["id"].text()),
            _ => return,
        };
        if !id.is_empty() && id.len() <= 256 && self.asked.len() < MOST {
            let about = clean(call.1).chars().take(TITLE).collect();
            self.asked.insert(id.into(), (call.0, about));
        }
    }
    fn hears(&mut self, part: &Value<'_>, told: &Value<'_>) {
        let Some((call, about)) = self.asked.remove(part["tool_use_id"].text()) else {
            return;
        };
        if part["is_error"].yes() {
            return;
        }
        let at = |key: &str| told[key].number::<f64>().map(|ms| ms as i64);
        let named = |id: &str| format!("cron-{id}");
        match call {
            // There is only one, and a new one takes its place.
            WAKES => {
                self.drops(WAKES);
                if let Some(at) = at("scheduledFor").filter(|&at| at > 0) {
                    let title = format!("{} · {about}", time::clock(at / 1000));
                    self.keeps(WAKES.into(), title, Some(at))
                }
            }
            REPEATS if !told["id"].text().is_empty() => {
                let title = format!("{} · {about}", clean(told["humanSchedule"].text()));
                let once = at("nextFireAt").filter(|_| !told["recurring"].yes());
                self.keeps(named(told["id"].text()), title, once)
            }
            DROPS => self.drops(&named(&about)),
            _ => (),
        }
    }
    fn keeps(&mut self, id: String, title: String, once: Option<i64>) {
        if self.rows.len() < MOST {
            let title: String = title.chars().take(TITLE).collect();
            let chore = Chore {
                planned: true,
                ..Chore::new(id, title)
            };
            self.rows.push(Plan { chore, once })
        }
    }
    fn drops(&mut self, id: &str) {
        self.rows.retain(|plan| plan.chore.id != id)
    }
}
fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}
impl Chores {
    /// One line of an answer that somebody hears. True when the list is another one.
    pub(crate) fn plans(&mut self, v: &Value<'_>) -> bool {
        if !v["parent_tool_use_id"].text().is_empty() {
            return false;
        }
        self.replans(|planned| {
            for part in v["message"]["content"].items() {
                match part["type"].text() {
                    "tool_use" => planned.asks(part),
                    "tool_result" => planned.hears(part, &v["tool_use_result"]),
                    _ => (),
                }
            }
        })
    }
    /// What was to come once has come. True when the list is another one.
    pub(crate) fn comes(&mut self) -> bool {
        self.comes_at(now())
    }
    fn comes_at(&mut self, now: i64) -> bool {
        let over = |plan: &Plan| plan.once.is_some_and(|at| at <= now);
        self.planned.rows.iter().any(over)
            && self.replans(|planned| planned.rows.retain(|plan| !over(plan)))
    }
    /// It came, and nobody was there to hear it. Work that nobody sees does not keep its
    /// assistant any longer.
    pub(crate) fn unheard(&mut self) {
        self.replans(|planned| planned.rows.clear());
    }
    fn replans(&mut self, change: impl FnOnce(&mut Planned)) -> bool {
        let tasks = self.rows.iter().filter(|c| !self.planned.owns(&c.id));
        let mut rows: Vec<_> = tasks.cloned().collect();
        change(&mut self.planned);
        rows.extend(self.planned.chores());
        self.set(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn titles(c: &Chores) -> Vec<&str> {
        c.rows().iter().map(|c| c.title.as_str()).collect()
    }
    /// A call and its result, as Claude Code 2.1.358 writes them.
    fn call(c: &mut Chores, name: &str, input: &str, told: &str) -> bool {
        let asks = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"toolu_1","name":"{name}","input":{input}}}]}},"parent_tool_use_id":null}}"#
        );
        let hears = format!(
            r#"{{"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"toolu_1","type":"tool_result","content":"-"}}]}},"parent_tool_use_id":null,"tool_use_result":{told}}}"#
        );
        assert!(!c.plans(&parse(asks.as_bytes()).unwrap()));
        c.plans(&parse(hears.as_bytes()).unwrap())
    }
    const LATER: &str = r#"{"delaySeconds":60,"reason":"testlere bak","prompt":"devam"}"#;

    #[test]
    fn a_wake_up_is_told_until_it_comes_or_is_taken_back() {
        let _zone = time::pin(|_| 0);
        let mut c = Chores::default();
        let told = r#"{"scheduledFor":1798459380000,"clampedDelaySeconds":60,"outsideLoop":true}"#;
        assert!(call(&mut c, WAKES, LATER, told));
        assert_eq!(titles(&c), ["12:03 · testlere bak"]);
        assert_eq!(c.end(WAKES), None, "only the assistant can take it back");
        // The list of commands does not name it.
        let task = br#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"npm test"}]}"#;
        assert!(c.claude(&parse(task).unwrap()));
        assert_eq!(titles(&c), ["npm test", "12:03 · testlere bak"]);
        let planned: Vec<_> = c.rows().iter().map(|c| c.planned).collect();
        assert_eq!(planned, [false, true], "nothing of it runs yet");
        assert!(!c.comes_at(1798459379999));
        assert!(c.comes_at(1798459380000));
        assert_eq!(titles(&c), ["npm test"]);

        assert!(call(&mut c, WAKES, LATER, told));
        let later = r#"{"scheduledFor":1798459440000}"#;
        assert!(call(&mut c, WAKES, LATER, later));
        assert_eq!(titles(&c), ["npm test", "12:04 · testlere bak"]);
        let stopped = r#"{"scheduledFor":0,"stopped":true,"cancelledWakeups":1}"#;
        assert!(call(&mut c, WAKES, r#"{"stop":true}"#, stopped));
        assert_eq!(titles(&c), ["npm test"]);
    }
    #[test]
    fn a_job_that_comes_again_stays_until_it_is_deleted() {
        let mut c = Chores::default();
        let asked = r#"{"cron":"*/5 * * * *","prompt":"bak","recurring":true}"#;
        let told = r#"{"id":"4e50ccda","humanSchedule":"Every 5 minutes","recurring":true,"nextFireAt":1798459984488.915}"#;
        assert!(call(&mut c, REPEATS, asked, told));
        assert_eq!(titles(&c), ["Every 5 minutes · bak"]);
        assert!(!c.comes_at(i64::MAX));
        let once = told.replace("true", "false").replace("4e50ccda", "c2");
        assert!(call(&mut c, REPEATS, asked, &once));
        assert!(c.comes_at(1798459984488) && c.rows().len() == 1);
        let gone = (r#"{"id":"4e50ccda"}"#, r#"{"id":"4e50ccda"}"#);
        assert!(call(&mut c, DROPS, gone.0, gone.1));
        assert!(c.rows().is_empty());
        call(&mut c, REPEATS, asked, told);
        c.unheard();
        assert!(c.rows().is_empty());
    }
}
