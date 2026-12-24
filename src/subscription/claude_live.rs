//! Another model or effort for a Claude Code process that already runs.
use super::Backend;
use crate::{
    catalog::parts,
    chat::Chat,
    json::{self, Value, quote},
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

impl Backend {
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
