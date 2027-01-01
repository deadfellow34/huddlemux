//! The words of an answer of Claude Code. They come in pieces, and each block once more as
//! a whole. When the pieces break off, as with an overloaded server, Claude Code asks again:
//! the next answer begins with its first word, or it comes only as a whole. After the output
//! limit it goes on in the next message, most of the time in the middle of a sentence.
use super::claude_full::written;
use crate::{
    chat::narration::Narration,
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
    /// What it says in the block of a thought.
    narration: Narration,
    /// The message whose pieces come right now.
    message: String,
    /// No block has arrived since message_start.
    fresh: bool,
    /// The text block waiting for its complete copy, even if no delta arrived.
    pending: Option<usize>,
    /// A whole copy may contain all the blocks of this message again.
    shown: std::collections::BTreeMap<usize, u64>,
    /// What was written of a block that has not come as a whole yet.
    open: String,
    /// The end of what was written before the pieces broke off. The next answer is held
    /// back as long as it only says the same again.
    broken: String,
    held: String,
    /// A text was written since the last update or result.
    written: bool,
    /// A result can repeat either of the preceding blocks.
    last_text: Option<u64>,
    update: Option<u64>,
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
    pub(super) fn event(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        self.narration.stream(line);
        let event = &line["event"];
        if event["type"].text() == "message_start" && event["message"].exists() {
            self.message = event["message"]["id"].text().into();
            // A start containing just the newly read direction IDs can
            // arrive halfway through a sentence. It starts no new block.
            if !self.message.is_empty() {
                self.fresh = true;
                self.pending = None;
                self.shown.clear();
                self.held.clear();
                self.broke_off()
            }
        }
        let index = event["index"]
            .number::<usize>()
            .or(self.pending)
            .unwrap_or(0);
        match event["content_block"]["type"].text() {
            "" => (),
            "text" => self.begin_text(index),
            kind => {
                self.fresh = false;
                self.seal();
                self.other(kind)
            }
        }
        let delta = &event["delta"];
        if delta["stop_reason"].text() == LIMIT {
            self.unfinished = self.text
        }
        if delta["type"].text() != "text_delta" {
            return;
        }
        if self.pending != Some(index) {
            self.begin_text(index)
        }
        let text = delta["text"].text();
        if text.is_empty() {
            return;
        }
        if self.broken.is_empty() {
            if self.open.is_empty() {
                self.block();
            }
            self.open.push_str(text);
            self.write(text, out)
        } else {
            self.held.push_str(text);
            if !self.broken.starts_with(&self.held) {
                self.again(out)
            }
        }
    }
    fn begin_text(&mut self, index: usize) {
        self.seal();
        self.fresh = false;
        self.pending = Some(index);
        self.text = true;
    }
    fn seal(&mut self) {
        if let Some(index) = self.pending.take()
            && !self.open.trim().is_empty()
        {
            let hash = crate::cache::hash(self.open.trim());
            self.shown.insert(index, hash);
            self.last_text = Some(hash);
        }
        self.open.clear();
    }
    /// A block as a whole. Most of the time all of it is written already, but not when it was
    /// told in the block of a thought. True if it was.
    pub(super) fn whole(&mut self, line: &Value<'_>, out: &mut dyn Sink) -> bool {
        let id = line["message"]["id"].text();
        // What Claude Code says itself, as about an error, stands in the result.
        if !written(&line["message"]) || line["error"].exists() {
            return false;
        }
        let own = !id.is_empty() && id == self.message;
        if !own {
            self.shown.clear();
            self.pending = None;
            self.message = id.into();
        }
        let told = self.narration.whole(line);
        let content = line["message"]["content"].items();
        for (i, part) in content.iter().enumerate() {
            if let Some((_, text)) = told.iter().find(|(n, _)| *n == i) {
                self.narrate(text, out)
            } else if part["type"].text() == "text" {
                self.complete_text(part, (content.len() > 1).then_some(i), out);
            } else if !own || self.fresh {
                self.other(part["type"].text());
            }
        }
        self.fresh &= content.is_empty();
        if line["message"]["stop_reason"].text() == LIMIT {
            self.unfinished = self.text
        }
        !told.is_empty()
    }
    /// A single block has no index of its own. Prefer the stream's index,
    /// then match repeats by their contents. Aggregates carry their order.
    fn complete_text(&mut self, part: &Value<'_>, position: Option<usize>, out: &mut dyn Sink) {
        let text = part["text"].text();
        if text.trim().is_empty() {
            return;
        }
        let hash = crate::cache::hash(text.trim());
        let index = position.or(self.pending).unwrap_or_else(|| {
            self.shown
                .last_key_value()
                .map_or(0, |(i, _)| i.saturating_add(1))
        });
        if self.pending == Some(index) {
            if !self.open.is_empty() {
                self.complete_prefix(text, out);
                self.seal();
                return;
            }
            self.pending = None;
        } else if self.shown.contains_key(&index)
            || position.is_none() && self.shown.values().any(|h| *h == hash)
            || self.pending.is_some() && !self.open.is_empty()
        {
            return;
        }
        self.shown.insert(index, hash);
        self.last_text = Some(hash);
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
    /// Words in the block of a thought. They stand apart from all others. The result never
    /// has them, so its own text can still be missing behind them.
    fn narrate(&mut self, text: &str, out: &mut dyn Sink) {
        self.broke_off();
        (self.text, self.unfinished, self.joins) = (false, false, false);
        if self.broken.is_empty() {
            self.pieces.split();
            out.push(&self.pieces.next(text))
        } else {
            self.held = text.into();
            self.again(out);
            self.open.clear()
        }
        self.update = Some(crate::cache::hash(text.trim()));
        self.written = false;
        self.pieces.split()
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
        if self.written {
            self.complete_prefix(text, out);
        }
        let missing = self.fresh || self.pending.is_some() && self.open.is_empty();
        if (!self.written || missing) && !text.trim().is_empty() {
            let result = Some(crate::cache::hash(text.trim()));
            if (self.update.is_none() && !missing)
                || result != self.update && result != self.last_text
            {
                if !self.broken.is_empty() {
                    self.held = text.into();
                    self.again(out)
                } else {
                    if missing {
                        self.block();
                    }
                    self.write(text, out)
                }
            }
        }
        self.next()
    }
    /// Only extend a streamed prefix. A different or repeated block must
    /// not replace text that has already been displayed.
    fn complete_prefix(&mut self, text: &str, out: &mut dyn Sink) {
        if self.text
            && !self.open.is_empty()
            && self.held.is_empty()
            && let Some(rest) = text.strip_prefix(&self.open)
            && !rest.is_empty()
        {
            self.open.push_str(rest);
            self.write(rest, out);
        }
    }
    /// What follows belongs to another answer.
    pub(super) fn next(&mut self) {
        self.pending = None;
        self.fresh = false;
        self.shown.clear();
        self.message.clear();
        self.written = false;
        self.update = None;
        self.last_text = None;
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
        let line = format!(r#"{{"event":{text}}}"#);
        words.event(&parse(line.as_bytes()).unwrap(), page)
    }
    /// A message as it is streamed: its blocks, and why it ended. The words of a block "told"
    /// come as a thought, and Claude Code says so.
    fn message(words: &mut Words, page: &mut Page, id: &str, blocks: &[(&str, &str)], end: &str) {
        let start = format!(
            r#"{{"type":"message_start","message":{{"id":"{id}","model":"claude-opus-5-6"}}}}"#
        );
        event(words, page, &start);
        for (i, (kind, text)) in blocks.iter().enumerate() {
            let (kind, more) = match *kind {
                "told" => ("thinking", r#""narration_block_indexes":[0],"#),
                kind => (kind, ""),
            };
            for line in [
                format!(
                    r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"{kind}"}}}}"#
                ),
                format!(
                    r#"{{"type":"content_block_delta","index":{i},"delta":{{"type":"{kind}_delta","{kind}":"{text}"}}}}"#
                ),
            ] {
                event(words, page, &line)
            }
            let whole = format!(
                r#"{{{more}"message":{{"id":"{id}","model":"m","content":[{{"type":"{kind}","{kind}":"{text}"}}]}}}}"#
            );
            words.whole(&parse(whole.as_bytes()).unwrap(), page);
            event(words, page, r#"{"type":"content_block_stop"}"#)
        }
        let end = format!(r#"{{"type":"message_delta","delta":{{"stop_reason":"{end}"}}}}"#);
        event(words, page, &end)
    }
    fn page() -> Page {
        let chat = Chat::new(Provider::Claude, None).unwrap();
        Page(String::new(), Hud::new(&chat, &Default::default()))
    }
    fn told(messages: &[(&[(&str, &str)], &str)]) -> String {
        let (mut page, mut words) = (page(), Words::default());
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

    const TOLD: &str = "Üç uç daha var.";
    #[test]
    fn what_is_told_in_the_block_of_a_thought_stands_among_the_texts() {
        let call = ("tool_use", "");
        for (blocks, all) in [
            (
                &[("thinking", "Plan"), ("told", TOLD), call][..],
                "Üç uç daha var.\n\nBitti.",
            ),
            (&[("told", TOLD), call], "Üç uç daha var.\n\nBitti."),
            // An older Claude Code does not say that it is no thought.
            (
                &[("thinking", "Plan"), ("thinking", TOLD), call],
                "Üç uç daha var.\n\nBitti.",
            ),
            (
                &[("text", "Bakıyorum."), ("told", TOLD), call],
                "Bakıyorum.\n\nÜç uç daha var.\n\nBitti.",
            ),
            (
                &[("told", TOLD), ("text", "Bakıyorum."), call],
                "Üç uç daha var.\n\nBakıyorum.\n\nBitti.",
            ),
            (&[("thinking", "Plan"), call], "Bitti."),
            // It can think behind such words, and that is for nobody.
            (
                &[("told", TOLD), ("thinking", "Plan"), call],
                "Üç uç daha var.\n\nBitti.",
            ),
        ] {
            let text = told(&[(blocks, "tool_use"), (&[("text", "Bitti.")], "end_turn")]);
            assert_eq!(text, all, "{blocks:?}");
        }
        // No sentence goes on behind it.
        let limit = told(&[
            (&[("text", "Bir ve")], "max_tokens"),
            (&[("thinking", ""), ("told", TOLD), call], "tool_use"),
            (&[("text", "iki.")], "end_turn"),
        ]);
        assert_eq!(limit, "Bir ve\n\nÜç uç daha var.\n\niki.");
    }
    #[test]
    fn it_is_told_once_however_it_comes() {
        let whole = |words: &mut Words, page: &mut Page, id: &str, kind: &str, text: &str| {
            let line = format!(
                r#"{{"narration_block_indexes":[0],"message":{{"id":"{id}","model":"m","content":[{{"type":"{kind}","{kind}":"{text}"}}]}}}}"#
            );
            words.whole(&parse(line.as_bytes()).unwrap(), page);
        };
        // Nothing came in pieces. The last words stand in the result once more, or only there.
        {
            let (mut page, mut words) = (page(), Words::default());
            whole(&mut words, &mut page, "a", "thinking", TOLD);
            event(
                &mut words,
                &mut page,
                r#"{"type":"message_start","message":{"id":"b"}}"#,
            );
            whole(&mut words, &mut page, "b", "text", "Bitti.");
            words.end("Bitti.", &mut page);
            assert_eq!(page.0, format!("{TOLD}\n\nBitti."));
        }
        for result in ["Bitti.", "Başladım.", TOLD] {
            let (mut page, mut words) = (page(), Words::default());
            whole(&mut words, &mut page, "first", "text", "Başladım.");
            whole(&mut words, &mut page, "update", "thinking", TOLD);
            words.end(result, &mut page);
            let suffix = if result == "Bitti." { "\n\nBitti." } else { "" };
            assert_eq!(page.0, format!("Başladım.\n\n{TOLD}{suffix}"));
        }
        for texts in [&["Bitti."][..], &[]] {
            let (mut page, mut words) = (page(), Words::default());
            whole(&mut words, &mut page, "a", "thinking", TOLD);
            for text in texts {
                whole(&mut words, &mut page, "b", "text", text)
            }
            words.end("Bitti.", &mut page);
            assert_eq!(page.0, "Üç uç daha var.\n\nBitti.");
        }
        // The answer before it broke off, and is not said again.
        let (mut page, mut words) = (page(), Words::default());
        let broken = [
            r#"{"type":"message_start","message":{"id":"a"}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Bakıyorum, şi"}}"#,
        ];
        for line in broken {
            event(&mut words, &mut page, line)
        }
        let blocks = [("thinking", "Plan"), ("told", TOLD), ("tool_use", "")];
        message(&mut words, &mut page, "b", &blocks, "tool_use");
        message(
            &mut words,
            &mut page,
            "c",
            &[("text", "Bitti.")],
            "end_turn",
        );
        assert_eq!(page.0, "Bakıyorum, şi…\n\nÜç uç daha var.\n\nBitti.");
        // The same when the next ones come only as a whole.
        let (mut page, mut words) = (self::page(), Words::default());
        for line in broken {
            event(&mut words, &mut page, line)
        }
        whole(&mut words, &mut page, "b", "thinking", TOLD);
        whole(&mut words, &mut page, "c", "text", "Bitti.");
        assert_eq!(page.0, "Bakıyorum, şi…\n\nÜç uç daha var.\n\nBitti.");
    }

    /// The lines of a recorded turn, shortened. The user had written while it worked.
    #[cfg(unix)]
    #[test]
    fn the_window_gets_it_as_words_that_can_be_branched_from() {
        use crate::subscription::window::{DONE, claude};
        const PLACE: &str = "5f0c1c1e-0000-4000-8000-0000000000";
        let event = |event: &str| {
            format!(
                r#"{{"type":"stream_event","session_id":"d","parent_tool_use_id":null,"thinking_display":"summarized","event":{event}}}"#
            )
        };
        let block = |i: u8, block: &str, delta: &str, more: &str| {
            [
                event(&format!(
                    r#"{{"type":"content_block_start","index":{i},"content_block":{block}}}"#
                )),
                event(&format!(
                    r#"{{"type":"content_block_delta","index":{i},"delta":{delta}}}"#
                )),
                format!(
                    r#"{{"type":"assistant"{more},"session_id":"d","parent_tool_use_id":null,"uuid":"{PLACE}0{i}","message":{{"id":"m","model":"claude-opus-5-6","content":[{block}]}}}}"#
                ),
                event(&format!(r#"{{"type":"content_block_stop","index":{i}}}"#)),
            ]
        };
        let thought = |i: u8, text: &str, more: &str| {
            let whole =
                format!(r#"{{"type":"thinking","thinking":"{text}\n\n","signature":"imza"}}"#);
            let delta = format!(r#"{{"type":"thinking_delta","thinking":"{text}"}}"#);
            let [_, delta, whole, stop] = block(i, &whole, &delta, more);
            let start = event(&format!(
                r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"thinking","thinking":"","signature":""}}}}"#
            ));
            [start, delta, whole, stop]
        };
        let mut lines = vec![event(
            r#"{"type":"message_start","message":{"id":"m","model":"claude-opus-5-6"}}"#,
        )];
        lines.extend(thought(0, "Plan", ""));
        lines.extend(thought(1, TOLD, r#","narration_block_indexes":[0]"#));
        lines.extend(block(
            2,
            r#"{"type":"tool_use","id":"t","name":"Read","input":{"file_path":"/a.md"}}"#,
            r#"{"type":"input_json_delta","partial_json":""}"#,
            "",
        ));
        lines.push(DONE.into());
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        let (result, mut window) = claude(&lines);
        assert_eq!((result, window.said.as_str()), (Ok(()), TOLD));
        assert_eq!(window.state().progress.summary.trim(), "Plan");
        let marks = window.events.iter().filter(|e| e.starts_with("Mark("));
        let marks: Vec<_> = marks.collect();
        assert!(
            matches!(marks[..], [mark] if mark.contains(&format!("{PLACE}01"))),
            "{marks:?}"
        );
    }
    #[test]
    fn repeated_whole_copies_fill_only_missing_parts_of_the_same_message() {
        let one = r#"{"type":"text","text":"One"}"#;
        let two = r#"{"type":"text","text":"Two"}"#;
        for (starts, first, both) in [
            (false, true, false),
            (false, true, true),
            (true, false, true),
        ] {
            let (mut p, mut w) = (page(), Words::default());
            event(
                &mut w,
                &mut p,
                r#"{"type":"message_start","message":{"id":"a"}}"#,
            );
            if starts {
                for i in 0..2 {
                    event(
                        &mut w,
                        &mut p,
                        &format!(
                            r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"text"}}}}"#
                        ),
                    );
                }
            }
            let mut whole = |content: &str| {
                let line = format!(r#"{{"message":{{"id":"a","content":[{content}]}}}}"#);
                w.whole(&parse(line.as_bytes()).unwrap(), &mut p);
            };
            if first {
                whole(one);
            }
            let last = if both {
                format!("{one},{two}")
            } else {
                two.into()
            };
            whole(&last);
            whole(&last);
            w.end("Two", &mut p);
            assert_eq!(p.0, "One\n\nTwo", "{starts} {first} {both}");
        }
    }

    #[test]
    fn a_retry_that_comes_only_as_a_result_continues_the_broken_prefix() {
        for steps in 0..=2 {
            let (mut p, mut w) = (page(), Words::default());
            for line in [
                r#"{"type":"message_start","message":{"id":"a"}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
                r#"{"type":"message_start","message":{"id":"b"}}"#,
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"text"}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"H"}}"#,
            ].into_iter().take(3+steps) {
                event(&mut w,&mut p,line);
            }
            w.end("Hello", &mut p);
            assert_eq!(p.0, "Hello", "{steps}");
        }
    }

    #[test]
    fn acknowledging_a_direction_cannot_replay_the_earlier_blocks() {
        let (mut p, mut w) = (page(), Words::default());
        for line in [
            r#"{"type":"message_start","message":{"id":"a"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"One"}}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text"}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Tw"}}"#,
            r#"{"type":"message_start"}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"o"}}"#,
        ] {
            event(&mut w, &mut p, line);
        }
        let all=parse(br#"{"message":{"id":"a","content":[{"type":"text","text":"One"},{"type":"text","text":"Two"}]}}"#).unwrap();
        w.whole(&all, &mut p);
        w.end("Two", &mut p);
        assert_eq!(p.0, "One\n\nTwo");
    }

    #[test]
    fn the_last_block_with_no_deltas_must_follow_the_streamed_progress() {
        for (started, whole) in [(false, true), (true, false), (true, true), (false, false)] {
            let (mut p, mut w) = (page(), Words::default());
            message(
                &mut w,
                &mut p,
                "a",
                &[("text", "Working"), ("tool_use", "")],
                "tool_use",
            );
            event(
                &mut w,
                &mut p,
                r#"{"type":"message_start","message":{"id":"b"}}"#,
            );
            if started {
                event(
                    &mut w,
                    &mut p,
                    r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
                );
                event(&mut w, &mut p, r#"{"type":"content_block_stop","index":0}"#);
            }
            if whole {
                let complete = parse(
                    br#"{"message":{"id":"b","content":[{"type":"text","text":"Finished"}]}}"#,
                )
                .unwrap();
                w.whole(&complete, &mut p);
                w.whole(&complete, &mut p);
            }
            w.end("Finished", &mut p);
            assert_eq!(p.0, "Working\n\nFinished", "{started}, {whole}");
        }
    }

    #[test]
    fn an_aggregate_block_extends_only_the_matching_streamed_line() {
        let (mut p, mut w) = (page(), Words::default());
        for line in [
            r#"{"type":"message_start","message":{"id":"a"}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text"}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"New"}}"#,
        ] {
            event(&mut w, &mut p, line);
        }
        let full=parse(br#"{"message":{"id":"a","content":[{"type":"text","text":"Done"},{"type":"text","text":"New text"}]}}"#).unwrap();
        w.whole(&full, &mut p);
        w.end("New text", &mut p);
        assert_eq!(p.0, "Done\n\nNew text");
    }

    #[test]
    fn final_result_only_completes_a_matching_prefix() {
        for (result, expected) in [
            ("First word", "First word"),
            ("Other", "First"),
            ("First", "First"),
        ] {
            let (mut p, mut w) = (page(), Words::default());
            event(
                &mut w,
                &mut p,
                r#"{"type":"message_start","message":{"id":"a"}}"#,
            );
            event(
                &mut w,
                &mut p,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"First"}}"#,
            );
            w.end(result, &mut p);
            assert_eq!(p.0, expected);
        }
    }

    #[test]
    fn audit_final_text_after_partial_delta() {
        let (mut p, mut w) = (page(), Words::default());
        for msg in [
            r#"{"type":"message_start","message":{"id":"a"}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Baş"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ] {
            event(&mut w, &mut p, msg);
        }
        w.whole(
            &parse(
                r#"{"message":{"id":"a","content":[{"type":"text","text":"Başladı"}]}}"#.as_bytes(),
            )
            .unwrap(),
            &mut p,
        );
        w.end("Başladı", &mut p);
        assert_eq!(p.0, "Başladı");
    }
}
