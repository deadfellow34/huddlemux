//! Search one already authorized history page. No message or other page
//! metadata is sent back apart from a bounded match or a continuation.
use super::{Reply, quote};

pub(super) fn result(page: Reply, query: &str) -> String {
    let query = crate::archive::fold(query);
    for msg in page.messages.iter().rev() {
        let text = if msg.user {
            crate::handoff::own(&msg.text)
        } else {
            &msg.text
        };
        for line in text.lines().rev() {
            let folded = crate::archive::fold(line);
            if let Some(at) = folded.rfind(&query) {
                // Turkish İ changes byte length when folded. Map character
                // positions back to the original line to preserve case.
                let start = folded[..at].chars().count().saturating_sub(24);
                let end = folded[..at + query.len()].chars().count() + 72;
                let snippet = line
                    .chars()
                    .skip(start)
                    .take(end - start)
                    .collect::<String>();
                return format!(r#"{{"snippet":{}}}"#, quote(&snippet));
            }
        }
    }
    format!(r#"{{"older":{}}}"#, quote(&page.older))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returns_only_a_short_matching_line_or_cursor() {
        let page = Reply {
            messages: vec![crate::chat::Message {
                text: format!(
                    "unrelated\n{}LİMAN{}\nprivate",
                    "ş".repeat(500),
                    "ö".repeat(500)
                ),
                ..Default::default()
            }],
            older: "cursor".into(),
            ..Default::default()
        };
        let reply = result(page.clone(), "liman");
        assert!(reply.contains("LİMAN") && reply.chars().count() < 130);
        assert!(!reply.contains("private") && !reply.contains("unrelated"));
        assert_eq!(result(page, "nothing"), r#"{"older":"cursor"}"#);
    }
}
