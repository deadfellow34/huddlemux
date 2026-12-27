//! What was said and done in a chat, for a window on another computer that asks for it.
//! It goes only over the SSH connection of the user, who can read all of it here as well.
//! Activity lines and the disk have no way to it, and a device with the code of a share gets
//! the names of the steps, never what is in them.
use crate::{
    agents::public,
    archive::story::{Entry, Part},
    json::{Value, quote},
    model::clean,
    stream::{Tool, change, detail},
};

mod running;
pub use crate::stream::change::COUNT;
pub(in crate::remote) use running::Kept;

/// What the hello of a host names that takes `steps` with "read", "follow", "aide", "poll" and
/// "watch".
pub const FEATURE: &str = "story";

/// Rows of a plan.
const ROWS: usize = 64;

/// How much of a step the window wants to see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::remote) enum Steps {
    /// What the list of a running turn tells: no arguments and no output.
    Names,
    /// Also the command, what came back and what was changed, for whoever opens a step.
    Short,
    /// The same as long as the window of this computer has it.
    Full,
}
impl Steps {
    /// None from a window that does not ask, as all did until 0.12.0.
    pub(in crate::remote) fn asked(v: &Value<'_>) -> Option<Self> {
        match v["steps"].text() {
            "names" => Some(Self::Names),
            "short" => Some(Self::Short),
            "full" => Some(Self::Full),
            _ => None,
        }
    }
    /// The same word, for a question to a terminal of this computer.
    pub(in crate::remote) fn word(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Short => "short",
            Self::Full => "full",
        }
    }
    /// The most that is sent of an output and of a change. A command is never longer than
    /// 4 KiB. None: nothing of them.
    fn room(self) -> Option<(usize, usize)> {
        match self {
            Self::Names => None,
            Self::Short => Some((4 * 1024, 16 * 1024)),
            Self::Full => Some((8 * 1024, 64 * 1024)),
        }
    }
}

/// What still fits into an answer.
pub(in crate::remote) struct Room {
    rows: usize,
    bytes: usize,
    first: bool,
}
impl Room {
    /// Without the steps not more than a page of old messages has.
    pub(in crate::remote) fn of(steps: Option<Steps>) -> Self {
        let (rows, kib) = steps.map_or((100, 256), |_| (400, 512));
        Self {
            rows,
            bytes: kib * 1024,
            first: true,
        }
    }
    /// Whether one of this size goes along. The first one does, for one alone is never too
    /// long for a frame.
    pub(in crate::remote) fn takes(&mut self, size: usize) -> bool {
        let fits = self.rows > 0 && size <= self.bytes;
        let first = std::mem::take(&mut self.first);
        self.rows = self.rows.saturating_sub(1);
        self.bytes = if fits { self.bytes - size } else { 0 };
        fits || first
    }
}

/// An entry as the window gets it. Only one that asks for steps hears of the pictures and
/// of the place at which the chat can be cut.
pub(in crate::remote) fn encode(entry: &Entry, steps: Option<Steps>) -> String {
    let (name, body) = body(&entry.part, steps.and_then(Steps::room));
    let at = entry.at.map_or("null".into(), |at| at.to_string());
    let mut more = String::new();
    if steps.is_some() && entry.pictures > 0 {
        more.push_str(&format!(r#","pictures":{}"#, entry.pictures))
    }
    if let Some(mark) = entry.mark.as_ref().filter(|_| steps.is_some()) {
        more.push_str(&format!(r#","mark":{}"#, quote(mark)))
    }
    format!(
        r#"{{"user":{},"at":{at},"{name}":{body}{more}}}"#,
        entry.user
    )
}
/// What it is, and what stands in it.
fn body(part: &Part, room: Option<(usize, usize)>) -> (&'static str, String) {
    match part {
        Part::Text(text) => ("text", quote(text)),
        Part::Stopped => ("stopped", "true".into()),
        Part::Remark(text) => ("remark", quote(text)),
        Part::Thought(text) => ("thought", quote(text)),
        Part::Plan(rows) => {
            let row = |row: &String| match room {
                Some(_) => quote(&clean(detail::head(row, 4096))),
                None => quote(&public(row)),
            };
            let rows: Vec<_> = rows.iter().take(ROWS).map(row).collect();
            ("plan", format!("[{}]", rows.join(",")))
        }
        Part::Step(tool) => ("step", step(tool, room)),
    }
}
fn number<T: ToString>(n: Option<T>) -> String {
    n.map_or("null".into(), |n| n.to_string())
}
/// Of a step goes what the list of a running turn tells, and with `room` also what was asked
/// and what came back. A text that is empty is left out.
fn step(tool: &Tool, room: Option<(usize, usize)>) -> String {
    let exit = tool.exit;
    let exit = exit.filter(|_| room.is_some() || tool.kind == "commandExecution");
    let mut out = format!(
        r#"{{"id":{},"kind":{},"detail":{},"status":{},"duration":{},"exit":{}"#,
        quote(&tool.id),
        quote(&public(&tool.kind)),
        // This goes on to a phone as well. The command itself has a place of its own.
        quote(&public(&tool.detail)),
        quote(&public(&tool.status)),
        number(tool.duration),
        number(exit),
    );
    if let Some((output, most)) = room {
        for (name, text) in [
            // Of a command the start counts, and of an output the end.
            ("input", detail::input(&tool.input)),
            ("output", ending(&tool.output, output)),
            ("reason", detail::input(&tool.reason)),
            ("patch", change::fit(&tool.patch, most)),
        ] {
            if !text.is_empty() {
                out.push_str(&format!(r#","{name}":{}"#, quote(&text)))
            }
        }
    }
    out.push('}');
    out
}
fn ending(text: &str, most: usize) -> String {
    let text = detail::output(text);
    match text.len() <= most {
        true => text,
        false => detail::end(&text, most),
    }
}
#[cfg(test)]
mod tests;
