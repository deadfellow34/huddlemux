//! Requests of the Codex app server: the card for each, and the user's answer in
//! the form Codex expects for it.
use super::{Pipe, questions};
use crate::{
    json::{Value, quote},
    refusal::{self, Why, card},
    rules::Ruling,
    stream::{Answer, Ask, Event, Question, Sink, visible},
};
use std::collections::HashSet;
mod access;
mod form;

const COMMAND: &str = "item/commandExecution/requestApproval";
const CHANGE: &str = "item/fileChange/requestApproval";
const ACCESS: &str = "item/permissions/requestApproval";
const QUESTION: &str = "item/tool/requestUserInput";
const FORM: &str = "mcpServer/elicitation/request";

/// What Codex allows without asking after `acceptForSession`: this very command,
/// change of these files or host, and no others.
const SAME_COMMAND: &str = "Bu sohbet kapanana kadar aynı klasörde aynı komut için izin istenmez.";
const SAME_FILES: &str =
    "Bu sohbet kapanana kadar bu dosyalardaki başka değişiklikler için izin istenmez.";
const SAME_HOST: &str =
    "Bu sohbet kapanana kadar aynı sunucuya aynı protokolle bağlanmak için izin istenmez.";

type Rows<'a> = Vec<(&'a str, String)>;

/// Rows as the JSON object that a card takes apart again.
fn object(rows: &[(&str, String)]) -> String {
    let rows = rows
        .iter()
        .map(|(key, value)| format!("{}:{value}", quote(key)));
    format!("{{{}}}", rows.collect::<Vec<_>>().join(","))
}
/// What a request says under a key that has no name here. A card shows it as it
/// is, because nobody knows what else a yes would then mean.
fn rest<'a>(v: &'a Value<'_>, known: &[&str]) -> Rows<'a> {
    let Value::Object(fields) = v else {
        return vec![];
    };
    let row = |(key, value): &'a (_, Value<'_>)| {
        let key = AsRef::<str>::as_ref(key);
        (value.exists() && !known.contains(&key)).then(|| (key, value.encode()))
    };
    fields.iter().filter_map(row).collect()
}
/// True when an object has no keys but these, each at most once. What else is in
/// it could go back to Codex without anybody having seen it.
fn only(v: &Value<'_>, keys: &[&str]) -> bool {
    let Value::Object(fields) = v else {
        return false;
    };
    let known = |(i, (key, _)): (usize, &(_, _))| {
        keys.contains(&AsRef::<str>::as_ref(key)) && fields[..i].iter().all(|(k, _)| k != key)
    };
    fields.iter().enumerate().all(known)
}

/// The card for a request, or why there is none. `patch` is the complete change
/// that the request refers to.
fn read(method: &str, params: &Value<'_>, patch: Option<&str>) -> Result<Ask, Why> {
    match method {
        COMMAND => command(params),
        CHANGE => change(params, patch),
        ACCESS => access::read(params),
        FORM if mcp_tool(params) => tool(params),
        FORM => form::read(params),
        // Its choices cannot be told from a question, and it names no arguments.
        QUESTION if mcp_tool(params) => Err(refusal::CODEX_TOOL),
        QUESTION => asked(params),
        _ => Err(refusal::UNKNOWN),
    }
}
/// Codex asks for permission to use an MCP tool in the shape of a form or of a
/// question.
pub(super) fn mcp_tool(params: &Value<'_>) -> bool {
    let question = |q: &Value<'_>| q["id"].text().starts_with("mcp_tool_call_approval");
    params["_meta"]["codex_approval_kind"].text() == "mcp_tool_call"
        || params["questions"].items().iter().any(question)
}
/// Codex wants to reach a host. Then it names no command.
fn network(params: &Value<'_>) -> bool {
    params["networkApprovalContext"].exists() && params["command"].text().is_empty()
}
/// Where Codex lists the answers it takes. That says nothing about what it asks for, and
/// it repeats the command.
const ANSWERS: &str = "availableDecisions";

fn without_answers(params: &Value<'_>) -> String {
    let Value::Object(fields) = params else {
        return params.encode();
    };
    let named = fields.iter().map(|(key, v)| (AsRef::<str>::as_ref(key), v));
    let said = named.filter(|(key, _)| *key != ANSWERS);
    object(&said.map(|(key, v)| (key, v.encode())).collect::<Vec<_>>())
}
fn command(params: &Value<'_>) -> Result<Ask, Why> {
    let (host, line) = (&params["networkApprovalContext"], &params["command"]);
    // A command in another shape would run without the card saying so.
    let told = matches!(line, Value::Null | Value::String(_));
    if !told || host.exists() && !only(host, &["host", "protocol"]) {
        return Err(refusal::UNKNOWN);
    }
    let kind = &params["kind"];
    let plain = !kind.exists() || kind.text() == "command";
    let (action, session) = if network(params) {
        let named = |key: &str| !host[key].text().trim().is_empty();
        if !named("host") || !named("protocol") {
            return Err(refusal::NETWORK);
        }
        ("Ağ erişimi", Some(SAME_HOST))
    } else if line.text().is_empty() {
        return Err(refusal::EMPTY);
    } else {
        // A yes to two things at once is for now only.
        ("Komut", (!host.exists()).then_some(SAME_COMMAND))
    };
    let offered = &params[ANSWERS];
    let can = |v: &Value<'_>| v.text() == "acceptForSession";
    // So is one to what is typed into a running program.
    let lasts = plain && (!offered.exists() || offered.items().iter().any(can));
    let session = session.filter(|_| lasts);
    Ok(Ask {
        session: session.map(str::to_owned),
        ..Ask::new(action, &card(&without_answers(params))?)
    })
}
fn change(params: &Value<'_>, patch: Option<&str>) -> Result<Ask, Why> {
    // Never accept an open-ended directory grant or a reason without a diff.
    if params["grantRoot"].exists() {
        return Err(refusal::DIRECTORY);
    }
    let patch = patch.ok_or(refusal::DIFF)?;
    // A part that Codex may add one day stands below the changes, and a yes to it
    // is for this once.
    let known = ["threadId", "turnId", "itemId", "startedAtMs", "reason"];
    let new = rest(params, &known);
    let text = match patch.strip_suffix(']') {
        _ if new.is_empty() => card(patch)?,
        Some(changes) => card(&format!("{changes},{}]", object(&new)))?,
        None => return Err(refusal::DIFF),
    };
    Ok(Ask {
        session: new.is_empty().then(|| SAME_FILES.into()),
        ..Ask::new("Dosya değişikliği", &text)
    })
}
fn asked(params: &Value<'_>) -> Result<Ask, Why> {
    let read = |q: &Value<'_>| {
        let question = questions::read(q["id"].text(), q)?;
        // The answer goes back under this name.
        (!question.id.is_empty()).then_some(())?;
        Some(Question {
            // Codex reads any words as an answer, also where it does not offer that itself.
            free: true,
            secret: q["isSecret"].yes(),
            ..question
        })
    };
    questions::ask(params["questions"].items().iter().map(read).collect())
}
/// What `tool` reads itself or leaves out because it only says who asks.
const TOOL: [&str; 8] = [
    "threadId",
    "turnId",
    "serverName",
    "environmentId",
    "mode",
    "message",
    "requestedSchema",
    "_meta",
];
/// Codex asks for permission to use an MCP tool with a form that has no fields.
fn tool(params: &Value<'_>) -> Result<Ask, Why> {
    let (meta, form) = (&params["_meta"], &params["requestedSchema"]);
    let (server, tool) = (params["serverName"].text(), meta["tool_name"].text());
    let named =
        |s: &str| !s.trim().is_empty() && s.len() <= 200 && !s.contains('\n') && visible(s) == s;
    let bare = params["mode"].text() == "form"
        && only(form, &["$schema", "type", "properties", "required"])
        && matches!(&form["properties"], Value::Object(fields) if fields.is_empty())
        && form["required"].items().is_empty();
    // Without its arguments nobody can tell what the call would do.
    if !bare || !named(server) || !named(tool) || !meta["tool_params"].exists() {
        return Err(refusal::CODEX_TOOL);
    }
    let mut rows = vec![
        ("Sunucu", quote(server)),
        ("Araç", quote(tool)),
        ("Girdi", meta["tool_params"].encode()),
        ("Mesaj", params["message"].encode()),
    ];
    // The computer that the server belongs to, when Codex uses more than one.
    if params["environmentId"].exists() {
        rows.push(("Ortam", params["environmentId"].encode()))
    }
    rows.extend(rest(params, &TOOL));
    let Value::Object(fields) = meta else {
        return Err(refusal::CODEX_TOOL);
    };
    // The rest only describes the tool. A key nobody knows here is shown as it is.
    rows.extend(fields.iter().filter_map(|(key, value)| match key.as_ref() {
        "codex_approval_kind" | "persist" | "tool_name" | "tool_params" => None,
        "tool_params_display" | "tool_description" | "source" => None,
        "connector_id" | "connector_description" => None,
        "tool_title" => Some(("Aracın adı", value.encode())),
        "connector_name" => Some(("Uygulama", value.encode())),
        key => Some((key, value.encode())),
    }));
    let persist = &meta["persist"];
    let kept = |v: &Value<'_>| v.text() == "session";
    Ok(Ask {
        session: (kept(persist) || persist.items().iter().any(kept)).then(|| {
            format!(
                "Bu sohbet kapanana kadar “{server}” sunucusunun “{tool}” aracı için, girdisi ne olursa olsun, izin istenmez."
            )
        }),
        ..Ask::new("MCP aracı", &card(&object(&rows))?)
    })
}

/// The answer to a request that never got a card.
fn refused(method: &str) -> &'static str {
    match method {
        COMMAND | CHANGE => r#""result":{"decision":"decline"}"#,
        ACCESS => r#""result":{"permissions":{},"scope":"turn"}"#,
        FORM => r#""result":{"action":"decline"}"#,
        _ => r#""error":{"code":-32601,"message":"Unsupported client request"}"#,
    }
}
/// The answer of the user, and why a part of it does not reach Codex.
fn result(method: &str, params: &Value<'_>, ask: &Ask, answer: &Answer) -> (String, Option<Why>) {
    let result = match (method, answer) {
        (COMMAND | CHANGE, Answer::Allow) => r#"{"decision":"accept"}"#.into(),
        (COMMAND | CHANGE, Answer::Session) => r#"{"decision":"acceptForSession"}"#.into(),
        (ACCESS, Answer::Allow) => {
            let asked = params["permissions"].encode();
            format!(r#"{{"permissions":{asked},"scope":"turn"}}"#)
        }
        (FORM, Answer::Allow) => r#"{"action":"accept","content":{}}"#.into(),
        (FORM, Answer::Session) => {
            r#"{"action":"accept","_meta":{"persist":"session"},"content":{}}"#.into()
        }
        (FORM, Answer::Choices(rows)) => match form::content(params, ask, rows) {
            Some(content) => format!(r#"{{"action":"accept","content":{content}}}"#),
            None => return (refused(method).into(), Some(refusal::FORM_RULE)),
        },
        (QUESTION, Answer::Choices(rows)) => answers(params, ask, rows),
        // The user saw the question and left it open.
        (QUESTION, _) => r#"{"answers":{}}"#.into(),
        _ => return (refused(method).into(), unsent(answer)),
    };
    (format!(r#""result":{result}"#), unsent(answer))
}
/// Codex has no place for words beside a no.
fn unsent(answer: &Answer) -> Option<Why> {
    matches!(answer, Answer::DenyWith(_)).then_some(refusal::UNSENT)
}
fn answers(params: &Value<'_>, ask: &Ask, rows: &[Vec<String>]) -> String {
    let asked = params["questions"].items().iter();
    let answers = asked
        .zip(&ask.questions)
        .zip(rows)
        .map(|((asked, q), row)| {
            let row = row.iter().map(|s| quote(questions::said(q, asked, s)));
            let row = row.collect::<Vec<_>>().join(",");
            format!(r#"{}:{{"answers":[{row}]}}"#, quote(asked["id"].text()))
        });
    let answers = answers.collect::<Vec<_>>().join(",");
    format!(r#"{{"answers":{{{answers}}}}}"#)
}
/// Codex took the request back, or the turn is over.
fn over(event: &Value<'_>, line: &Value<'_>) -> bool {
    let p = &line["params"];
    match line["method"].text() {
        "serverRequest/resolved" => {
            p["requestId"].exists() && p["requestId"].encode() == event["id"].encode()
        }
        "turn/completed" => p["threadId"].text() == event["params"]["threadId"].text(),
        _ => false,
    }
}

/// Whether a request belongs to the running turn, so that the user may answer it.
pub(super) fn ours(event: &Value<'_>, thread: &str, turn: &str, running: &HashSet<String>) -> bool {
    let p = &event["params"];
    let (item, method) = (p["itemId"].text(), event["method"].text());
    if turn.is_empty() || p["threadId"].text() != thread {
        return false;
    }
    if method == FORM {
        // An MCP server is not part of a turn, and Codex cannot always tell which.
        return p["turnId"].text() == turn || !p["turnId"].exists();
    }
    p["turnId"].text() == turn
        && !item.is_empty()
        // For a host Codex makes up an item that no command stands for.
        && (method != COMMAND || network(p) || running.contains(item))
}

/// Answers a request. Gives the reason when the user could not do it.
pub(super) fn control(
    pipe: &mut Pipe,
    event: &Value<'_>,
    active: Option<&mut (dyn Sink + '_)>,
    patch: Option<&str>,
) -> Result<Option<Why>, String> {
    let (method, params) = (event["method"].text(), &event["params"]);
    let mut body = refused(method).to_owned();
    let mut why = None;
    let command = method == COMMAND && active.is_some();
    let ruled = command.then(|| pipe.ruling("", params));
    match (read(method, params, patch), active) {
        (Err(reason), _) => why = Some(reason),
        (Ok(ask), Some(out)) if !ask.permission() && !out.questions() => {
            let form = method == FORM;
            why = Some(if form {
                refusal::FORM
            } else {
                refusal::CODEX_QUESTION
            })
        }
        (Ok(_), Some(_)) if ruled == Some(Ruling::Blocked) => why = Some(refusal::RULE),
        (Ok(ask), Some(out)) if ask.exceeds(out.room()) => why = Some(refusal::LONG),
        (Ok(ask), Some(out)) => {
            let unsure = ruled == Some(Ruling::Unsure);
            let mut ask = Ask { unsure, ..ask };
            let over = |line: &Value<'_>| over(event, line);
            let answer = match command {
                true => pipe.judged(out, &mut ask, params, &over),
                false => Some(pipe.ask(out, &ask, &over)),
            };
            if let Some(answer) = answer {
                let lost;
                (body, lost) = result(method, params, &ask, &answer);
                if let Some(lost) = lost {
                    out.event(Event::Notice(lost.into()))
                }
            } else {
                why = Some(refusal::RULE)
            }
        }
        // A request of another turn or chat is turned down without a word.
        (Ok(_), None) => {}
    }
    pipe.send(&format!(r#"{{"id":{},{body}}}"#, event["id"].encode()))?;
    Ok(why)
}

#[cfg(test)]
mod tests;
