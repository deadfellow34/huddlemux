//! What a sub-agent runs with. Claude Code and Codex say it only when it was chosen for that
//! sub-agent. Without a choice it gets the settings that its chat has at that time, so these
//! stand in its row until somebody tells more.
use super::{Agent, Roster, public};
use crate::{catalog, json::Value};

/// Kinds of Claude Code without a model of their own. Another one can have been written with
/// one, and then its log tells.
const PLAIN: [&str; 6] = ["", "Ajan", "general-purpose", "fork", "claude", "Plan"];

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Lead {
    model: String,
    effort: String,
}
impl Lead {
    fn of(model: &str, effort: &str) -> Self {
        // "claude-opus-5-6[1m]" is the same model with another window.
        let model = model.split('[').next().unwrap_or_default();
        let (level, _) = catalog::parts(effort);
        Self {
            model: public(if model == "auto" { "" } else { model }),
            effort: public(level.unwrap_or_default()),
        }
    }
}
impl Agent {
    /// Its model was told by itself or by its program, and not only wished for or taken over.
    pub(crate) fn sure(&self) -> bool {
        !self.model.is_empty() && !self.model_requested && !self.assumed.0
    }
    pub(super) fn follows(&mut self, lead: &Lead, any: bool) {
        // The role of one from a workflow is the name of its phase.
        let plain = !self.flow.is_empty() || PLAIN.contains(&self.role.as_str());
        if self.model.is_empty() && (any || plain) {
            self.model.clone_from(&lead.model);
            self.assumed.0 = true
        }
        if self.effort.is_empty() {
            self.effort.clone_from(&lead.effort);
            self.assumed.1 = true
        }
    }
}
impl Roster {
    /// The settings of the chat, for those that begin from now on. A running one of which
    /// nothing is known gets them too. True when a row has changed.
    pub(crate) fn led(&mut self, model: &str, effort: &str) -> bool {
        let lead = Lead::of(model, effort);
        if self.lead == lead {
            return false;
        }
        self.lead = lead;
        let live: Vec<_> = (0..self.rows.len())
            .filter(|&i| self.rows[i].status.live())
            .collect();
        live.into_iter().fold(false, |new, i| self.follow(i) | new)
    }
    /// The effort of the chat was not known until now.
    pub(crate) fn effort(&mut self, effort: &str) -> bool {
        let model = self.lead.model.clone();
        self.led(&model, effort)
    }
    /// The one in this place takes over what nobody has said about it. A sub-agent of a
    /// sub-agent takes it from that one.
    pub(super) fn follow(&mut self, i: usize) -> bool {
        let above = self.rows[i].parent;
        let above = self.rows.iter().find(|a| Some(a.number) == above);
        let lead = match above.filter(|a| !a.model.is_empty() && !a.effort.is_empty()) {
            Some(a) => Lead {
                model: a.model.clone(),
                effort: a.effort.clone(),
            },
            None => self.lead.clone(),
        };
        self.changes(i, |a| a.follows(&lead, false))
    }
    /// No log tells the model of this one, so it is most likely the one of the chat.
    pub(crate) fn unnamed(&mut self, id: &str) -> bool {
        let lead = self.lead.clone();
        let row = self.rows.iter().position(|a| a.id == id);
        row.is_some_and(|i| self.changes(i, |a| a.follows(&lead, true)))
    }
    /// What the log of one says about its model and its effort.
    pub(crate) fn told(&mut self, id: &str, v: &Value<'_>) -> bool {
        let row = self.rows.iter().position(|a| a.id == id);
        row.is_some_and(|i| self.changes(i, |a| a.settings(v)))
    }
    /// A sub-agent of Claude Code says something, and that names its model.
    pub(crate) fn spoke(&mut self, v: &Value<'_>) -> bool {
        let by = v["parent_tool_use_id"].text();
        let message = &v["message"];
        // What Claude Code says in its place has no real model.
        if v["type"].text() != "assistant"
            || by.is_empty()
            || message["model"].text().starts_with('<')
        {
            return false;
        }
        let row = self.find(by);
        row.is_some_and(|i| self.changes(i, |a| a.settings(message)))
    }
    fn changes(&mut self, i: usize, change: impl FnOnce(&mut Agent)) -> bool {
        let a = &mut self.rows[i];
        let shown = |a: &Agent| {
            let wished = (a.model_requested, a.effort_requested);
            (a.model.clone(), a.effort.clone(), wished)
        };
        let before = shown(a);
        change(a);
        shown(a) != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    const BEGINS: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"u1","name":"Agent","input":{"description":"Testleri yaz"MORE}}]}}"#;
    const STARTED: &str = r#"{"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"u1","task_type":"local_agent"}"#;

    fn claude(r: &mut Roster, line: &str) {
        r.claude(&parse(line.as_bytes()).unwrap())
    }
    fn begun(more: &str) -> Roster {
        let mut r = Roster::default();
        r.led("claude-opus-5-6[1m]", "xhigh+ultracode");
        claude(&mut r, &BEGINS.replace("MORE", more));
        claude(&mut r, STARTED);
        r
    }
    fn uses(r: &Roster) -> (&str, &str) {
        (&r.rows[0].model, &r.rows[0].effort)
    }

    #[test]
    fn without_a_choice_it_runs_with_what_the_chat_has_when_it_begins() {
        let mut r = begun("");
        assert_eq!(uses(&r), ("claude-opus-5-6", "xhigh"));
        assert!(!r.rows[0].sure() && !r.rows[0].model_requested);
        // Another choice for the chat is for those that come later.
        assert!(!r.led("claude-haiku-5-5", "low"));
        assert_eq!(uses(&r), ("claude-opus-5-6", "xhigh"));
        // A window over SSH gets the same words.
        let wire = r.rows[0].encode();
        let there = Agent::decode(&parse(wire.as_bytes()).unwrap()).unwrap();
        assert_eq!((&*there.model, &*there.effort), uses(&r));
    }
    #[test]
    fn what_was_chosen_and_what_really_runs_count_more() {
        let mut r = begun(r#","model":"sonnet""#);
        assert_eq!(uses(&r), ("sonnet", "xhigh"));
        assert!(r.rows[0].model_requested && !r.rows[0].sure());
        let said = |model: &str, by: &str| {
            format!(
                r#"{{"type":"assistant","parent_tool_use_id":"{by}","message":{{"model":"{model}","content":[]}}}}"#
            )
        };
        for (line, new) in [
            (said("<synthetic>", "u1"), false),
            (said("claude-haiku-5-5", ""), false),
            (said("claude-haiku-5-5", "u9"), false),
            (said("claude-sonnet-5-6", "u1"), true),
            (said("claude-sonnet-5-6", "u1"), false),
        ] {
            assert_eq!(r.spoke(&parse(line.as_bytes()).unwrap()), new, "{line}");
        }
        assert_eq!(uses(&r), ("claude-sonnet-5-6", "xhigh"));
        assert!(r.rows[0].sure());
    }
    #[test]
    fn a_kind_with_settings_of_its_own_waits_for_its_log() {
        let mut r = begun(r#","subagent_type":"Explore""#);
        assert_eq!(uses(&r), ("", "xhigh"));
        assert!(!r.told("a9", &parse(br#"{"model":"claude-haiku-5-5"}"#).unwrap()));
        assert!(r.told("a1", &parse(br#"{"model":"claude-haiku-5-5"}"#).unwrap()));
        assert_eq!(uses(&r), ("claude-haiku-5-5", "xhigh"));
        // Nothing can be read about this one.
        let mut r = begun(r#","subagent_type":"Explore""#);
        assert!(r.unnamed("a1") && !r.unnamed("a1"));
        assert_eq!(uses(&r).0, "claude-opus-5-6");
    }
    #[test]
    fn an_effort_that_is_known_later_still_comes_into_the_row() {
        let mut r = Roster::default();
        r.led("claude-opus-5-6", "auto");
        claude(&mut r, &BEGINS.replace("MORE", ""));
        assert_eq!(uses(&r), ("claude-opus-5-6", ""));
        assert!(r.led("claude-opus-5-6", "high"));
        assert_eq!(uses(&r), ("claude-opus-5-6", "high"));
    }
    #[test]
    fn those_of_codex_and_those_of_a_sub_agent_take_over_too() {
        let mut r = Roster::default();
        r.led("gpt-6.3-astra", "high");
        let begins = |by: &str, id: &str, more: &str| {
            format!(
                r#"{{"threadId":"{by}","item":{{"type":"collabAgentToolCall","tool":"spawnAgent","senderThreadId":"{by}","receiverThreadIds":["{id}"]{more}}}}}"#
            )
        };
        let small = r#","model":"small","reasoningEffort":"low""#;
        for line in [
            begins("root", "a", ""),
            begins("root", "b", small),
            begins("b", "c", ""),
        ] {
            r.codex("root", &parse(line.as_bytes()).unwrap())
        }
        let told = |i: usize| (r.rows[i].model.as_str(), r.rows[i].effort.as_str());
        assert_eq!(told(0), ("gpt-6.3-astra", "high"));
        assert_eq!((told(1), told(2)), (("small", "low"), ("small", "low")));
        assert!(r.rows[1].model_requested && !r.rows[2].model_requested);
    }
}
