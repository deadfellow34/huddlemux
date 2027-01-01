//! What Claude tells the user in front of a call, when it comes in the block of a thought.
//! Since Claude Opus 5.5 such words are a text only as long as they are short. Longer ones
//! are a block of the kind "thinking", which holds what was said and not what was thought.
//! Whoever shows only the texts lets Claude look silent while it works: most of what it
//! answers to a message that comes into its work is told this way. Claude Code calls it
//! narration.
use crate::{json::Value, progress::summarized_model};

/// Such a block comes at once. The quickest of 90,000 thoughts took a third of a second.
const AT_ONCE: u64 = 200;
/// The setting of Claude Code with which it hands over no thoughts, only these words.
const ONLY: &str = "updates";

/// The words of a block that says of itself that it is a thought.
fn words<'v>(part: &'v Value<'_>) -> Option<&'v str> {
    let text = part["thinking"].text().trim();
    (part["type"].text() == "thinking" && !text.is_empty()).then_some(text)
}
/// Whether Claude had these words at once, for the versions of Claude Code that do not mark
/// them. Another model can think as quickly, and that is for nobody.
fn at_once(line: &Value<'_>, took: &str) -> bool {
    let quick = line[took].number::<u64>().is_some_and(|ms| ms < AT_ONCE);
    quick && summarized_model(line["message"]["model"].text())
}

/// What was told in this part of a record of the log.
pub(crate) fn logged<'v>(row: &Value<'_>, part: &'v Value<'_>) -> Option<&'v str> {
    let marked = row["staysIfReplyIsCut"].yes();
    let visible = match row["thinkingDisplay"].text() {
        ONLY => true,
        "summarized" => marked,
        "" => marked || at_once(row, "thinkingDurationMs"),
        _ => false,
    };
    words(part).filter(|_| visible)
}

/// Follows the lines of a running answer and tells what is said from what is thought.
#[derive(Default)]
pub(crate) struct Narration {
    /// The message whose blocks come right now, and whether its model talks like this.
    message: String,
    ours: bool,
    hidden: bool,
    /// The number of the block that began last, if it is a thought.
    thought: Option<u64>,
    /// It is no thought, as it stands right behind one. No message has two in a row.
    here: bool,
}
impl Narration {
    pub fn stream(&mut self, line: &Value<'_>) {
        self.event(&line["event"]);
        self.hidden |= line["thinking_display"].text() == "full";
    }
    pub fn hidden(&self, line: &Value<'_>) -> bool {
        let id = line["message"]["id"].text();
        line["thinking_display"].text() == "full"
            || self.hidden && (id.is_empty() || id == self.message)
    }
    /// One event of the stream.
    pub fn event(&mut self, event: &Value<'_>) {
        match event["type"].text() {
            // Acknowledging an in-flight direction also uses message_start,
            // but without a new message. Keep the current display policy.
            "message_start" if event["message"].exists() => {
                *self = Self {
                    message: event["message"]["id"].text().into(),
                    ours: summarized_model(event["message"]["model"].text()),
                    ..Self::default()
                }
            }
            "content_block_start" => {
                let thinks = event["content_block"]["type"].text() == "thinking";
                let at = event["index"].number::<u64>().filter(|_| thinks);
                let behind = self.thought.and_then(|before| before.checked_add(1));
                self.here = self.ours && at.is_some() && at == behind;
                self.thought = at.filter(|_| !self.here)
            }
            _ => (),
        }
    }
    /// Whether the block that comes right now tells something, as far as its place says.
    pub fn here(&self) -> bool {
        self.here
    }
    /// The parts of a line with a whole block that tell something. It comes before the next
    /// block begins, and that one can be a thought again.
    pub fn whole<'v>(&mut self, line: &'v Value<'_>) -> Vec<(usize, &'v str)> {
        let id = line["message"]["id"].text();
        if line["thinking_display"].text() == "full" {
            if !id.is_empty() && id != self.message {
                *self = Self {
                    message: id.into(),
                    ..Self::default()
                };
            }
            self.hidden = true;
        }
        if self.hidden(line) {
            return Vec::new();
        }
        let list = &line["narration_block_indexes"];
        let own = !self.message.is_empty() && line["message"]["id"].text() == self.message;
        // Where Claude Code says it, nothing else counts.
        let seems = || at_once(line, "thinking_duration_ms") || self.here && own;
        let display = line["thinking_display"].text();
        let all = display == ONLY || display.is_empty() && !list.exists() && seems();
        let listed = |part: usize| list.items().iter().any(|i| i.number() == Some(part));
        let parts = line["message"]["content"].items().iter().enumerate();
        let told = parts.filter(|(i, _)| all || listed(*i));
        let told: Vec<_> = told.filter_map(|(i, p)| Some((i, words(p)?))).collect();
        if !told.is_empty() {
            self.thought = None
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{json::parse, model::Provider};

    /// A record of the log with one block, and more fields beside it.
    fn record(kind: &str, text: &str, more: &str) -> String {
        format!(
            r#"{{"type":"assistant"{more},"message":{{"id":"m","model":"claude-opus-5-6","content":[{{"type":"{kind}","{kind}":"{text}","signature":"s"}}]}}}}"#
        )
    }
    fn told(row: &str) -> Option<String> {
        let row = parse(row.as_bytes()).unwrap();
        logged(&row, &row["message"]["content"].items()[0]).map(str::to_owned)
    }

    #[test]
    fn a_record_of_the_log_keeps_words_and_thoughts_apart() {
        const MARK: &str = r#","staysIfReplyIsCut":true"#;
        let took = |ms: u32| format!(r#","thinkingDurationMs":{ms}"#);
        for (more, words) in [
            (MARK.to_owned(), true),
            (format!("{MARK}{}", took(1)), true),
            (r#","thinkingDisplay":"updates""#.into(), true),
            // Nothing marks what a sub-agent tells.
            (took(1), true),
            (took(160), true),
            (took(356), false),
            (took(1933), false),
            (r#","thinkingDisplay":"summarized""#.into(), false),
            (
                r#","thinkingDisplay":"full","thinkingDurationMs":100"#.into(),
                false,
            ),
            (format!(r#"{MARK},"thinkingDisplay":"full""#), false),
            (
                r#","thinkingDisplay":"summarized","thinkingDurationMs":100"#.into(),
                false,
            ),
            (r#","staysIfReplyIsCut":false"#.into(), false),
            (String::new(), false),
        ] {
            let row = record("thinking", r"Üç uç daha var.\n\n", &more);
            let expected = words.then(|| "Üç uç daha var.".to_owned());
            assert_eq!(told(&row), expected, "{more}");
        }
        for (kind, text) in [
            ("text", "Bitti."),
            ("thinking", r" \n"),
            ("redacted_thinking", "x"),
        ] {
            assert_eq!(told(&record(kind, text, MARK)), None, "{kind}");
        }
        // Another model says nothing in such a block, unless Claude Code says so.
        let other =
            |more: &str| record("thinking", "Plan", more).replace("claude-opus-5-6", "glm-5");
        assert_eq!(told(&other(&took(1))), None);
        assert_eq!(told(&other(MARK)).as_deref(), Some("Plan"));
    }

    /// A stream in which blocks of these kinds begin, up to the last of them. One that did
    /// not come has no name.
    fn stream(kinds: &[&str]) -> Narration {
        stream_of("claude-opus-5-6", kinds)
    }
    fn stream_of(model: &str, kinds: &[&str]) -> Narration {
        let mut narration = Narration::default();
        let start =
            format!(r#"{{"type":"message_start","message":{{"id":"m","model":"{model}"}}}}"#);
        let came = kinds
            .iter()
            .enumerate()
            .filter(|(_, kind)| !kind.is_empty());
        let blocks = came.map(|(i, kind)| {
            format!(
                r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"{kind}"}}}}"#
            )
        });
        for line in std::iter::once(start).chain(blocks) {
            narration.event(&parse(line.as_bytes()).unwrap())
        }
        narration
    }
    fn whole(narration: &mut Narration, line: &str) -> Vec<(usize, String)> {
        let line = parse(line.as_bytes()).unwrap();
        let told = narration.whole(&line).into_iter();
        told.map(|(i, text)| (i, text.to_owned())).collect()
    }
    #[test]
    fn a_block_right_behind_a_thought_holds_words_also_when_nothing_says_so() {
        let line = record("thinking", "Bakıyorum.", "");
        for (kinds, words) in [
            (&["thinking", "thinking"][..], true),
            (&["text", "thinking", "thinking"], true),
            (&["thinking"], false),
            (&["thinking", "text"], false),
            (&["thinking", "tool_use", "thinking"], false),
            (&["redacted_thinking", "thinking"], false),
            (&["thinking", "", "thinking"], false),
            // The call behind such words can have a thought of its own in front.
            (&["thinking", "thinking", "thinking"], false),
        ] {
            let mut narration = stream(kinds);
            assert_eq!(narration.here(), words, "{kinds:?}");
            let told = whole(&mut narration, &line);
            assert_eq!(!told.is_empty(), words, "{kinds:?}");
        }
        // The line belongs to another message, or Claude Code says that it is a thought.
        let both = ["thinking", "thinking"];
        for line in [
            line.replace(r#""id":"m""#, r#""id":"n""#),
            record("thinking", "Plan", r#","narration_block_indexes":[]"#),
        ] {
            assert_eq!(whole(&mut stream(&both), &line), []);
        }
        let mut other = stream_of("glm-5", &both);
        assert!(!other.here() && whole(&mut other, &line).is_empty());
        // Another message begins with a thought of its own.
        let mut next = stream(&["thinking"]);
        for event in [
            r#"{"type":"message_start","message":{"id":"m","model":"claude-opus-5-6"}}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"thinking"}}"#,
        ] {
            next.event(&parse(event.as_bytes()).unwrap())
        }
        assert!(!next.here());
        // Without a number nobody knows where it stands.
        let bare = r#"{"type":"content_block_start","content_block":{"type":"thinking"}}"#;
        let bare = parse(bare.as_bytes()).unwrap();
        let mut stream = stream(&["thinking"]);
        for _ in 0..2 {
            stream.event(&bare);
            assert!(!stream.here())
        }
    }

    #[test]
    fn explicit_private_display_applies_to_the_rest_of_the_message() {
        let mut n = Narration::default();
        let first = record("thinking", "a", r#","thinking_display":"full""#);
        let second = record("thinking", "b", r#","thinking_duration_ms":10"#);
        assert!(whole(&mut n, &first).is_empty());
        n.event(&parse(br#"{"type":"message_start"}"#).unwrap());
        assert!(whole(&mut n, &second).is_empty());
        let other = second.replace(r#""id":"m""#, r#""id":"next""#);
        assert_eq!(whole(&mut n, &other).len(), 1);
    }

    #[test]
    fn claude_code_lists_what_was_told_in_a_line() {
        let told = |more: &str| {
            let line = record("thinking", "Bakıyorum.", more);
            whole(&mut stream(&["thinking"]), &line)
        };
        let words = [(0, "Bakıyorum.".to_owned())];
        for more in [
            r#","narration_block_indexes":[0]"#,
            r#","thinking_display":"updates""#,
            r#","thinking_duration_ms":1"#,
        ] {
            assert_eq!(told(more), words, "{more}");
        }
        for more in [
            r#","narration_block_indexes":[],"thinking_duration_ms":1"#,
            r#","thinking_duration_ms":1933"#,
            r#","narration_block_indexes":[1]"#,
            r#","narration_block_indexes":[]"#,
            r#","narration_block_indexes":0"#,
            r#","thinking_display":"summarized""#,
            r#","thinking_display":"full","thinking_duration_ms":100"#,
            r#","thinking_display":"full","narration_block_indexes":[0]"#,
        ] {
            assert_eq!(told(more), [], "{more}");
        }
        // What stands right behind such words is a thought again.
        let mut narration = stream(&["thinking"]);
        whole(
            &mut narration,
            &record("thinking", "a", r#","narration_block_indexes":[0]"#),
        );
        let next =
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"thinking"}}"#;
        narration.event(&parse(next.as_bytes()).unwrap());
        assert!(!narration.here());
    }

    /// Its pages, the search and what goes along to another assistant.
    #[test]
    fn the_messages_of_a_log_hold_what_was_told_and_no_thoughts() {
        let messages = |row: String| {
            let mut found = vec![];
            let row = parse(row.as_bytes()).unwrap();
            crate::chat::message(&row, false, Provider::Claude, |user, text, _| {
                if !text.is_empty() {
                    found.push((user, text.to_owned()))
                }
            });
            found
        };
        let said = |text: &str| vec![(false, text.to_owned())];
        let mark = r#","staysIfReplyIsCut":true"#;
        assert_eq!(
            messages(record("thinking", "Üç uç daha var.", mark)),
            said("Üç uç daha var.")
        );
        assert_eq!(messages(record("text", "Bitti.", "")), said("Bitti."));
        assert_eq!(messages(record("thinking", "Plan", "")), []);
        let private = r#","thinkingDisplay":"full","thinkingDurationMs":100"#;
        assert_eq!(messages(record("thinking", "Plan", private)), []);
    }
}
