//! The answer of Codex, put together from the items it is written in.

use crate::stream::{
    AGAIN, Event, Sink,
    pieces::{Pieces, open_fence},
};

/// When the connection breaks in the middle of an item, Codex never ends that one and writes
/// the whole answer again as another item. Text that is shown cannot be taken back, so the
/// reader has to see where the new one begins. It drops an item as well when a message comes
/// into the answer, but then the next one is something new.
#[derive(Default)]
pub(super) struct Answer {
    pieces: Pieces,
    /// The item that is being written.
    open: Option<String>,
    /// What stands there of it.
    said: String,
    /// The connection broke while it was written.
    broke: bool,
}
impl Answer {
    /// Codex has lost the connection and tries again.
    pub fn broke(&mut self) {
        self.broke = self.open.is_some()
    }
    pub fn delta(&mut self, item: &str, text: &str, out: &mut dyn Sink) {
        if text.is_empty() {
            return;
        }
        let again = std::mem::take(&mut self.broke);
        if self.open.is_some() && !self.writes(item) {
            if let Some(fence) = open_fence(&self.said) {
                out.push(&self.pieces.next(&format!("\n{fence}")))
            }
            self.pieces.split();
            if again {
                for part in ["", AGAIN, ""] {
                    out.event(Event::Remark(part.into()))
                }
            }
            self.open = None;
        }
        if self.open.is_none() {
            self.open = Some(item.into());
            self.said.clear()
        }
        self.said.push_str(text);
        out.push(&self.pieces.next(text));
    }
    /// `text` is the whole item. One that did not come in pieces is shown now.
    pub fn done(&mut self, item: &str, text: &str, out: &mut dyn Sink) {
        // A retry can arrive whole. Treat its first words just like a delta,
        // closing any fence in the abandoned item before showing the retry.
        if self.broke && !self.writes(item) {
            self.delta(item, text, out)
        }
        if self.writes(item) {
            // The final snapshot may contain a tail that never streamed.
            if let Some(rest) = text.strip_prefix(&self.said)
                && !rest.is_empty()
            {
                out.push(&self.pieces.next(rest))
            }
            (self.open, self.broke) = (None, false)
        } else {
            self.pieces.split();
            out.push(&self.pieces.next(text));
        }
        out.push(&self.pieces.next("\n"));
        self.pieces.split();
    }
    fn writes(&self, item: &str) -> bool {
        self.open.as_deref() == Some(item)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::subscription::{codex_stop::tests::conn, window::Window};

    /// Recorded: the stream broke in the middle of an answer.
    const BROKEN: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/subscription/codex_answer/broken.txt"
    );

    #[test]
    fn a_codex_completion_fills_only_the_missing_tail_of_its_own_item() {
        for (final_text, expected) in [
            ("İlk söz ve son.", "İlk söz ve son.\n"),
            ("İlk söz", "İlk söz\n"),
            ("Changed", "İlk söz\n"),
        ] {
            let (mut answer, mut window) = (Answer::default(), Window::new());
            answer.delta("a", "İlk söz", &mut window);
            answer.done("a", final_text, &mut window);
            assert_eq!(window.said, expected);
        }
    }

    #[test]
    fn a_whole_retry_closes_the_interrupted_codex_code_block() {
        let (mut answer, mut window) = (Answer::default(), Window::new());
        answer.delta("a", "```rust\nfn a() {", &mut window);
        answer.broke();
        answer.done("b", "Yeni", &mut window);
        answer.delta("c", "Son", &mut window);
        assert_eq!(
            window.said,
            format!("```rust\nfn a() {{\n```[{AGAIN}]\n\nYeni\n\nSon")
        );
    }

    #[test]
    fn an_answer_that_codex_writes_again_does_not_stand_glued_behind_its_first_half() {
        let mut codex = conn(&format!("read ask; cat '{BROKEN}'; read end"));
        let mut window = Window::new();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(
            window.said,
            format!("Merhaba, bu yanıt ik[{AGAIN}]\n\nMerhaba, bu yanıt iki kez yazılmamalı.\n")
        );
    }

    #[test]
    fn a_whole_message_between_the_pieces_of_another_is_shown_and_breaks_nothing() {
        let (mut answer, mut window) = (Answer::default(), Window::new());
        answer.delta("a", "Bir", &mut window);
        answer.done("b", "Ara mesaj", &mut window);
        answer.delta("a", "iki", &mut window);
        answer.done("a", "Biriki", &mut window);
        assert_eq!(window.said, "Bir\n\nAra mesaj\n\niki\n");
    }

    #[test]
    fn an_answer_that_begins_again_does_not_stand_in_the_code_of_the_first_one() {
        for (half, end) in [
            ("```rust\nfn a() {", "\n```"),
            ("````md\n```\na\n```", "\n````"),
            ("```\na\n```\nsonra", ""),
            ("a ``` b", ""),
        ] {
            let (mut answer, mut window) = (Answer::default(), Window::new());
            answer.delta("a", half, &mut window);
            answer.broke();
            answer.delta("b", "Yeni", &mut window);
            assert_eq!(window.said, format!("{half}{end}[{AGAIN}]\n\nYeni"));
        }
    }

    /// Recorded: Codex also drops the item it writes when a message comes into the answer.
    #[test]
    fn a_message_into_a_half_written_answer_is_no_broken_connection() {
        let lines = r#"{"id":5,"result":{"turn":{"id":"t2"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"d","turnId":"t2","itemId":"m2","delta":"```\nbir"}}
{"method":"item/completed","params":{"item":{"type":"userMessage","id":"u"},"threadId":"d","turnId":"t2"}}
{"method":"item/agentMessage/delta","params":{"threadId":"d","turnId":"t2","itemId":"m3","delta":"Mesajının yanıtı."}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t2","status":"completed"}}}"#;
        let mut codex = conn(&format!("read ask; printf '%s\\n' '{lines}'; read end"));
        let mut window = Window::new();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.said, "```\nbir\n```\n\nMesajının yanıtı.");
    }
}
