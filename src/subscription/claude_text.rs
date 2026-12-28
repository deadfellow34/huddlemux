//! The words of an answer of Claude Code. They come in pieces, and each block once more as
//! a whole. When the pieces break off, as with an overloaded server, Claude Code asks again:
//! the next answer begins with its first word, or it comes only as a whole. After the output
//! limit it goes on in the next message, most of the time in the middle of a sentence.
use super::claude_full::written;
use crate::{
    json::Value,
    stream::{
        Sink,
        pieces::{Pieces, open_fence},
    },
};

/// Why a message ended that Claude Code then has Claude go on with.
const LIMIT: &str = "max_tokens";

#[derive(Default)]
pub(super) struct Words {
    pieces: Pieces,
    /// The message whose pieces come right now.
    message: String,
    /// What was written of a block that has not come as a whole yet.
    open: String,
    /// The end of what was written before the pieces broke off. The next answer is held
    /// back as long as it only says the same again.
    broken: String,
    held: String,
    /// Something was written since the last result.
    written: bool,
    /// The block that began last is text, and its last letter.
    text: bool,
    tail: Option<char>,
    /// The last message met the output limit in a text, so the next text goes on with it.
    unfinished: bool,
    /// The next words belong right behind what was written.
    joins: bool,
}
impl Words {
    /// One event of the stream.
    pub(super) fn event(&mut self, event: &Value<'_>, out: &mut dyn Sink) {
        if event["type"].text() == "message_start" {
            self.message = event["message"]["id"].text().into();
            self.held.clear();
            if !self.message.is_empty() {
                self.broke_off()
            }
        }
        match event["content_block"]["type"].text() {
            "" => (),
            "text" => {
                self.text = true;
                if self.broken.is_empty() {
                    self.block()
                }
            }
            kind => self.other(kind),
        }
        let delta = &event["delta"];
        if delta["stop_reason"].text() == LIMIT {
            self.unfinished = self.text
        }
        if delta["type"].text() != "text_delta" {
            return;
        }
        let text = delta["text"].text();
        if self.broken.is_empty() {
            self.open.push_str(text);
            self.write(text, out)
        } else {
            self.held.push_str(text);
            if !self.broken.starts_with(&self.held) {
                self.again(out)
            }
        }
    }
    /// A block as a whole. Most of the time all of it is written already.
    pub(super) fn whole(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        let id = line["message"]["id"].text();
        // What Claude Code says itself, as about an error, stands in the result.
        if !written(&line["message"]) || line["error"].exists() {
            return;
        }
        if !id.is_empty() && id == self.message && self.held.is_empty() {
            self.open.clear();
            return;
        }
        for part in line["message"]["content"].items() {
            let text = part["text"].text();
            if part["type"].text() != "text" {
                self.other(part["type"].text());
                continue;
            }
            if text.trim().is_empty() {
                continue;
            }
            self.broke_off();
            if !self.broken.is_empty() {
                self.held = text.into();
                self.again(out)
            } else {
                self.block();
                self.write(text, out)
            }
            self.open.clear();
            self.text = true
        }
        if line["message"]["stop_reason"].text() == LIMIT {
            self.unfinished = self.text
        }
    }
    /// A block of text begins. It stands apart, unless it goes on with the one before.
    fn block(&mut self) {
        if std::mem::take(&mut self.unfinished) {
            self.joins = true
        } else {
            self.pieces.split()
        }
    }
    /// A block of another kind begins. Behind a call nothing goes on any more, but Claude can
    /// think before it does.
    fn other(&mut self, kind: &str) {
        self.text = false;
        self.unfinished &= matches!(kind, "thinking" | "redacted_thinking")
    }
    /// Another answer begins, although the one before has not come as a whole. Claude Code
    /// leaves out a block without words.
    fn broke_off(&mut self) {
        let open = std::mem::take(&mut self.open);
        if !open.trim().is_empty() {
            self.broken = open
        }
    }
    /// The next answer says more than the one that broke off, or something else.
    fn again(&mut self, out: &mut dyn Sink) {
        let (before, now) = (
            std::mem::take(&mut self.broken),
            std::mem::take(&mut self.held),
        );
        if let Some(rest) = now.strip_prefix(&before) {
            self.write(rest, out)
        } else {
            let mark = unfinished(&before);
            self.write(&mark, out);
            self.pieces.split();
            self.write(&now, out)
        }
        self.open = now
    }
    /// The answer is complete. `text` is its last block, for a Claude Code that sent it in
    /// no other way.
    pub(super) fn end(&mut self, text: &str, out: &mut dyn Sink) {
        if !self.written {
            self.write(text, out)
        }
        self.next()
    }
    /// What follows belongs to another answer.
    pub(super) fn next(&mut self) {
        self.written = false;
        self.open.clear();
        self.broken.clear();
        self.held.clear();
        (self.unfinished, self.joins) = (false, false);
        self.pieces.split()
    }
    fn write(&mut self, text: &str, out: &mut dyn Sink) {
        self.written = true;
        if !text.is_empty() && std::mem::take(&mut self.joins) && apart(self.tail, text) {
            out.push(&self.pieces.next(" "))
        }
        self.tail = text.chars().last().or(self.tail);
        out.push(&self.pieces.next(text))
    }
}
/// Whether a space is missing between two halves. The second one begins anew, without the
/// space that would have come next.
fn apart(before: Option<char>, now: &str) -> bool {
    let ends = before.is_some_and(|c| c.is_alphanumeric() || ".,;:!?)".contains(c));
    ends && now.starts_with(char::is_alphanumeric)
}
/// The sign behind words that broke off. A block of code that was begun has to end first, or
/// it would take in the answer that follows.
fn unfinished(text: &str) -> String {
    open_fence(text).map_or("…".into(), |fence| format!("\n{fence}\n…"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chat::Chat, hud::Hud, json::parse, model::Provider};

    struct Page(String, Hud);
    impl Sink for Page {
        fn push(&mut self, text: &str) {
            self.0.push_str(text)
        }
        fn state(&mut self) -> &mut Hud {
            &mut self.1
        }
        fn cancelled(&self) -> bool {
            false
        }
    }
    fn event(words: &mut Words, page: &mut Page, text: &str) {
        words.event(&parse(text.as_bytes()).unwrap(), page)
    }
    /// A message as it is streamed: its blocks, and why it ended.
    fn message(words: &mut Words, page: &mut Page, id: &str, blocks: &[(&str, &str)], end: &str) {
        let start = format!(r#"{{"type":"message_start","message":{{"id":"{id}"}}}}"#);
        event(words, page, &start);
        for (kind, text) in blocks {
            for line in [
                format!(r#"{{"type":"content_block_start","content_block":{{"type":"{kind}"}}}}"#),
                format!(
                    r#"{{"type":"content_block_delta","delta":{{"type":"{kind}_delta","text":"{text}"}}}}"#
                ),
            ] {
                event(words, page, &line)
            }
            let whole = format!(
                r#"{{"message":{{"id":"{id}","model":"m","content":[{{"type":"{kind}","text":"{text}"}}]}}}}"#
            );
            words.whole(&parse(whole.as_bytes()).unwrap(), page);
            event(words, page, r#"{"type":"content_block_stop"}"#)
        }
        let end = format!(r#"{{"type":"message_delta","delta":{{"stop_reason":"{end}"}}}}"#);
        event(words, page, &end)
    }
    fn told(messages: &[(&[(&str, &str)], &str)]) -> String {
        let chat = Chat::new(Provider::Claude, None).unwrap();
        let mut page = Page(String::new(), Hud::new(&chat, &Default::default()));
        let mut words = Words::default();
        for (i, (blocks, end)) in messages.iter().enumerate() {
            message(&mut words, &mut page, &format!("m{i}"), blocks, end)
        }
        page.0
    }

    #[test]
    fn an_answer_that_met_the_limit_goes_on_in_its_sentence() {
        let half = |first, second| {
            told(&[
                (&[("text", first)], "max_tokens"),
                (&[("text", second)], "end_turn"),
            ])
        };
        assert_eq!(
            half("birinci yarısı ve ", "ikincisi."),
            "birinci yarısı ve ikincisi."
        );
        assert_eq!(
            half("birinci yarısı ve", "ikincisi."),
            "birinci yarısı ve ikincisi."
        );
        assert_eq!(
            half("birinci yarısı ve", " ikincisi."),
            "birinci yarısı ve ikincisi."
        );
        assert_eq!(half("bir", ", iki"), "bir, iki");
        assert_eq!(half("bir\\n", "- iki"), "bir\n- iki");
        // It may think first about how to go on.
        let thinks = told(&[
            (&[("text", "Bir ve ")], "max_tokens"),
            (&[("thinking", ""), ("text", "iki.")], "end_turn"),
        ]);
        assert_eq!(thinks, "Bir ve iki.");
    }
    #[test]
    fn two_answers_stay_apart() {
        for (first, second) in [
            (&[("text", "Bakıyorum.")][..], &[("text", "Bitti.")][..]),
            (
                &[("text", "Bakıyorum."), ("tool_use", "")],
                &[("text", "Bitti.")],
            ),
        ] {
            for end in ["end_turn", "tool_use", "pause_turn"] {
                let text = told(&[(first, end), (second, "end_turn")]);
                assert_eq!(text, "Bakıyorum.\n\nBitti.");
            }
        }
        // The limit was met in a call, or the next message begins with one.
        let call = told(&[
            (&[("text", "Bakıyorum."), ("tool_use", "")], "max_tokens"),
            (&[("text", "Bitti.")], "end_turn"),
        ]);
        assert_eq!(call, "Bakıyorum.\n\nBitti.");
        let then = told(&[
            (&[("text", "Bakıyorum.")], "max_tokens"),
            (&[("tool_use", "")], "tool_use"),
            (&[("text", "Bitti.")], "end_turn"),
        ]);
        assert_eq!(then, "Bakıyorum.\n\nBitti.");
        // Only the first block goes on.
        let more = told(&[
            (&[("text", "Bir ")], "max_tokens"),
            (&[("text", "iki."), ("text", "Üç.")], "end_turn"),
        ]);
        assert_eq!(more, "Bir iki.\n\nÜç.");
    }
}
