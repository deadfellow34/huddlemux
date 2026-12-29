//! How much a chat of this computer keeps in mind, as a window elsewhere picks it. What was
//! picked is kept here, so the chat has it in every window that opens it, and in the terminal.
use super::{BAD, Chat, Slot, Value, quote};
#[cfg(any(unix, test))]
use super::{CONTEXT_WINDOW, WINDOW_CHOICES, requested_window};
use crate::{
    catalog::Catalog,
    connection::Connection,
    context_size::{self, Limits, Shelf, Size},
};

/// Exact sizes instead of the six of before, for Claude Code as well, and what each model can.
pub const FEATURE: &str = "context-size-v1";
/// The field of a message with the choice, and of a chat that is read with what it has.
pub const FIELD: &str = "context_size";
/// The number for the program, on its way to the process that keeps an answer.
#[cfg(any(unix, test))]
const EXACT: &str = "context_tokens";

/// What a message brings. None: the window has nothing to say about it.
pub(super) fn asked(v: &Value<'_>, c: Connection) -> Result<Option<Size>, String> {
    let word = &v[FIELD];
    if !word.exists() {
        return Ok(None);
    }
    let size = Size::parse(word.text()).filter(|_| c.subscription());
    size.map(Some).ok_or_else(|| BAD.to_owned())
}
impl Slot {
    /// The chat gets the size that was asked for, or the one that it was given before.
    pub(super) fn sized(&mut self, asked: Option<Size>, cat: &Catalog, old: Option<u64>) {
        if asked.is_some() {
            self.size = asked
        }
        self.keep_size();
        self.chat.requested_window = match self.size {
            Some(size) => Limits::of(cat, &self.chat, None).and_then(|l| l.program(size)),
            None => old.or_else(|| context_size::kept_for(cat, &self.chat)),
        }
    }
    /// A new chat gets its name only with its first answer.
    pub(super) fn keep_size(&mut self) {
        if let (Some(size), Some(id)) = (self.size, &self.chat.id) {
            // What cannot be kept still counts as long as this connection lasts.
            if Shelf::home()
                .keep(self.chat.connection, id, "", Some(size))
                .is_ok()
            {
                self.size = None
            }
        }
    }
    /// For a window that opens the chat.
    pub(super) fn tell_size(&self) -> String {
        let (Some(id), true) = (&self.chat.id, self.chat.connection.subscription()) else {
            return String::new();
        };
        let kept = || Shelf::home().of(self.chat.connection, id, "");
        let size = self.size.or_else(kept).unwrap_or_default();
        format!(r#","{FIELD}":{}"#, quote(&size.word()))
    }
}
/// What is known of a model, for the list of models.
pub(super) fn limits(cat: &Catalog, chat: &Chat, model: Option<&str>) -> String {
    let mut chat = chat.clone();
    if let Some(model) = model {
        chat.model = Some(model.to_owned())
    }
    let limits = Limits::of(cat, &chat, None);
    limits.map_or_else(String::new, |l| format!(r#","size":{}"#, l.encode()))
}
/// Between two processes of this computer. One of an older version knows only the six sizes.
#[cfg(any(unix, test))]
pub(super) fn wire(chat: &Chat) -> String {
    let null = || "null".to_owned();
    let exact = chat.requested_window;
    let six = |n: &u64| chat.connection == Connection::Codex && WINDOW_CHOICES.contains(n);
    let old = exact.filter(six).map_or_else(null, |n| n.to_string());
    let exact = exact.map_or_else(null, |n| n.to_string());
    format!(r#""{CONTEXT_WINDOW}":{old},"{EXACT}":{exact}"#)
}
#[cfg(any(unix, test))]
pub(super) fn restore(v: &Value<'_>, c: Connection) -> Result<Option<u64>, String> {
    if !v[EXACT].exists() {
        return requested_window(v, c);
    }
    let exact = context_size::exact(&v[EXACT], c);
    exact.map(Some).ok_or_else(|| BAD.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn asked_of(line: &str, c: Connection) -> Result<Option<Size>, String> {
        asked(&json::parse(line.as_bytes()).unwrap(), c)
    }
    #[test]
    fn a_size_from_elsewhere_is_checked() {
        let codex = |line: &str| asked_of(line, Connection::Codex);
        assert_eq!(codex("{}"), Ok(None));
        assert_eq!(codex(r#"{"context_size":null}"#), Ok(None));
        assert_eq!(codex(r#"{"context_size":"auto"}"#), Ok(Some(Size::Auto)));
        assert_eq!(
            asked_of(r#"{"context_size":"largest"}"#, Connection::Claude),
            Ok(Some(Size::Largest))
        );
        assert_eq!(
            codex(r#"{"context_size":"812345"}"#),
            Ok(Some(Size::Tokens(812_345)))
        );
        for bad in ["0", "999", "-1", "1e9", "100000001", "800k", "x;rm", ""] {
            let line = format!(r#"{{"context_size":{}}}"#, quote(bad));
            assert!(codex(&line).is_err(), "{bad}");
        }
        let agy = Connection::LocalAcp(crate::connection::Profile::Antigravity);
        assert!(asked_of(r#"{"context_size":"200000"}"#, agy).is_err());
    }
    #[test]
    fn an_exact_window_reaches_the_process_that_keeps_the_answer() {
        for (c, window) in [
            (Connection::Codex, Some(842_106)),
            (Connection::Codex, Some(128_000)),
            (Connection::Claude, Some(600_000)),
            (Connection::Claude, None),
        ] {
            let mut chat = Chat::at(c, "/".into(), None).unwrap();
            chat.requested_window = window;
            let line = format!("{{{}}}", wire(&chat));
            let v = json::parse(line.as_bytes()).unwrap();
            assert_eq!(restore(&v, c), Ok(window));
            // An older process refuses a field with a number that it does not know.
            let six = window.filter(|n| WINDOW_CHOICES.contains(n) && c == Connection::Codex);
            assert_eq!(requested_window(&v, c), Ok(six));
        }
        let v = json::parse(br#"{"context_tokens":12}"#).unwrap();
        assert!(restore(&v, Connection::Codex).is_err());
        // From an older process.
        let v = json::parse(br#"{"context_window":128000}"#).unwrap();
        assert_eq!(restore(&v, Connection::Codex), Ok(Some(128_000)));
    }
}
