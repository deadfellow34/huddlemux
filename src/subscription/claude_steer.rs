//! Directions for a running turn of Claude Code. Every message carries an id of ours,
//! and only what Claude Code says about that id counts. It also begins turns by itself,
//! when something in the background is done for example. Those have none of our ids.
use super::{
    Pipe,
    ahead::{ANSWER, answers},
};
use crate::{
    foreign,
    json::{Value, quote},
    queue, remote,
    stream::{Sink, Steering},
};
use std::time::{Duration, Instant};

/// How long Claude Code may take to give a message back.
const BACK: Duration = Duration::from_secs(5);

/// A random id in the form that Claude Code expects. Without one nobody can steer.
fn fresh() -> Option<String> {
    let hex = remote::random_code().ok()? + &remote::random_code().ok()?;
    let part = |from: usize, to: usize| hex.get(from..to);
    Some(format!(
        "{}-{}-4{}-a{}-{}",
        part(0, 8)?,
        part(8, 12)?,
        part(12, 15)?,
        part(15, 18)?,
        part(18, 30)?
    ))
}
/// `content` holds the text in JSON, and pictures if there are any.
fn line(session: &str, text: &str, content: &str, more: &str) -> String {
    let composed = if foreign::can_name(text) {
        foreign::COMPOSED
    } else {
        ""
    };
    format!(
        r#"{{"type":"user","session_id":{},"message":{{"role":"user","content":{content}}},"parent_tool_use_id":null{more}{composed}}}"#,
        quote(session)
    )
}
/// The messages that a line says it belongs to.
fn names<'a>(line: &'a Value<'_>) -> impl Iterator<Item = &'a str> {
    let list = line["user_message_uuids"].items().iter().map(Value::text);
    let one = line["user_message_uuid"].text();
    list.chain([one]).filter(|name| !name.is_empty())
}
/// Whether Claude Code has read a message or let it go. None when that is still open.
fn fate(line: &Value<'_>, id: &str) -> Option<bool> {
    if line["type"].text() != "command_lifecycle" {
        return names(line).any(|name| name == id).then_some(true);
    }
    match line["state"].text() {
        _ if line["command_uuid"].text() != id => None,
        "started" => Some(true),
        "cancelled" | "discarded" | "refused" => Some(false),
        // It also calls a message completed that it has never read.
        _ => None,
    }
}

/// A direction that is not read yet. That can take as long as a tool runs.
struct Sent {
    id: String,
    /// Since when nothing runs any more that could take it up.
    idle: Option<Instant>,
    /// The request that takes it back.
    back: Option<String>,
}
#[derive(Default)]
pub(super) struct Mail {
    /// Our ids of this turn. The first one is that of its message.
    own: Vec<String>,
    /// Claude Code speaks of messages by their ids.
    named: bool,
    /// It has read the message of the turn.
    begun: bool,
    sent: Option<Sent>,
    /// The message is answered, and only a direction may still be.
    answered: bool,
    /// A direction can be taken up after the turn.
    loose: bool,
    /// The turn is one that Claude Code began by itself.
    listens: bool,
}
impl Mail {
    /// The line that brings the message of a new turn.
    pub(super) fn begin(
        &mut self,
        session: &str,
        text: &str,
        content: &str,
        background: bool,
    ) -> String {
        let id = if background { None } else { fresh() };
        let more = id.as_ref().map(|id| format!(r#","uuid":"{id}""#));
        *self = Self {
            own: id.into_iter().collect(),
            named: self.named,
            ..Self::default()
        };
        line(session, text, content, &more.unwrap_or_default())
    }
    /// A line that the user has not written. What Claude Code says to it is a turn of its own.
    pub(super) fn aside(session: &str, text: &str) -> String {
        let id = fresh().map(|id| format!(r#","uuid":"{id}""#));
        let more = id.unwrap_or_default() + r#","origin":{"kind":"task-notification"}"#;
        line(session, text, &quote(text), &more)
    }
    /// The next result ends the turn, whoever began it.
    pub(super) fn listen(&mut self) {
        *self = Self {
            named: self.named,
            listens: true,
            ..Self::default()
        }
    }
    /// Whether a turn that begins now is the one of the user, as far as that is known.
    pub(super) fn ours(&self) -> bool {
        self.begun || !self.named || self.listens
    }
    pub(super) fn loose(&self) -> bool {
        self.loose
    }
    pub(super) fn unread(&self) -> bool {
        self.sent.is_some()
    }
    /// Nothing is left to wait for.
    pub(super) fn over(&self) -> bool {
        self.answered && self.sent.is_none()
    }
    /// Learns what became of the messages. True when Claude answers the one of the turn.
    pub(super) fn see(&mut self, line: &Value<'_>, out: &mut dyn Sink) -> bool {
        let Some(first) = self.own.first() else {
            return false;
        };
        let answers_it = names(line).any(|name| name == first);
        self.named |= answers_it || line["command_uuid"].text() == first;
        if !self.begun && fate(line, first) == Some(true) {
            self.begun = true;
            out.steering(Steering::Ready)
        }
        self.follow(line, out);
        answers_it
    }
    fn follow(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        let Some(sent) = &mut self.sent else {
            return;
        };
        if sent.back.is_none()
            && line["type"].text() == "system"
            && line["subtype"].text() == "init"
        {
            sent.idle = None
        }
        let back = sent.back.as_deref().is_some_and(|id| answers(line, id));
        match fate(line, &sent.id) {
            Some(true) => {
                (self.sent, self.answered) = (None, false);
                out.steering(Steering::Accepted)
            }
            Some(false) => self.lost(false, out),
            None if back => {
                let certain = line["response"]["response"]["cancelled"].yes();
                self.lost(!certain, out)
            }
            None => (),
        }
    }
    fn lost(&mut self, loose: bool, out: &mut dyn Sink) {
        self.own.pop();
        (self.sent, self.loose) = (None, loose);
        out.steering(Steering::Unconfirmed)
    }
    /// Nothing runs until Claude Code begins with what it has not read yet.
    fn rest(&mut self) {
        if let Some(sent) = &mut self.sent
            && sent.back.is_none()
        {
            sent.idle = Some(Instant::now())
        }
    }
    // A cancellation of the previous command can arrive after the next
    // direction started. An unnamed result may still belong to the new one.
    pub(super) fn superseded(&self, result: &Value<'_>) -> bool {
        let accepted = self
            .own
            .len()
            .saturating_sub(usize::from(self.sent.is_some()));
        if accepted < 2 || !result["terminal_reason"].text().starts_with("aborted_") {
            return false;
        }
        let (latest, earlier) = self.own[..accepted].split_last().unwrap();
        names(result).any(|id| earlier.iter().any(|old| old == id))
            && !names(result).any(|id| id == latest)
    }
    /// Whether a result belongs to a turn that Claude Code began by itself.
    pub(super) fn other(&mut self, result: &Value<'_>) -> bool {
        if self.listens {
            return false;
        }
        let origin = result["origin"]["kind"].text();
        let mut names = names(result).peekable();
        let other = match names.peek() {
            Some(_) => !names.any(|name| self.own.iter().any(|own| own == name)),
            None => !origin.is_empty() && origin != "human",
        };
        // Without ids it cannot be told apart, so any result counts.
        let other = other && self.named;
        if other {
            self.rest()
        }
        other
    }
    /// Whether the turn ends with the answer that has just been completed. A direction
    /// that came too late for it is answered in a turn of its own.
    pub(super) fn done(&mut self) -> bool {
        self.answered = true;
        self.rest();
        self.over()
    }
    /// Hands over what the user writes while the turn runs, one direction after the
    /// other. An error ends the wait for the next line.
    pub(super) fn poll(
        &mut self,
        pipe: &mut Pipe,
        session: &str,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        self.recall(pipe, out)?;
        if self.over() {
            return Err(String::new());
        }
        if !self.begun || self.sent.is_some() {
            return Ok(());
        }
        let Some(text) = out.take_direction() else {
            return Ok(());
        };
        // Claude Code keeps a command for a turn of its own.
        let id = queue::validate(&text).ok().and_then(|_| fresh());
        let Some(id) = id else {
            out.steering(Steering::Unconfirmed);
            return Ok(());
        };
        let more = format!(r#","uuid":"{id}","priority":"next""#);
        pipe.send(&line(session, &text, &quote(&text), &more))?;
        self.own.push(id.clone());
        self.sent = Some(Sent {
            id,
            idle: None,
            back: None,
        });
        Ok(())
    }
    /// Takes a direction back that Claude Code does not begin with.
    fn recall(&mut self, pipe: &mut Pipe, out: &mut dyn Sink) -> Result<(), String> {
        let Some(sent) = &mut self.sent else {
            return Ok(());
        };
        let Some(idle) = sent.idle.map(|since| since.elapsed()) else {
            return Ok(());
        };
        if sent.back.is_none() && idle >= ANSWER {
            let request = format!(
                r#"{{"subtype":"cancel_async_message","message_uuid":"{}"}}"#,
                sent.id
            );
            sent.back = Some(pipe.request(&request)?);
            sent.idle = Some(Instant::now())
        } else if sent.back.is_some() && idle >= BACK {
            self.lost(true, out)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn recall_deadline_survives_init_and_late_abort_cannot_end_new_direction() {
        struct Output;
        impl Sink for Output {
            fn state(&mut self) -> &mut crate::hud::Hud {
                unreachable!()
            }
            fn push(&mut self, _: &str) {}
        }
        let since = Instant::now();
        let mut mail = Mail {
            own: vec!["a".into(), "b".into()],
            sent: Some(Sent {
                id: "b".into(),
                idle: Some(since),
                back: Some("request".into()),
            }),
            ..Mail::default()
        };
        mail.see(
            &json::parse(br#"{"type":"system","subtype":"init"}"#).unwrap(),
            &mut Output,
        );
        mail.rest();
        assert_eq!(mail.sent.as_ref().unwrap().idle, Some(since));
        let old =
            json::parse(br#"{"terminal_reason":"aborted_user","user_message_uuid":"a"}"#).unwrap();
        assert!(!mail.superseded(&old));
        mail.see(
            &json::parse(br#"{"type":"command_lifecycle","command_uuid":"b","state":"started"}"#)
                .unwrap(),
            &mut Output,
        );
        assert!(mail.superseded(&old));
        assert!(
            !mail.superseded(
                &json::parse(
                    br#"{"terminal_reason":"aborted_user","user_message_uuids":["a","b"]}"#
                )
                .unwrap()
            )
        );
    }

    #[test]
    fn an_id_is_new_each_time_and_looks_like_one() {
        let ids = [fresh().unwrap(), fresh().unwrap()];
        assert_ne!(ids[0], ids[1]);
        for id in &ids {
            let parts: Vec<_> = id.split('-').collect();
            let long = parts.iter().map(|part| part.len());
            assert_eq!(long.collect::<Vec<_>>(), [8, 4, 4, 4, 12], "{id}");
            assert!(parts[2].starts_with('4') && parts[3].starts_with('a'));
            let hex = |part: &&str| part.chars().all(|c| c.is_ascii_hexdigit());
            assert!(parts.iter().all(hex), "{id}");
        }
    }

    #[test]
    fn only_a_start_or_a_list_proves_that_a_message_was_read() {
        let state = |state: &str| {
            format!(r#"{{"type":"command_lifecycle","command_uuid":"a","state":"{state}"}}"#)
        };
        for (line, known) in [
            (state("started"), Some(true)),
            (state("queued"), None),
            (state("completed"), None),
            (state("yeni"), None),
            (state("cancelled"), Some(false)),
            (state("discarded"), Some(false)),
            (state("refused"), Some(false)),
            (r#"{"user_message_uuids":["b","a"]}"#.into(), Some(true)),
            (r#"{"user_message_uuid":"a"}"#.into(), Some(true)),
            (r#"{"user_message_uuids":"a"}"#.into(), None),
            (r#"{"user_message_uuids":[{"a":1}]}"#.into(), None),
            (r#"{"uuid":"a"}"#.into(), None),
        ] {
            let v = json::parse(line.as_bytes()).unwrap();
            assert_eq!(fate(&v, "a"), known, "{line}");
            assert_eq!(fate(&v, "c"), None, "{line}");
        }
    }

    #[test]
    fn a_result_is_that_of_the_user_unless_it_says_otherwise() {
        let mut mail = Mail {
            own: vec!["a".into(), "b".into()],
            ..Mail::default()
        };
        let mut other = |line: &str, named: bool| {
            mail.named = named;
            mail.other(&json::parse(line.as_bytes()).unwrap())
        };
        for (line, foreign) in [
            (r#"{"user_message_uuids":["b"]}"#, false),
            (r#"{"user_message_uuids":["c","a"]}"#, false),
            (r#"{"user_message_uuids":["c"]}"#, true),
            (r#"{"origin":{"kind":"task-notification"}}"#, true),
            (r#"{"origin":{"kind":"human"}}"#, false),
            (r#"{"user_message_uuids":[]}"#, false),
        ] {
            assert_eq!(other(line, true), foreign, "{line}");
            // Such a Claude Code would never name ours either.
            assert!(!other(line, false), "{line}");
        }
    }
}
