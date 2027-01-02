//! Which model and which effort the sub-agents of Claude Code use. Its lines name them only
//! when they were chosen for the sub-agent. The model that really runs stands in the log of
//! each, and Claude Code knows the effort of the chat when the user has picked none.
use super::ahead;
use crate::{
    agents::Roster,
    archive::aide,
    catalog,
    index::Index,
    json::{self, Value},
    model::Provider,
    stream::Sink,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
mod spent;

const ID: &str = "huddlemux-effort";
const ASK: &str = r#"{"type":"control_request","request_id":"huddlemux-effort","request":{"subtype":"get_settings"}}"#;
/// A log is written a moment after its sub-agent has begun, and nobody waits for it.
const PAUSE: Duration = Duration::from_secs(3);
const TRIES: u8 = 5;
/// Logs that are opened at one look.
const LOGS: usize = 8;
/// The first answer stands behind the task and what was given along with it.
const HEAD: u64 = 1024 * 1024;

#[derive(Default)]
pub(super) struct Crew {
    /// The log of the chat; those of its sub-agents are in a folder beside it.
    log: Option<PathBuf>,
    looked: HashMap<String, (u8, Instant)>,
    asked: bool,
    /// The effort of the chat, as Claude Code names it.
    level: String,
    logs: spent::Logs,
}
impl Crew {
    /// The next message can have another effort.
    pub(super) fn begin(&mut self) {
        self.asked = false;
        self.level.clear();
        self.looked.clear()
    }
    /// The effort that a sub-agent takes over now. `picked` is the choice of the user.
    pub(super) fn level<'a>(&'a self, picked: Option<&'a str>) -> &'a str {
        let picked = picked.and_then(|effort| catalog::parts(effort).0);
        picked.unwrap_or(&self.level)
    }
    /// Whether Claude Code has to be asked for that, once in a turn.
    pub(super) fn asks(&mut self, picked: Option<&str>, crew: &Roster) -> bool {
        let open = crew.rows.iter().any(|a| a.effort.is_empty());
        open && self.level(picked).is_empty() && !std::mem::replace(&mut self.asked, true)
    }
    /// The answer to `ASK`. False when the line is about something else.
    pub(super) fn answered(&mut self, v: &Value<'_>, crew: &mut Roster) -> Option<bool> {
        if !ahead::answers(v, ID) {
            return None;
        }
        self.level = v["response"]["response"]["applied"]["effort"].text().into();
        Some(crew.effort(&self.level))
    }
    /// Reads the model from the logs of those that nobody has named one for. True when a row
    /// has changed.
    pub(super) fn look(&mut self, chat: Option<&str>, cwd: &Path, crew: &mut Roster) -> bool {
        let due = |a: &&crate::agents::Agent| {
            let known = a.sure() || a.id().is_empty();
            let looked = self.looked.get(a.id());
            !known
                && looked
                    .is_none_or(|(n, at)| *n < TRIES && (!a.status.live() || at.elapsed() >= PAUSE))
        };
        let due = crew.rows.iter().filter(due).take(LOGS);
        let due: Vec<_> = due.map(|a| a.id().to_owned()).collect();
        if due.is_empty() {
            return false;
        }
        if self.log.is_none() {
            self.log = chat.and_then(|id| own_log(id, cwd))
        }
        let mut new = false;
        for id in due {
            let tries = self.looked.get(&id).map_or(1, |(n, _)| n + 1);
            self.looked.insert(id.clone(), (tries, Instant::now()));
            let path = self.log.as_ref().and_then(|log| aide::beside(log, &id));
            new |= match path.and_then(|path| first(&path)) {
                Some(line) => json::parse(&line).is_some_and(|v| {
                    // The effort is not in the logs of every version.
                    crew.told(&id, &v) | crew.told(&id, &v["message"])
                }),
                None => tries >= TRIES && crew.unnamed(&id),
            }
        }
        new
    }
}
impl super::Backend {
    /// Counts on what the sub-agents have used, also between two turns.
    pub(crate) fn count_crew(&mut self, crew: &mut Roster) -> bool {
        let counts = self.provider == Provider::Claude && !self.background;
        counts && self.crew.count(self.id.as_deref(), &self.cwd, crew)
    }
    /// A line about the sub-agents while a turn runs.
    pub(super) fn claude_crew(
        &mut self,
        v: &Value<'_>,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        let hud = reply.state();
        let crew = &mut hud.progress.agents;
        let picked = self.effort.as_deref();
        crew.led(&hud.model, self.crew.level(picked));
        crew.claude(v);
        // Nobody watches the sub-agents of a task in the background.
        if self.background {
            return Ok(());
        }
        self.crew.look(self.id.as_deref(), &self.cwd, crew);
        if self.crew.asks(picked, crew) {
            self.pipe.send(ASK)?
        }
        Ok(())
    }
}
fn own_log(id: &str, cwd: &Path) -> Option<PathBuf> {
    // Tests leave the logs of whoever runs them alone.
    if cfg!(test) {
        return None;
    }
    Index::new().ok()?.transcript(Provider::Claude, id, cwd)
}
/// The first line of a log that names the model of an answer.
fn first(path: &Path) -> Option<Vec<u8>> {
    let lines = BufReader::new(File::open(path).ok()?.take(HEAD)).split(b'\n');
    lines.map_while(Result::ok).find(|line| {
        json::parse(line).is_some_and(|v| {
            let model = v["message"]["model"].text();
            // What Claude Code says itself stands in angle brackets.
            v["type"].text() == "assistant" && !model.is_empty() && !model.starts_with('<')
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn crew(role: &str) -> Roster {
        let mut r = Roster::default();
        let line = format!(
            r#"{{"type":"system","subtype":"task_started","task_id":"a1","task_type":"local_agent","subagent_type":"{role}"}}"#
        );
        r.led("claude-opus-5-6", "");
        r.claude(&parse(line.as_bytes()).unwrap());
        r
    }
    fn uses(r: &Roster) -> (&str, &str) {
        (&r.rows[0].model, &r.rows[0].effort)
    }

    #[test]
    fn the_model_of_a_sub_agent_is_read_from_its_log() {
        let dir = std::env::temp_dir().join(format!("hx-crew-{}", std::process::id()));
        let folder = dir.join("s1/subagents");
        std::fs::create_dir_all(&folder).unwrap();
        let mut known = Crew {
            log: Some(dir.join("s1.jsonl")),
            ..Crew::default()
        };
        let mut r = crew("Explore");
        assert_eq!(uses(&r).0, "");
        assert!(!known.look(None, &dir, &mut r), "its log is not there yet");
        let rows = [
            r#"{"type":"user","message":{"role":"user","content":"Bak"}}"#,
            r#"{"type":"assistant","message":{"model":"<synthetic>","content":[]}}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-5-5","content":[]}}"#,
        ];
        std::fs::write(folder.join("agent-a1.jsonl"), rows.join("\n")).unwrap();
        assert!(!known.look(None, &dir, &mut r), "not at every line");
        known.looked.clear();
        assert!(known.look(None, &dir, &mut r));
        assert_eq!(uses(&r).0, "claude-haiku-5-5");
        known.looked.clear();
        assert!(!known.look(None, &dir, &mut r) && known.looked.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn without_a_log_it_is_most_likely_the_model_of_the_chat() {
        let (mut known, mut r) = (Crew::default(), crew("Explore"));
        let long_ago = Instant::now().checked_sub(PAUSE).unwrap();
        for n in 1..=TRIES {
            assert_eq!(known.look(None, Path::new("/"), &mut r), n == TRIES);
            known.looked.get_mut("a1").unwrap().1 = long_ago
        }
        assert_eq!(uses(&r).0, "claude-opus-5-6");
        assert!(!known.look(None, Path::new("/"), &mut r));
    }
    #[test]
    fn claude_code_is_asked_once_for_an_effort_that_nobody_picked() {
        let (mut known, mut r) = (Crew::default(), crew(""));
        assert!(!known.asks(Some("high+ultracode"), &r));
        assert!(known.asks(Some("auto"), &r) && !known.asks(None, &r));
        let other = br#"{"type":"control_response","response":{"request_id":"x"}}"#;
        assert_eq!(known.answered(&parse(other).unwrap(), &mut r), None);
        let told = br#"{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux-effort","response":{"applied":{"model":"claude-opus-5-6","effort":"xhigh"}}}}"#;
        assert_eq!(known.answered(&parse(told).unwrap(), &mut r), Some(true));
        assert_eq!(uses(&r), ("claude-opus-5-6", "xhigh"));
        assert_eq!(
            (known.level(None), known.level(Some("low"))),
            ("xhigh", "low")
        );
        known.begin();
        assert_eq!(known.level(None), "");
    }
}
