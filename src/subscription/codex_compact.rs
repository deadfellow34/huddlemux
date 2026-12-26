//! A Codex chat that makes a summary of itself between two messages. Codex takes the
//! order at once and works on it as a turn of its own, so this reads on until that is over.
use super::{Backend, codex_ask};
use crate::{
    failure::{Failure, Kind},
    fork::Fork,
    json::{self, quote},
    model::clean,
    stream::{Event, Sink},
};
use std::time::{Duration, Instant};

const PHASE: &str = "Konuşma özetleniyor";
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
        loop {
            out.refresh();
            if out.cancelled() {
                if turn.is_empty() {
                    self.turns.unnamed()
                }
                self.codex_stop();
                return Err(super::STOPPED.into());
            }
            if start.elapsed() >= limit {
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
            self.commands.see(&v, Some(&mut *out));
            let p = &v["params"];
            if v["id"].exists() && v["method"].exists() {
                codex_ask::control(&mut self.pipe, &v, None, None)?;
            } else if v["id"].text() == ID && v["error"].exists() {
                return Err(failed(&v["error"], out));
            }
            if p["threadId"].text() != id {
                continue;
            }
            let of = p["turn"]["id"].text();
            match v["method"].text() {
                "turn/started" if turn.is_empty() && !self.turns.late(of) => {
                    turn = of.into();
                    self.turns.named(of);
                    out.event(Event::Mark(Fork::new(id, Some(of))))
                }
                "thread/tokenUsage/updated" if p["turnId"].text() == turn => {
                    out.state().codex_usage(&p["tokenUsage"]);
                    most = most.max(out.state().context)
                }
                "turn/completed" if !turn.is_empty() && of == turn => {
                    if p["turn"]["status"].text() == "completed" {
                        return Ok(most);
                    }
                    return Err(failed(&p["turn"]["error"], out));
                }
                _ => (),
            }
        }
    }
}
/// The card says what was wrong where that is known, and else that it was the summary.
fn failed(error: &json::Value<'_>, out: &mut dyn Sink) -> String {
    let failure = Failure::provider(error);
    let known = failure.kind != Kind::Unknown;
    out.event(Event::Failure(failure));
    if known {
        return format!("Konuşma özetlenemedi. {}", clean(error["message"].text()));
    }
    out.event(Event::Notice(UNSUMMED.into()));
    UNSUMMED.into()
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
}
