//! Texts in plain quotes that go over several lines, in the languages that
//! allow it. A quote that closes a text looks the same as one that opens it,
//! and a piece of code can begin between them. So the code around it decides.
use super::Grammar;

pub(super) fn allowed(grammar: &Grammar) -> bool {
    let first = grammar.names.split(' ').next();
    matches!(first, Some("rust" | "php"))
}
/// Whether something has to follow after this code, so that a quote opens it.
pub(super) fn waits(code: &str) -> bool {
    let code = code.trim_end();
    let sign = [
        '=', '(', '[', '{', ',', ':', '>', '+', '&', '|', '!', '?', '.',
    ];
    code.ends_with(sign) || code.ends_with("return")
}
/// Whether this can only stand behind a text.
pub(super) fn follows(code: &str) -> bool {
    code.starts_with([';', ',', ')', ']', '}', '.'])
}
/// The length of a text that does not end on its line, behind its first quote.
pub(super) fn text(grammar: &Grammar, before: &str, body: &str) -> Option<usize> {
    if !allowed(grammar) || !waits(before) || follows(body) {
        return None;
    }
    let mut skip = false;
    let end = body.char_indices().find(|&(_, c)| {
        let ends = c == '"' && !skip;
        skip = c == '\\' && !skip;
        ends
    });
    Some(end.map_or(body.len(), |(i, _)| i + 1))
}
/// The same for a text like r#"..."#, in which other quotes say nothing.
pub(super) fn raw(grammar: &Grammar, before: &str, body: &str) -> Option<usize> {
    let code = before.trim_end_matches('#');
    let code = code.strip_suffix('r').filter(|_| allowed(grammar))?;
    let code = code.strip_suffix('b').unwrap_or(code);
    if code.ends_with(super::part_of_word) {
        return None;
    }
    let count = before.len() - before.trim_end_matches('#').len();
    let close = format!("\"{}", "#".repeat(count));
    Some(body.find(&close).map_or(body.len(), |i| i + close.len()))
}
