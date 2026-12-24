//! Plan mode of Codex: whether it has one, and the plan that a turn writes.
use crate::{
    json::{self, Value},
    stream::{detail::head, proposal},
};

pub(super) const MISSING: &str = "Kurulu Codex sürümü plan modunu desteklemiyor. Codex’i güncelle ya da plan modunu kapatıp yeniden gönder.";
pub(super) const SILENT: &str =
    "Codex plan modunu destekleyip desteklemediğini söylemedi. Biraz sonra yeniden gönder.";

/// Reads the reply to `collaborationMode/list`. An older Codex answers with an error.
pub(super) fn offered(line: &[u8]) -> bool {
    let plans = |mode: &Value<'_>| mode["mode"].text() == "plan";
    json::parse(line).is_some_and(|v| v["result"]["data"].items().iter().any(plans))
}

/// More than a window shows, so that it can say what is missing.
const ROOM: usize = 80 * 1024;

#[derive(Default)]
pub(super) struct Draft {
    item: String,
    text: String,
}
impl Draft {
    /// The plan when it is finished. What stands in the finished item counts. The
    /// pieces can differ from it and only fill in for an empty one.
    pub(super) fn read(&mut self, method: &str, p: &Value<'_>) -> Option<String> {
        let item = &p["item"];
        match method {
            "item/plan/delta" => {
                if self.item != p["itemId"].text() {
                    self.item = p["itemId"].text().into();
                    self.text.clear()
                }
                let room = ROOM.saturating_sub(self.text.len());
                self.text += head(p["delta"].text(), room);
                None
            }
            "item/completed" if item["type"].text() == "plan" => {
                let draft = std::mem::take(self);
                let pieces = || proposal(&draft.text).filter(|_| draft.item == item["id"].text());
                proposal(item["text"].text()).or_else(pieces)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(draft: &mut Draft, method: &str, params: &str) -> Option<String> {
        draft.read(method, &json::parse(params.as_bytes()).unwrap())
    }
    fn piece(draft: &mut Draft, item: &str, text: &str) {
        let params = format!(r#"{{"itemId":"{item}","delta":{}}}"#, json::quote(text));
        assert_eq!(read(draft, "item/plan/delta", &params), None);
    }
    fn done(draft: &mut Draft, item: &str, text: &str) -> Option<String> {
        let text = json::quote(text);
        let params = format!(r#"{{"item":{{"type":"plan","id":"{item}","text":{text}}}}}"#);
        read(draft, "item/completed", &params)
    }

    #[test]
    fn the_finished_plan_counts_and_the_pieces_only_fill_in() {
        let mut draft = Draft::default();
        piece(&mut draft, "a", "# Taslak\n");
        piece(&mut draft, "a", "1. Bir");
        assert_eq!(done(&mut draft, "a", "# Plan").as_deref(), Some("# Plan"));
        piece(&mut draft, "b", "# Eski");
        piece(&mut draft, "c", "# Yeni\n");
        piece(&mut draft, "c", "1. İki");
        let whole = done(&mut draft, "c", " \n");
        assert_eq!(whole.as_deref(), Some("# Yeni\n1. İki"));
        // Nothing of one plan is taken for another.
        piece(&mut draft, "d", "# Dört");
        assert_eq!(done(&mut draft, "e", ""), None);
        let other = r#"{"item":{"type":"agentMessage","id":"f","text":"Merhaba"}}"#;
        assert_eq!(read(&mut draft, "item/completed", other), None);
    }

    #[test]
    fn pieces_take_no_more_room_than_a_plan_can_have() {
        let mut draft = Draft::default();
        for _ in 0..40 {
            piece(&mut draft, "a", &"ğ".repeat(4096));
        }
        assert!(draft.text.len() <= ROOM);
        let plan = done(&mut draft, "a", "").unwrap();
        assert!(plan.len() <= 64 * 1024 && plan.contains("gösterilemiyor"));
    }

    #[test]
    fn plan_mode_is_offered_only_by_a_codex_that_lists_it() {
        for (line, plans) in [
            (
                r#"{"id":"x","result":{"data":[{"name":"Plan","mode":"plan"},{"name":"Default","mode":"default"}]}}"#,
                true,
            ),
            (
                r#"{"id":"x","result":{"data":[{"name":"Default","mode":"default"}]}}"#,
                false,
            ),
            (
                r#"{"id":"x","error":{"code":-32601,"message":"Method not found"}}"#,
                false,
            ),
            ("nonsense", false),
        ] {
            assert_eq!(offered(line.as_bytes()), plans, "{line}");
        }
    }
}
