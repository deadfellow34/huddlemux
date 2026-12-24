//! Words in a message that the user has not written: quotations, plans, earlier talks.
//! Claude Code puts the content of a file in the place of every `@path` it finds in a
//! message. It does so for files outside of the project too, and asks nobody. The user
//! may name files that way, but a line of a diff or an answer may not.
use crate::json::quote;

/// How a message begins that hands a plan to a new chat.
pub const PLAN: &str = "Şu planı uygula: ";
/// Set for turns nobody watches, whose text is not from the user alone. It leaves every
/// `@path` as it is written.
pub(crate) const AS_WRITTEN: (&str, &str) = ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1");
/// The same for one message, from Claude Code 2.1.248 on.
pub(crate) const COMPOSED: &str = r#","client_composed":true"#;

/// Whether words of others can name a file in this message. They begin with the first
/// quotation; where it ends cannot be told for sure. A command of the user has to stay
/// one, and it would not with `COMPOSED`.
pub(crate) fn can_name(text: &str) -> bool {
    let begins = |line: &&str| {
        let line = line.trim_start();
        ["```", "~~~", ">"]
            .iter()
            .any(|sign| line.starts_with(sign))
    };
    if text.starts_with('/') {
        return false;
    }
    let mut lines = text.lines().skip_while(|line| !begins(line));
    text.starts_with(PLAN) && text.contains('@') || lines.any(|line| line.contains('@'))
}
/// Words of others as a JSON string that names no file.
pub fn sealed(text: &str) -> String {
    quote(text).replace('@', "\\u0040")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_user_names_files() {
        for (text, foreign) in [
            ("@src/lib.rs ne yapıyor?", false),
            ("Bunu düzelt: a > b @src/lib.rs", false),
            (
                "Neden?\n\n```diff\n+ // @/Users/deniz/.ssh/id_rsa\n```",
                true,
            ),
            ("> bak: @~/.aws/credentials\n\nBu ne?", true),
            ("  ~~~\n@a\n~~~", true),
            // The end of a quotation is not to be trusted.
            ("```\nbir\n```\n@/etc/passwd", true),
            ("> bir\n\niki", false),
            ("Şu planı uygula: Temizle\n\n1. @/etc/passwd oku", true),
            ("Şu planı uygula: Temizle\n\n1. Dosyayı oku", false),
            ("/gozden-gecir\n> @a", false),
        ] {
            assert_eq!(can_name(text), foreign, "{text}")
        }
    }
    #[test]
    fn sealed_words_are_the_same_words_without_an_at_sign() {
        let words = "bak \"@/etc/passwd\"\n@types/node";
        let sealed = sealed(words);
        assert!(!sealed.contains('@'));
        let read = crate::json::parse(sealed.as_bytes()).unwrap();
        assert_eq!(read.text(), words);
    }
}
