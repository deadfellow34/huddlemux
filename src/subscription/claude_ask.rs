//! Permission requests of Claude Code: the card for each, and the user's answer
//! in the form the CLI expects for it.
use super::{Pipe, questions};
use crate::{
    json::{Value, quote},
    refusal::{self, Why, card},
    rules::Ruling,
    stream::{Answer, Ask, Question, Sink, ask::known, visible},
};
mod rules;

const DENIED: &str = "Huddlemux izin vermedi.";
const OPEN: &str = "Kullanıcı soruyu yanıtlamadı.";
/// A yes and a no get this alike. Whether to begin is said in the next message.
const PLANNED: &str =
    "Plan kullanıcıya ulaştı. Uygulamaya başlama. Kullanıcının bir sonraki mesajını bekle.";

/// The tools of Claude in Chrome.
const BROWSER: &str = "mcp__claude-in-chrome__";
/// The name of another server can begin like that one.
fn browser(tool: &str) -> bool {
    let name = tool.strip_prefix(BROWSER);
    name.is_some_and(|name| !name.is_empty() && !name.contains("__"))
}
/// The details of a card. A click in the browser is only a place on the page. What it does and
/// on which site stands in the words of Claude Code, so those come first.
fn detail(req: &Value<'_>) -> String {
    let input = req["input"].encode();
    let words = req["description"].text().trim();
    let more = input.strip_prefix('{').filter(|_| !words.is_empty());
    match more.filter(|_| browser(req["tool_name"].text())) {
        Some(more) => {
            let next = if more == "}" { "" } else { "," };
            format!(r#"{{"description":{}{next}{more}"#, quote(words))
        }
        None => input,
    }
}
/// The card for a control request, or why there is none.
fn read(event: &Value<'_>) -> Result<Ask, Why> {
    let req = &event["request"];
    let (tool, input) = (req["tool_name"].text(), &req["input"]);
    if req["subtype"].text() != "can_use_tool" {
        return Err(refusal::UNKNOWN);
    }
    if !matches!(input, Value::Object(_)) || event["request_id"].text().is_empty() {
        return Err(refusal::EMPTY);
    }
    let asked = match tool {
        "Bash" => input["command"].text().trim(),
        "Read" | "Edit" | "Write" | "MultiEdit" => input["file_path"].text(),
        "Grep" | "Glob" => input["pattern"].text(),
        "WebFetch" => input["url"].text(),
        "WebSearch" => input["query"].text(),
        "AskUserQuestion" => return asked(input),
        "ExitPlanMode" => {
            let ask = Ask::with_plan("Plan", input["plan"].text());
            return if ask.fits() {
                Ok(ask)
            } else {
                Err(refusal::PLAN)
            };
        }
        // Of any other tool only the name is known. It must read as it is, and not
        // like a request that Ortak knows.
        _ if !plain(tool) || tool.len() > 200 || known(tool) => {
            return Err(refusal::CLAUDE_TOOL);
        }
        _ => tool,
    };
    if asked.is_empty() {
        return Err(refusal::EMPTY);
    }
    Ok(Ask {
        session: rules::offer(req).map(|offer| offer.text),
        ..Ask::new(tool, &card(&detail(req))?)
    })
}
/// One line that reads exactly as it is.
fn plain(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains('\n') && visible(text) == text
}
fn asked(input: &Value<'_>) -> Result<Ask, Why> {
    let list = input["questions"].items();
    let read = |(i, q): (usize, &Value<'_>)| {
        let text = q["question"].text();
        // The answer goes back under the text of the question.
        let once = list[..i].iter().all(|o| o["question"].text() != text);
        (once && !text.trim().is_empty()).then_some(())?;
        Some(Question {
            many: q["multiSelect"].yes(),
            free: true,
            ..questions::read(&(i + 1).to_string(), q)?
        })
    };
    questions::ask(list.iter().enumerate().map(read).collect())
}

fn deny(why: &str, answer: &Answer) -> String {
    let text = match answer {
        Answer::DenyWith(note) => format!("{why} Kullanıcının notu: {note}"),
        _ => why.to_owned(),
    };
    format!(r#"{{"behavior":"deny","message":{}}}"#, quote(&text))
}
fn reply(event: &Value<'_>, ask: &Ask, answer: &Answer) -> String {
    let req = &event["request"];
    let input = &req["input"];
    match answer {
        _ if ask.plan => deny(PLANNED, answer),
        Answer::Choices(rows) => {
            let list = input["questions"].items().iter();
            let rows = list.zip(&ask.questions).zip(rows);
            let answers = rows.filter(|(_, row)| !row.is_empty());
            let answers = answers.map(|((asked, q), row)| {
                let row = row.iter().map(|s| questions::said(q, asked, s));
                let row = row.collect::<Vec<_>>().join(", ");
                format!("{}:{}", quote(asked["question"].text()), quote(&row))
            });
            format!(
                r#"{{"behavior":"allow","updatedInput":{{"questions":{},"answers":{{{}}}}}}}"#,
                input["questions"].encode(),
                answers.collect::<Vec<_>>().join(",")
            )
        }
        _ if !ask.permission() => deny(OPEN, answer),
        Answer::Allow => format!(
            r#"{{"behavior":"allow","updatedInput":{}}}"#,
            input.encode()
        ),
        Answer::Session => {
            let rules = rules::offer(req).map_or_else(String::new, |offer| offer.updates);
            format!(
                r#"{{"behavior":"allow","updatedInput":{},"updatedPermissions":[{rules}]}}"#,
                input.encode()
            )
        }
        _ => deny(DENIED, answer),
    }
}
/// Claude Code took the request back, or the turn is over. A sub-agent waits on for its
/// answer when that of the chat has ended.
fn over(event: &Value<'_>, line: &Value<'_>) -> bool {
    match line["type"].text() {
        "control_cancel_request" => line["request_id"].encode() == event["request_id"].encode(),
        "result" => event["request"]["agent_id"].text().is_empty(),
        _ => false,
    }
}

/// What came of a request.
pub(super) enum End {
    Answered,
    /// From now on edits need no permission in this session.
    Edits,
    /// The user could not answer it.
    Refused(Why),
}
/// Shows the card of a request, and says what comes of the answer to it.
fn card_of(pipe: &mut Pipe, out: &mut dyn Sink, event: &Value<'_>, mut ask: Ask) -> (String, End) {
    let input = &event["request"]["input"];
    let Some(answer) = pipe.judged(out, &mut ask, input, &|line| over(event, line)) else {
        let no = deny(refusal::RULE, &Answer::Deny);
        return (no, End::Refused(refusal::RULE));
    };
    let edits = || rules::offer(&event["request"]).is_some_and(|offer| offer.edits);
    let end = match answer == Answer::Session && edits() {
        true => End::Edits,
        false => End::Answered,
    };
    (reply(event, &ask, &answer), end)
}
/// What the user says to a request, as the line for Claude Code.
pub(super) fn answer(
    pipe: &mut Pipe,
    event: &Value<'_>,
    active: Option<&mut (dyn Sink + '_)>,
) -> (String, End) {
    let mut response = deny(DENIED, &Answer::Deny);
    let mut end = End::Answered;
    let request = &event["request"];
    let ruled = || pipe.ruling(request["tool_name"].text(), &request["input"]);
    let ruling = active.is_some().then(ruled).unwrap_or_default();
    match (read(event), active) {
        (Err(reason), _) => end = End::Refused(reason),
        (Ok(ask), Some(out)) if !ask.permission() && !out.questions() => {
            end = End::Refused(if ask.plan {
                refusal::PLAN
            } else {
                refusal::CLAUDE_QUESTION
            })
        }
        (Ok(_), Some(_)) if ruling == Ruling::Blocked => {
            response = deny(refusal::RULE, &Answer::Deny);
            end = End::Refused(refusal::RULE)
        }
        (Ok(ask), Some(out)) if ask.exceeds(out.room()) => end = End::Refused(refusal::LONG),
        (Ok(ask), Some(out)) => {
            let unsure = ruling == Ruling::Unsure;
            (response, end) = card_of(pipe, out, event, Ask { unsure, ..ask })
        }
        // A request of a sub-agent or of another session is turned down.
        (Ok(_), None) => {}
    }
    let line = format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":{},"response":{response}}}}}"#,
        event["request_id"].encode()
    );
    (line, end)
}
pub(super) fn control(
    pipe: &mut Pipe,
    event: &Value<'_>,
    active: Option<&mut (dyn Sink + '_)>,
) -> Result<End, String> {
    let (line, end) = answer(pipe, event, active);
    pipe.send(&line)?;
    Ok(end)
}

#[cfg(test)]
mod tests;
