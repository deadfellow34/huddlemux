//! Claude Code can have another model write the answer: the safety check has refused the
//! message, or the chosen model is overloaded or cannot be used. Codex: `codex_model`.
use super::shown;
use crate::{failure::Failure, json::Value};

const OTHER: &str = "Bu yanıt başka bir modelden geliyor";
/// So many letters of the name of a model are shown.
const NAME: usize = 60;

/// Whether a notice says that another model answers.
pub(super) fn told(notice: &str) -> bool {
    notice.contains(OTHER)
}
pub(super) fn read(line: &Value<'_>) -> Option<String> {
    let refused = match line["subtype"].text() {
        "model_refusal_fallback" => true,
        "model_fallback" | "model_consent_fallback" => false,
        _ => return None,
    };
    let other = match &*shown(line["fallback_model"].text(), NAME) {
        "" => OTHER.into(),
        model => format!("{OTHER}: {model}"),
    };
    Some(if refused {
        let why = Failure::refused(line["api_refusal_category"].text());
        format!("{} {other}", why.message())
    } else {
        other
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::subscription::window::{DONE, claude};

    #[test]
    fn another_model_that_writes_the_answer_is_told_with_the_reason() {
        let other = "Bu yanıt başka bir modelden geliyor";
        for (line, says) in [
            (
                r#"{"type":"system","subtype":"model_refusal_fallback","original_model":"claude-a","fallback_model":"claude-b","api_refusal_category":"cyber","session_id":"d"}"#,
                format!(
                    "Güvenlik denetimi isteği siber güvenlik konusu sayıp durdurdu. {other}: claude-b"
                ),
            ),
            (
                r#"{"type":"system","subtype":"model_fallback","fallback_model":"claude-b","session_id":"d"}"#,
                format!("{other}: claude-b"),
            ),
            (
                r#"{"type":"system","subtype":"model_consent_fallback","session_id":"d"}"#,
                other.to_owned(),
            ),
        ] {
            let (result, window) = claude(&[line, DONE]);
            assert!(result.is_ok());
            assert_eq!(window.told, [&*says]);
            assert!(told(&says));
        }
    }
}
