//! How much of its context a chat of Claude Code uses, as its log tells it.
use crate::{
    json::Value,
    model::{Provider, Tokens},
};

/// What holds after one more line of the log.
pub(super) fn after(line: &Value<'_>, before: Option<u64>) -> Option<u64> {
    if line["isSidechain"].yes() {
        return before;
    }
    match line["type"].text() {
        // A summary has taken the place of what stood before it.
        "system" if line["subtype"].text() == "compact_boundary" => {
            line["compactMetadata"]["postTokens"]
                .number()
                .filter(|n| *n > 0)
        }
        // What Claude Code says itself, for example about an error, has no tokens.
        "assistant" => Tokens::read(&line["message"]["usage"], Provider::Claude)
            .map(|t| t.input)
            .filter(|n| *n > 0)
            .or(before),
        _ => before,
    }
}
