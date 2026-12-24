//! What keeps a text from being sent to an API: a word or a value that looks
//! like a secret, or a character that nobody sees.
use super::super::likely_secret;
use crate::stream::{unseen, visible};
use std::path::{Component, Path};

/// Words that stand beside a password or a key.
const WORDS: [&str; 9] = [
    "bearer ",
    "authorization",
    "cookie",
    "private key",
    "secret",
    "access_token",
    "password",
    "api_key",
    "api-key",
];
/// What keeps a text from being sent to an API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Doubt {
    Word(&'static str),
    Key,
    Unseen(char),
}
impl Doubt {
    fn of(s: &str) -> Option<Self> {
        let low = s.to_ascii_lowercase();
        // `task-` and `disk-` are words. A key does not follow a letter.
        let starts = |(at, _): (usize, &str)| !low[..at].ends_with(char::is_alphanumeric);
        if let Some(word) = WORDS.into_iter().find(|word| low.contains(word)) {
            return Some(Self::Word(word.trim_end()));
        }
        if likely_secret(s) || low.contains("ghp_") || low.match_indices("sk-").any(starts) {
            return Some(Self::Key);
        }
        if visible(s) == s {
            return None;
        }
        let odd = s.chars().find(|c| *c != '\n' && unseen(*c));
        Some(Self::Unseen(odd.unwrap_or('\u{fe0f}')))
    }
    /// The same for lines of code, which begin with tabs in some languages.
    pub fn of_line(s: &str) -> Option<Self> {
        Self::of(&s.replace('\t', " "))
    }
    /// Names what was found, never the value beside it. `place`: "Metinde".
    pub fn told(self, place: &str) -> String {
        let what = match self {
            Self::Word(word) => format!("“{word}” geçiyor. Parola ya da anahtar olabilir,"),
            Self::Key => "anahtara benzeyen bir değer var,".into(),
            Self::Unseen(c) => format!("görünmeyen bir karakter var (U+{:04X}),", c as u32),
        };
        format!("{place} {what} bu yüzden API’ye gönderilmedi. O kısmı çıkarıp yeniden dene.")
    }
}
pub fn safe(s: &str) -> bool {
    Doubt::of(s).is_none()
}
/// Lines of this file may be shown to an API. Hidden files and keys are out.
pub fn open_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let keys = [
        ".pem",
        ".key",
        ".pfx",
        "id_rsa",
        "id_ed25519",
        "credentials.json",
    ];
    let plain =
        |x: Component| matches!(x, Component::Normal(n) if !n.to_string_lossy().starts_with('.'));
    Path::new(name).components().all(plain) && !keys.iter().any(|end| low.ends_with(end))
}
/// The first of these lines that may not be sent, and why.
pub(super) fn doubtful(lines: &[&str]) -> Option<(usize, Doubt)> {
    let mut all = lines.iter().enumerate();
    all.find_map(|(n, line)| Some((n, Doubt::of_line(line)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_what_it_found_and_never_the_value() {
        let told = |s: &str| Doubt::of_line(s).map(|doubt| doubt.told("Metinde"));
        assert_eq!(told("a\tb\nc"), None);
        for (text, words) in [
            ("Password: gizli-123", "“password” geçiyor"),
            ("x = sk-gizli-123", "anahtara benzeyen"),
            ("a\u{200b}b", "(U+200B)"),
            ("a\u{1b}[0m", "(U+001B)"),
        ] {
            let said = told(text).unwrap();
            assert!(
                said.contains(words) && !said.contains("gizli-123"),
                "{said}"
            );
        }
    }
}
