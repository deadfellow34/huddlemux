//! What another assistant may read of a message.
use crate::secrets::{MARK, boundary, mask};
use std::borrow::Cow;

/// Fewer words around something hidden say nothing about the work.
const WORDS: usize = 3;

/// The words of a message with what signs somebody in hidden. None if hardly more than
/// that would be left.
pub fn shared(text: &str) -> Option<Cow<'_, str>> {
    if text.contains('\x1b') {
        // Orders to a terminal say nothing, and could stand in the middle of a key.
        let words = shared(&crate::jobs::bare(text))?.into_owned();
        return Some(Cow::Owned(words));
    }
    let told = joined(spoken(text));
    // Most messages stay as they are, without a copy.
    let safe = match mask(&told) {
        Cow::Owned(safe) => Cow::Owned(safe),
        Cow::Borrowed(_) => told,
    };
    let said = |word: &&str| word.contains(char::is_alphanumeric);
    let hidden = safe.contains(MARK);
    let around = safe.replace(MARK, " ");
    let words = around.split_whitespace().filter(said).take(WORDS).count();
    let least = if hidden { WORDS } else { 1 };
    (words >= least || !hidden && !safe.trim().is_empty()).then_some(safe)
}

/// Without what an assistant thought, which some write into their answers. Whoever only
/// speaks of such a tag puts it in quotes and keeps it.
fn spoken(text: &str) -> Cow<'_, str> {
    const TAGS: [(&str, &str); 2] = [
        ("<think", "</think"),
        ("<redacted_thinking", "</redacted_thinking"),
    ];
    // The same places as in the text, because only ASCII letters change.
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    let mut from = 0;
    let next = |from: usize| {
        let all = TAGS.iter().filter_map(|(open, close)| {
            let at = lower[from..].find(open)?;
            Some((from + at, open.len(), *close))
        });
        all.min()
    };
    while let Some((start, open, close)) = next(from) {
        from = start + open;
        if text[..start].ends_with(['`', '"', '\'']) {
            continue;
        }
        out.push_str(&text[done..start]);
        let end = lower[from..].find(close).map(|at| from + at);
        let end = end.and_then(|at| Some(at + lower[at..].find('>')? + 1));
        done = end.unwrap_or(text.len());
        from = done;
    }
    if done == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// Without signs that nobody sees inside of a word. Some pages break long keys with them,
/// and then no half would look like a key.
fn joined(text: Cow<'_, str>) -> Cow<'_, str> {
    let unseen = |c: char| {
        matches!(
            c,
            '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
        )
    };
    if !text.contains(unseen) {
        return text;
    }
    let word =
        |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || "-_+/=.".contains(c));
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if !unseen(c) || !word(out.chars().next_back()) || !word(rest.peek().copied()) {
            out.push(c)
        }
    }
    Cow::Owned(out)
}

/// Nothing that somebody wrote is longer without a space.
const LONGEST: usize = 1024;

/// The beginning of a text in at most `limit` bytes. It ends between two words where it can,
/// so that no key is cut in half.
pub fn head(text: &str, limit: usize) -> &str {
    let end = boundary(text, limit);
    if end == text.len() {
        return text;
    }
    let word = text[..end].rfind(char::is_whitespace);
    let word = word.filter(|at| end - at <= LONGEST.min(limit / 2));
    &text[..word.unwrap_or(end)]
}
/// The end of a text in at most `limit` bytes. It begins between two words where it can.
fn tail(text: &str, limit: usize) -> &str {
    let mut start = text.len().saturating_sub(limit);
    while !text.is_char_boundary(start) {
        start += 1
    }
    let rest = &text[start..];
    if text[..start]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace)
    {
        return rest;
    }
    let word = rest.find(char::is_whitespace);
    let word = word.filter(|at| *at <= LONGEST.min(limit / 2));
    &rest[word.unwrap_or(0)..]
}
/// The beginning and the end of a text that has more than `most` bytes, with `gap` in the place
/// of what is left out between them.
pub fn ends<'a>(text: &'a str, most: usize, gap: &str) -> Cow<'a, str> {
    if text.len() <= most {
        return Cow::Borrowed(text);
    }
    let half = most.saturating_sub(gap.len()) / 2;
    let (first, last) = (head(text, half), tail(text, half));
    Cow::Owned(format!("{}{gap}{}", first.trim_end(), last.trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_hidden_and_a_message_that_is_nothing_else_stays_here() {
        for (text, told) in [
            (
                "Bak: https://docs.rs/iced ve disk-dolu",
                Some("Bak: https://docs.rs/iced ve disk-dolu"),
            ),
            (
                "Panel şifresi: hunter2, bununla gir",
                Some("Panel şifresi: [REDACTED], bununla gir"),
            ),
            (
                "hunter2 panelin şifresi olsun",
                Some("hunter2 panelin şifresi olsun"),
            ),
            ("password=PRIVATE", None),
            ("Karar: password=secret", None),
            ("Authorization: Bearer sample", None),
            ("ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456", None),
            // Colours of a terminal are no words, also in the middle of a key.
            (
                "Renkli \x1b[31mhata\x1b[0m var burada",
                Some("Renkli hata var burada"),
            ),
            (
                "Bunu kullan lütfen: sk-proj-12345\x1b[1m67890abcdefghijklmnop\x1b[0m",
                Some("Bunu kullan lütfen: [REDACTED]"),
            ),
            ("\x1b[2J", None),
            ("Tamam", Some("Tamam")),
            ("👍", Some("👍")),
            ("  ", None),
        ] {
            assert_eq!(shared(text).as_deref(), told, "{text}");
        }
    }
    #[test]
    fn thoughts_stay_here_and_words_about_them_go() {
        for (text, told) in [
            (
                "<thinking>Bunu gizle.</thinking>\nTestler geçti.",
                "\nTestler geçti.",
            ),
            (
                "Oldu. <Thinking a=\"1\">Bir <b>iki</THINKING > Bitti.",
                "Oldu.  Bitti.",
            ),
            (
                "<think>bir</think>İki<redacted_thinking>x</redacted_thinking> üç",
                "İki üç",
            ),
            ("Oldu.\n<thinking>Yarım kalan düşünce", "Oldu.\n"),
            (
                "`<thinking>` etiketini \"<thinking>\" gibi yaz",
                "`<thinking>` etiketini \"<thinking>\" gibi yaz",
            ),
            ("İşlem 🌍 <thinking>ı</thinking>ş", "İşlem 🌍 ş"),
        ] {
            assert_eq!(shared(text).as_deref(), Some(told), "{text}");
        }
        assert_eq!(shared("<thinking>Yalnızca düşünce</thinking>"), None);
    }
    #[test]
    fn a_key_with_unseen_signs_in_it_is_still_a_key() {
        let text = "Bunu kullan lütfen: sk-proj-12345\u{200b}67890abc\u{ad}defghijklmnop";
        assert_eq!(
            shared(text).as_deref(),
            Some("Bunu kullan lütfen: [REDACTED]")
        );
        // They hold an emoji together.
        let family = "Merhaba 👨\u{200d}👩\u{200d}👧";
        assert_eq!(shared(family).as_deref(), Some(family));
    }
    #[test]
    fn a_beginning_ends_between_two_words() {
        assert_eq!(head("bir iki üç", 100), "bir iki üç");
        assert_eq!(head("bir iki üç", 9), "bir iki");
        assert_eq!(head("İşlemİşlem", 4), "İş");
        let long = format!("a {}", "b".repeat(3000));
        assert_eq!(head(&long, 2500).len(), 2500);
        assert_eq!(head("bir", 0), "");
        // One word that fills nearly all of it is not given up for the space before it.
        assert_eq!(head(" abcdefgh", 8), " abcdefg");
    }
    #[test]
    fn of_a_long_text_the_beginning_and_the_end_stay() {
        assert_eq!(ends("bir iki üç", 12, "…"), "bir iki üç");
        assert_eq!(ends("bir iki üç dört beş", 15, "…"), "bir…beş");
        assert_eq!(ends("İşlemİşlem", 9, "…"), "İ…lem");
        // A line that begins just there keeps its first word.
        assert_eq!(
            ends("bir iki üç dört\nbeş altı", 23, "…"),
            "bir iki…beş altı"
        );
        assert_eq!(ends("bir iki", 0, "…"), "…");
    }
}
