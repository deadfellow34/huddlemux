//! Requests for which other programs or the network are asked: `gh`, Docker, a database, the
//! quotas. The host answers one request after the other, so one of these would hold up a stop,
//! a permission and the messages of all chats of the connection. They run beside the others,
//! and the window collects the result with `verify_poll`.
use super::{BAD, HashMap, Path, READ_ONLY, Value, json, quote, random_code};
use crate::{
    allowance,
    checkpoint::{self, Checkpoint},
    github, ops, renewal, symbols, team,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Outcome = Result<String, String>;
/// So many run at once. One more is answered in its turn, like all of an older window.
const MOST: usize = 8;
/// Nobody collects a result any more after this time.
const KEPT: Duration = Duration::from_secs(3600);

/// The window asks for these with `background`.
pub fn knows(op: &str) -> bool {
    matches!(
        op,
        "github" | "symbols" | "ci" | "services" | "db" | "logwatch" | "web" | "team"
    ) || op == renewal::FEATURE
}
/// Needs nothing but the folder of the project.
fn answer(v: &Value<'_>, dir: &Path, write: bool) -> Outcome {
    let action = v["action"].text();
    let output = |out: String| format!(r#"{{"output":{}}}"#, quote(&out));
    let log = |log: String| format!(r#"{{"log":{}}}"#, quote(&log));
    match (v["op"].text(), action) {
        ("github", "create_pr") | ("services", "start" | "stop" | "restart") if !write => {
            Err(READ_ONLY.into())
        }
        ("github", "create_pr") => {
            let (title, body) = (v["title"].text(), v["body"].text());
            let url = github::create_pr(dir, title, body, v["draft"].yes())?;
            Ok(format!(r#"{{"url":{}}}"#, quote(&url)))
        }
        ("github", _) => Ok(github::encode(&github::list(dir)?)),
        ("symbols", "extract") => {
            let line = v["line"].number::<usize>().unwrap_or(1);
            let body = symbols::extract_symbol(dir, v["path"].text(), line)?;
            Ok(format!(r#"{{"body":{}}}"#, quote(&body)))
        }
        ("symbols", _) => {
            let hits = symbols::search_symbols(dir, v["query"].text(), 40);
            Ok(symbols::encode_symbols(&hits))
        }
        ("ci", "log") => {
            let id = v["item_id"].number::<u64>().ok_or(BAD)?;
            ops::ci_failed_log(dir, id).map(log)
        }
        ("ci", "pr_comments") => {
            let pr = v["pr"].number::<u64>().ok_or(BAD)?;
            Ok(ops::encode_pr_comments(&ops::pr_comments(dir, pr)?))
        }
        ("ci", _) => Ok(ops::encode_ci(&ops::ci_runs(dir)?)),
        ("services", "logs") => ops::docker_logs(dir, v["name"].text()).map(log),
        ("services", _) => {
            if matches!(action, "start" | "stop" | "restart") {
                ops::docker_action(dir, v["name"].text(), action)?;
            }
            Ok(ops::encode_services(&ops::list_services(dir)))
        }
        ("db", "query") => ops::db_query(dir, v["target"].text(), v["sql"].text()).map(output),
        ("db", _) => ops::db_schema(dir, v["target"].text()).map(output),
        ("logwatch", _) => ops::scan_log_errors(dir, v["source"].text()).map(output),
        ("web", _) => {
            let doc = symbols::fetch_web_doc(v["url"].text())?;
            Ok(format!(r#"{{"doc":{}}}"#, quote(&doc)))
        }
        ("team", _) => team::bridge_dispatch(dir, v, write),
        _ => Err(BAD.into()),
    }
}

/// Those of one project that run, or whose result waits for the window. When the connection
/// ends nobody waits for them: what they have begun comes to its end by itself.
#[derive(Default)]
pub(super) struct Asked(HashMap<String, (Instant, mpsc::Receiver<Outcome>)>);
impl Asked {
    pub(super) fn answer(&mut self, v: &Value<'_>, dir: &Path, write: bool) -> Outcome {
        let (sent, place) = (v.encode(), dir.to_owned());
        let work = move || {
            let v = json::parse(sent.as_bytes()).ok_or(BAD)?;
            answer(&v, &place, write)
        };
        self.run(v, work)
    }
    /// What was measured, with what the assistants say about their quotas now.
    pub(super) fn measured(
        &mut self,
        v: &Value<'_>,
        dir: &Path,
        mut report: allowance::Dashboard,
        knows: bool,
    ) -> Outcome {
        let dir = dir.to_owned();
        self.run(v, move || {
            allowance::refresh(&mut report.cards, &dir);
            super::accounts::seen(&mut report, knows);
            Ok(report.encode())
        })
    }
    /// How the assistants stand, or the update of one. `used`: a chat here works with it.
    pub(super) fn renewal(
        &mut self,
        v: &Value<'_>,
        dir: &Path,
        write: bool,
        used: bool,
    ) -> Outcome {
        if self.0.len() >= MOST {
            return Err("Orada çok iş sürüyor. Biri bitince yeniden dene.".into());
        }
        let (sent, dir) = (v.encode(), dir.to_owned());
        self.run(v, move || {
            let v = json::parse(sent.as_bytes()).ok_or(BAD)?;
            renewal::answer(&v, &dir, write, used)
        })
    }
    /// The files as they are now. The messages that come after this wait for it (worker.rs),
    /// and nothing else does.
    pub(super) fn capture(&mut self, v: &Value<'_>, dir: &Path) -> Outcome {
        let coming = Checkpoint::coming(dir)?;
        let (dir, label) = (dir.to_owned(), v["label"].text().to_owned());
        self.run(v, move || {
            let _coming = coming;
            Checkpoint::capture(&dir, &label)?;
            Ok(checkpoint::encode_list(&Checkpoint::list(&dir)?))
        })
    }
    /// An older window waits for the answer itself.
    pub(super) fn run(
        &mut self,
        v: &Value<'_>,
        work: impl FnOnce() -> Outcome + Send + 'static,
    ) -> Outcome {
        self.0.retain(|_, (since, _)| since.elapsed() < KEPT);
        if !v["background"].yes() || self.0.len() >= MOST {
            return work();
        }
        let key = random_code()?;
        let (tell, told) = mpsc::channel();
        let run = move || {
            let _ = tell.send(work());
        };
        let name = thread::Builder::new().name("slow".into());
        name.spawn(run).map_err(|e| e.to_string())?;
        let begun = format!(r#"{{"check":{}}}"#, quote(&key));
        self.0.insert(key, (Instant::now(), told));
        Ok(begun)
    }
    pub(super) fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    /// With `stop` nobody waits for it any more.
    pub(super) fn collect(&mut self, key: &str, stop: bool) -> Outcome {
        let (_, told) = self.0.get(key).ok_or(BAD)?;
        let outcome = match told.try_recv() {
            _ if stop => Ok("{}".into()),
            Err(mpsc::TryRecvError::Empty) => return Ok(r#"{"pending":true}"#.into()),
            Err(_) => Err("İşlem yarıda kaldı.".into()),
            Ok(outcome) => outcome,
        };
        self.0.remove(key);
        outcome
    }
}
