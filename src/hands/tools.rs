//! The tools as Claude Code sees them. All words here are for the assistant, not for the user.
use super::{By, Choice, SERVER};
use crate::json::{Value, quote};

pub(super) const START: &str = "start_agent";
pub(super) const WAIT: &str = "wait_agents";
pub(super) const TELL: &str = "message_agent";
pub(super) const STOP: &str = "stop_agent";
const ALL: [&str; 4] = [START, WAIT, TELL, STOP];

/// The name that a tool has in Claude Code.
fn full(tool: &str) -> String {
    format!("mcp__{SERVER}__{tool}")
}
/// All of them, for a rule that lets them pass: what a sub-agent does is asked about by itself.
pub(crate) fn names() -> Vec<String> {
    ALL.map(full).to_vec()
}
/// Which of the tools this is, by the name that it has in Claude Code.
pub(crate) fn own(name: &str) -> Option<&'static str> {
    let tool = name.strip_prefix("mcp__")?.strip_prefix(SERVER)?;
    let tool = tool.strip_prefix("__")?;
    ALL.into_iter().find(|own| *own == tool)
}
/// What the user reads on such a step.
pub(crate) fn title(name: &str) -> Option<&'static str> {
    own(name).map(|tool| match tool {
        START => "Codex alt ajanı",
        WAIT => "Alt ajan takibi",
        TELL => "Alt ajana mesaj",
        _ => "Alt ajanı durdurma",
    })
}

/// What the user reads of a call: beside its name, and when the step is opened. None for a
/// tool of somebody else.
pub(crate) fn asked(name: &str, input: &Value<'_>) -> Option<(String, String)> {
    let tool = own(name)?;
    let agent = || match input["agent"].number::<u32>() {
        Some(n) => format!("Alt ajan {n}"),
        None => String::new(),
    };
    let (short, long) = match tool {
        START => {
            let more = ["folder", "model", "effort"].map(|key| input[key].text());
            let more = more.into_iter().filter(|word| !word.is_empty());
            let more: Vec<_> = more.collect();
            let task = [input["task"].text(), &more.join(" · ")].join("\n\n");
            (input["title"].text().to_owned(), task)
        }
        WAIT => {
            let some = input["agents"].items().iter();
            let some: Vec<_> = some.filter_map(|n| n.number::<u32>()).collect();
            let some: Vec<_> = some.iter().map(u32::to_string).collect();
            (some.join(", "), String::new())
        }
        _ => (agent(), input["text"].text().to_owned()),
    };
    let short: String = crate::agents::public(&short).chars().take(80).collect();
    Some((short, long.trim().to_owned()))
}

/// What the assistant is told beside its own instructions.
pub(super) fn guide(choice: &Choice) -> String {
    let who = match choice.by {
        By::Codex => {
            "The user has chosen Codex for all sub-agents of this chat. You lead: split the work, hand the parts to Codex and check the results. Your own Agent tool is switched off."
        }
        _ => {
            "Beside your own sub-agents you can start sub-agents of Codex, another coding assistant with its own model and quota. Use them when the user asks for Codex, or when a second assistant helps."
        }
    };
    format!(
        "{who} Start every independent part with {START}, all in one step, then call {WAIT}. A sub-agent of Codex sees nothing of this chat, so its task has to say everything: the goal, the files, what must not change and what to report. Parts that change files at the same time must not touch the same files; if they would, make a Git worktree for each and pass its path as `folder`. Read the changes yourself before you tell the user that the work is done. Small things you do yourself."
    )
}
/// Loaded with the first message, so that they need not be searched for.
const LOADED: &str = r#""_meta":{"anthropic/alwaysLoad":true}"#;

pub(super) fn list(choice: &Choice) -> String {
    let text = |words: &str| format!(r#"{{"type":"string","description":{}}}"#, quote(words));
    let agent = r#"{"type":"integer","description":"The number that start_agent returned."}"#;
    let tool = |name: &str, words: &str, fields: &str, needed: &str| {
        format!(
            r#"{{"name":"{name}","description":{},"inputSchema":{{"type":"object","properties":{{{fields}}},"required":[{needed}],"additionalProperties":false}},{LOADED}}}"#,
            quote(words)
        )
    };
    let begins = [
        format!(
            r#""title":{}"#,
            text("Three to six words for the user's list, in the user's language.")
        ),
        format!(
            r#""task":{}"#,
            text("The complete task. The sub-agent knows nothing else.")
        ),
        format!(
            r#""folder":{}"#,
            text(
                "Absolute path to work in: the project or one of its Git worktrees. Default: the project."
            )
        ),
        format!(
            r#""model":{}"#,
            text("Only when the user has asked for a certain Codex model.")
        ),
        format!(
            r#""effort":{}"#,
            text("Only when the user has asked for it: low, medium, high or xhigh.")
        ),
    ]
    .join(",");
    let tools = [
        tool(
            START,
            &format!(
                "Starts a sub-agent of Codex and returns its number at once. {}",
                guide(choice)
            ),
            &begins,
            r#""title","task""#,
        ),
        tool(
            WAIT,
            "Waits for sub-agents and returns what they report. Without `agents` it waits for all. It can come back early when they take long; then call it again.",
            r#""agents":{"type":"array","items":{"type":"integer"},"description":"Their numbers. Default: all that still work or have not reported yet."},"any":{"type":"boolean","description":"Come back as soon as one of them is done."}"#,
            "",
        ),
        tool(
            TELL,
            "Writes to a sub-agent. One that works takes it into its work, one that is done goes on with it and knows everything it did before.",
            &format!(r#""agent":{agent},"text":{}"#, text("The message.")),
            r#""agent","text""#,
        ),
        tool(
            STOP,
            "Stops a sub-agent. What it has changed stays.",
            &format!(r#""agent":{agent}"#),
            r#""agent""#,
        ),
    ];
    format!(r#"{{"tools":[{}]}}"#, tools.join(","))
}
pub(super) fn hello(request: &Value<'_>, choice: &Choice) -> String {
    let version = request["params"]["protocolVersion"].text();
    let version = if version.is_empty() {
        "2025-06-18"
    } else {
        version
    };
    format!(
        r#"{{"protocolVersion":{},"capabilities":{{"tools":{{}}}},"serverInfo":{{"name":"{SERVER}","version":"{}"}},"instructions":{}}}"#,
        quote(version),
        env!("CARGO_PKG_VERSION"),
        quote(&guide(choice))
    )
}
/// The result of a call.
pub(super) fn result(said: &Result<String, String>) -> String {
    let (text, bad) = match said {
        Ok(text) => (text, false),
        Err(why) => (why, true),
    };
    format!(
        r#"{{"content":[{{"type":"text","text":{}}}],"isError":{bad}}}"#,
        quote(text)
    )
}
