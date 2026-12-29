//! Looks at the work of a chat between its answers: a command that has to succeed, or a
//! review by another assistant. The user has agreed to all rounds in the window that asks,
//! and nothing is begun while that window may not write.
use super::{BAD, connection};
use crate::{
    actions::{Round, Supervisor},
    chat::Chat,
    jobs::Brief,
    json::{Value, quote},
    model::Provider,
    stream::visible,
};
use std::path::Path;

/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "rounds";
/// The word that tells of the action `ask`.
pub const ASKS: &str = "asks";
/// Most bytes of a question to an assistant.
pub const PROMPT: usize = 90 * 1024;
/// Most bytes of a command, and of the end of its output.
const LINE: usize = 8 * 1024;
const TOLD: usize = 64 * 1024;

/// The end of a text, from a whole letter on.
fn tail(text: &str) -> &str {
    let mut from = text.len().saturating_sub(TOLD);
    while !text.is_char_boundary(from) {
        from += 1
    }
    &text[from..]
}
/// `source` is the chat that the request is about, if it has begun.
pub fn answer(
    work: &mut Supervisor,
    v: &Value<'_>,
    dir: &Path,
    source: Option<&Chat>,
) -> Result<String, String> {
    let job = || v["job"].number::<usize>().ok_or(BAD);
    let about = || -> Result<Chat, String> {
        let chat = Chat::at(connection(v["provider"].text())?, dir.into(), None)?;
        Ok(super::accounts::beside(chat, source))
    };
    let begun = match v["action"].text() {
        "run" => {
            let line = v["line"].text();
            // One line stands for one command, as in the window.
            if line.trim().is_empty() || line.len() > LINE || line.contains(['\0', '\n', '\r']) {
                return Err(BAD.into());
            }
            let chat = about()?;
            work.round_run(&chat, line)?
        }
        "review" => {
            let chat = about()?;
            let to = Provider::parse(v["to"].text())?;
            work.round_review(&chat, to, v["seen"].number())?
        }
        "ask" => {
            let mut chat = about()?;
            let to = Provider::parse(v["to"].text())?;
            let (prompt, knows) = (v["prompt"].text(), v["knows"].yes());
            if prompt.trim().is_empty() || prompt.len() > PROMPT || prompt.contains('\0') {
                return Err(BAD.into());
            }
            if let Some(s) = source.filter(|_| knows) {
                chat.id.clone_from(&s.id);
                (chat.model, chat.effort) = (s.model.clone(), s.effort.clone())
            }
            work.round_ask(&chat, to, prompt, knows)?
        }
        "end" => {
            let job = job()?;
            let Some(end) = work.outcome(job)? else {
                // Only a window that shows it line by line asks for it.
                if v["live"].yes() {
                    let output = visible(&work.printed(job)?);
                    let output = quote(tail(&output));
                    return Ok(format!(r#"{{"done":false,"output":{output}}}"#));
                }
                return Ok(r#"{"done":false}"#.into());
            };
            let rows = work.refresh().rows;
            let row = rows.iter().find(|(id, ..)| *id == job);
            let text = row.map(|(_, text, _)| visible(text)).ok_or(BAD)?;
            let output = visible(&end.output);
            return Ok(format!(
                r#"{{"done":true,"row":{},"output":{}}}"#,
                quote(&text),
                quote(tail(&output))
            ));
        }
        "stop" => {
            work.stop(job()?);
            return Ok("{}".into());
        }
        _ => return Err(BAD.into()),
    };
    Ok(match begun {
        Round::Begun(job, seal) => format!(r#"{{"job":{job},"seal":{seal}}}"#),
        Round::Same => r#"{"same":true}"#.into(),
    })
}
/// How a job ended, as the other computer tells it. None while it runs.
pub fn read(job: usize, v: &Value<'_>) -> Option<crate::actions::Outcome> {
    v["done"].yes().then(|| crate::actions::Outcome {
        brief: Brief::read(job, v["row"].text(), false),
        output: v["output"].text().into(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{jobs::State, json};

    fn ask(work: &mut Supervisor, words: &str) -> Result<String, String> {
        let v = json::parse(words.as_bytes()).unwrap();
        answer(work, &v, &std::env::temp_dir(), None)
    }
    #[test]
    fn a_command_is_run_there_and_its_end_is_read_here() {
        let mut work = Supervisor::default();
        let mut run = |line: &str| {
            let words = format!(r#"{{"action":"run","provider":"codex","line":"{line}"}}"#);
            let told = ask(&mut work, &words).unwrap();
            let v = json::parse(told.as_bytes()).unwrap();
            let job = v["job"].number::<usize>().unwrap();
            loop {
                let told = ask(&mut work, &format!(r#"{{"action":"end","job":{job}}}"#)).unwrap();
                let v = json::parse(told.as_bytes()).unwrap();
                if let Some(end) = read(job, &v) {
                    break end;
                }
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
        };
        let end = run("!echo merhaba");
        assert_eq!(end.brief.state, State::Done);
        assert!(end.output.contains("merhaba"));
        assert_eq!(run("false").brief.state, State::Failed);
    }
    #[test]
    fn what_is_not_one_command_is_refused() {
        let mut work = Supervisor::default();
        for words in [
            r#"{"action":"run","provider":"codex","line":""}"#,
            r#"{"action":"run","provider":"codex","line":"ls\nrm x"}"#,
            r#"{"action":"run","provider":"kimse","line":"ls"}"#,
            r#"{"action":"end","job":9}"#,
            r#"{"action":"ask","provider":"codex","to":"codex","prompt":" "}"#,
            r#"{"action":"ask","provider":"codex","to":"codex","prompt":"--api x"}"#,
            // It has not begun, so nothing can know it.
            r#"{"action":"ask","provider":"codex","to":"codex","prompt":"x","knows":true}"#,
            r#"{"action":"başka"}"#,
        ] {
            assert!(ask(&mut work, words).is_err(), "{words}")
        }
        assert_eq!(tail(&"ş".repeat(TOLD)).len(), TOLD);
    }
}
