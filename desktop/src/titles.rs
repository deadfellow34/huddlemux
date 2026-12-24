//! Models by the name people use for them. The complete one stays in tips and in the
//! details, because a command takes that.
use huddlemux_core::catalog::newest;

/// "claude-opus-5-6" is Opus 5.6 and "gpt-6.3-codex" is GPT-6.3 Codex. A name of
/// another form stays as it is.
pub fn model(id: &str) -> String {
    let family = newest(id).then(|| capital(id)).flatten();
    family
        .or_else(|| claude(id))
        .or_else(|| gpt(id))
        .unwrap_or_else(|| id.to_owned())
}
fn claude(id: &str) -> Option<String> {
    let mut parts = id.strip_prefix("claude-")?.split('-');
    let family = capital(parts.next()?)?;
    let mut version = Vec::new();
    for part in parts {
        let number = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        match part.len() {
            _ if !number => return None,
            1 | 2 if version.len() < 2 => version.push(part),
            // The day of a snapshot ends the name.
            8 => break,
            _ => return None,
        }
    }
    (!version.is_empty()).then(|| format!("{family} {}", version.join(".")))
}
fn gpt(id: &str) -> Option<String> {
    let mut parts = id.strip_prefix("gpt-")?.split('-');
    let version = parts.next()?;
    if !version.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut name = format!("GPT-{version}");
    for part in parts {
        name.push(' ');
        name.push_str(&capital(part)?)
    }
    Some(name)
}
/// A word of small letters with a capital at its front.
fn capital(word: &str) -> Option<String> {
    let plain = !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase());
    plain.then(|| word[..1].to_ascii_uppercase() + &word[1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_forms_become_names_and_others_stay() {
        for (id, name) in [
            ("claude-opus-5-6", "Opus 5.6"),
            ("claude-haiku-5-5-20261001", "Haiku 5.5"),
            ("claude-fable-5", "Fable 5"),
            ("gpt-6.3-codex", "GPT-6.3 Codex"),
            ("gpt-6.3-codex-mini", "GPT-6.3 Codex Mini"),
            ("gpt-6.3", "GPT-6.3"),
            ("opus", "Opus"),
        ] {
            assert_eq!(model(id), name)
        }
        for id in [
            "",
            "auto",
            "opusplan",
            "claude-",
            "claude-opus",
            "claude-3-5-sonnet-20241022",
            "claude-opus-5-6[1m]",
            "gpt-",
            "gpt-oss-120b",
            "o5-pro",
            "gemini-3.5-pro",
            "anthropic/claude-opus-5-6",
        ] {
            assert_eq!(model(id), id)
        }
    }
}
