//! Another model or effort for a Claude Code process that already runs.
use super::Backend;
use crate::{
    catalog::{join, newest, parts},
    chat::Chat,
    json::{self, Value, quote},
    model::Provider,
    stream::Sink,
};

type Pick<'a> = Option<&'a str>;

/// The level, and whether ultracode is on.
fn split(pick: Pick<'_>) -> (Pick<'_>, bool) {
    pick.map_or((None, false), parts)
}

/// The settings that lead from one effort to another. None when only a new process
/// can do it: there is no way back to a level that nobody named.
fn settings(now: Pick<'_>, next: Pick<'_>) -> Option<String> {
    let ((old, was), (level, ultra)) = (split(now), split(next));
    if old.is_some() && level.is_none() {
        return None;
    }
    let mut words = vec![];
    if let Some(level) = level {
        words.push(format!(r#""effortLevel":{}"#, quote(level)))
    }
    if was != ultra || ultra && level.is_some() {
        // The setting could also come from the start of the process, so it is not
        // enough to take it back. Another level alone turns ultracode off.
        words.push(format!(r#""ultracode":{ultra}"#))
    }
    Some(format!("{{{}}}", words.join(",")))
}
/// Whether the next message really uses it. A setting that Claude Code does not know
/// is accepted and left out.
fn applied(reply: &Value<'_>, next: Pick<'_>) -> bool {
    let now = &reply["response"]["response"]["applied"];
    let on = now["ultracode"].yes();
    match split(next) {
        (Some(level), ultra) => now["effort"].text() == level && on == ultra,
        (None, true) => on,
        (None, false) => now["ultracode"].exists() && !on,
    }
}
/// Whether another model or effort needs no new process.
pub(super) fn fits(now: (Pick<'_>, Pick<'_>), chat: &Chat) -> bool {
    let (model, effort) = (chat.model.as_deref(), chat.effort.as_deref());
    let model = now.0 == model || model.is_some();
    let effort = now.1 == effort || settings(now.1, effort).is_some();
    !chat.background && model && effort
}
/// A message that Claude Code does not answer but takes as a setting, and its value.
fn typed(text: &str) -> Option<(&str, &str)> {
    let mut words = text.split_whitespace();
    let (word, value) = (words.next()?, words.next()?);
    let alone = words.next().is_none();
    (alone && matches!(word, "/model" | "/effort")).then_some((word, value))
}
/// The model or the effort that such a message has led to, as a picker names it. `now` is
/// what the next message really uses.
fn chosen((word, value): (&str, &str), now: &Value<'_>) -> (Option<String>, Option<String>) {
    let named = |name: &str| (!name.is_empty()).then(|| name.to_owned());
    let auto = || named("auto");
    let (model, level) = (now["model"].text(), named(now["effort"].text()));
    match (word, value) {
        ("/model", "default") => (auto(), None),
        // The name of a family stays, because it always means its newest model.
        ("/model", _) if newest(value) && model.contains(value) => (named(value), None),
        ("/model", _) => (named(model), None),
        (_, "auto") => (None, auto()),
        _ => (None, join(level.as_deref(), now["ultracode"].yes())),
    }
}

impl Backend {
    /// Claude Code does a typed "/model" or "/effort" by itself. The chat takes that over.
    /// Otherwise its picker would name another model than the one that answers, and to pick
    /// the old one again would do nothing.
    pub(crate) fn takes_typed(
        &mut self,
        text: &str,
        chat: &mut Chat,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        let live = self.provider == Provider::Claude && !chat.background;
        let Some(typed) = typed(text).filter(|_| live) else {
            return Ok(());
        };
        let line = self.pipe.control(super::claude_mode::SETTINGS, out)?;
        let line = line.unwrap_or_default();
        // A version that does not tell leaves everything as it was.
        let Some(v) = json::parse(&line) else {
            return Ok(());
        };
        let (model, effort) = chosen(typed, &v["response"]["response"]["applied"]);
        let old = chat.model.as_deref().unwrap_or("auto");
        // The same model keeps what is known of its context.
        chat.select(model.filter(|m| m != old), effort)?;
        (self.model, self.effort) = (chat.model.clone(), chat.effort.clone());
        Ok(())
    }
    /// Asks for something that Claude Code only has to accept.
    fn claude_takes(&mut self, request: &str, out: &mut dyn Sink) -> Result<bool, String> {
        let line = self.pipe.control(request, out)?.unwrap_or_default();
        Ok(json::parse(&line).is_some_and(|v| v["response"]["subtype"].text() == "success"))
    }
    /// Takes over the model and the effort of the chat. False when a new process has
    /// to do it.
    pub(super) fn claude_adapts(
        &mut self,
        chat: &Chat,
        out: &mut dyn Sink,
    ) -> Result<bool, String> {
        if !fits((self.model.as_deref(), self.effort.as_deref()), chat) {
            return Ok(false);
        }
        // The levels depend on the model, so that comes first.
        if let Some(model) = chat.model.as_ref().filter(|_| chat.model != self.model) {
            let request = format!(r#"{{"subtype":"set_model","model":{}}}"#, quote(model));
            if !self.claude_takes(&request, out)? {
                return Ok(false);
            }
            self.model = Some(model.clone())
        }
        if chat.effort == self.effort {
            return Ok(true);
        }
        let next = chat.effort.as_deref();
        let Some(settings) = settings(self.effort.as_deref(), next) else {
            return Ok(false);
        };
        let request = format!(r#"{{"subtype":"apply_flag_settings","settings":{settings}}}"#);
        if !self.claude_takes(&request, out)? {
            return Ok(false);
        }
        let line = self.pipe.control(super::claude_mode::SETTINGS, out)?;
        let line = line.unwrap_or_default();
        if !json::parse(&line).is_some_and(|v| applied(&v, next)) {
            return Ok(false);
        }
        self.effort = chat.effort.clone();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::ULTRACODE, connection::Connection};

    #[test]
    fn an_effort_changes_live_unless_it_goes_back_to_the_default() {
        let both = r#"{"effortLevel":"high","ultracode":true}"#;
        for (now, next, sent) in [
            (None, Some("high"), Some(r#"{"effortLevel":"high"}"#)),
            (Some("low"), Some("max"), Some(r#"{"effortLevel":"max"}"#)),
            (None, Some(ULTRACODE), Some(r#"{"ultracode":true}"#)),
            (Some(ULTRACODE), None, Some(r#"{"ultracode":false}"#)),
            (
                Some(ULTRACODE),
                Some("high"),
                Some(r#"{"effortLevel":"high","ultracode":false}"#),
            ),
            (Some("high"), Some("high+ultracode"), Some(both)),
            (Some(ULTRACODE), Some("high+ultracode"), Some(both)),
            // Claude Code turns ultracode off with a new level, unless it is told.
            (Some("low+ultracode"), Some("high+ultracode"), Some(both)),
            (
                Some("low+ultracode"),
                Some("high"),
                Some(r#"{"effortLevel":"high","ultracode":false}"#),
            ),
            (Some("high"), None, None),
            (Some("high"), Some(ULTRACODE), None),
            (Some("high+ultracode"), Some(ULTRACODE), None),
        ] {
            assert_eq!(settings(now, next).as_deref(), sent, "{now:?} {next:?}");
        }
    }

    #[test]
    fn a_change_counts_when_claude_code_says_it_uses_it() {
        let says = |applied: &str, next: Pick<'_>| {
            let line = format!(r#"{{"response":{{"response":{{"applied":{applied}}}}}}}"#);
            super::applied(&json::parse(line.as_bytes()).unwrap(), next)
        };
        let both = r#"{"effort":"high","ultracode":true}"#;
        assert!(says(both, Some(ULTRACODE)) && !says(both, Some("high")));
        assert!(says(both, Some("high+ultracode")) && !says(both, Some("low+ultracode")));
        let level = r#"{"effort":"high","ultracode":false}"#;
        assert!(says(level, Some("high")) && says(level, None));
        assert!(!says(level, Some("max")) && !says(level, Some(ULTRACODE)));
        assert!(!says(level, Some("high+ultracode")));
        assert!(says(r#"{"effort":"high"}"#, Some("high")));
        // A version that does not tell gets a new process.
        for next in [None, Some("high"), Some(ULTRACODE)] {
            assert!(!says("null", next), "{next:?}");
        }
    }

    #[test]
    fn what_was_typed_is_named_as_the_picker_names_it() {
        let now = |applied: &str, text: &str| {
            let v = json::parse(applied.as_bytes()).unwrap();
            chosen(typed(text).unwrap(), &v)
        };
        let some = |s: &str| Some(s.to_owned());
        let sonnet = r#"{"model":"claude-sonnet-5-6","effort":"high","ultracode":true}"#;
        for (text, model, effort) in [
            ("/model sonnet", some("sonnet"), None),
            (
                " /model  claude-sonnet-5-6 ",
                some("claude-sonnet-5-6"),
                None,
            ),
            // Refused: the one that answers counts.
            ("/model opus", some("claude-sonnet-5-6"), None),
            ("/model default", some("auto"), None),
            ("/effort high", None, some("high+ultracode")),
            ("/effort auto", None, some("auto")),
        ] {
            assert_eq!(now(sonnet, text), (model, effort), "{text}");
        }
        // Nothing is known, so nothing changes.
        assert_eq!(now("{}", "/model opus"), (None, None));
        assert_eq!(now("{}", "/effort low"), (None, None));
        for text in [
            "/model",
            "/models opus",
            "/model a b",
            "Yaz: /model opus",
            "",
        ] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn a_model_can_be_changed_but_not_forgotten() {
        let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        let now = (Some("opus"), Some("high"));
        assert!(!fits(now, &chat));
        (chat.model, chat.effort) = (Some("sonnet".into()), Some("low".into()));
        assert!(fits(now, &chat) && fits((None, None), &chat));
        chat.effort = None;
        assert!(!fits(now, &chat) && fits((Some("opus"), None), &chat));
        chat.background = true;
        assert!(!fits((Some("opus"), None), &chat));
    }
}
