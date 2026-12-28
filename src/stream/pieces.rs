//! Providers hand an answer over in pieces: text, a tool call, text again. A
//! blank line belongs between two pieces, and no provider sends one.
use std::borrow::Cow;

#[derive(Default)]
pub(crate) struct Pieces {
    /// Line breaks at the end of what was written, at most two. None before
    /// the first text.
    end: Option<usize>,
    split: bool,
}
impl Pieces {
    /// The text that follows is a piece of its own.
    pub fn split(&mut self) {
        self.split = self.end.is_some()
    }
    /// The next text, with the line breaks it needs in front.
    pub fn next<'a>(&mut self, text: &'a str) -> Cow<'a, str> {
        if text.is_empty() {
            return text.into();
        }
        let own = text.len() - text.trim_start_matches('\n').len();
        let missing = match (std::mem::take(&mut self.split), self.end) {
            (true, Some(end)) => 2_usize.saturating_sub(end + own),
            _ => 0,
        };
        let tail = text.len() - text.trim_end_matches('\n').len();
        let before = if tail == text.len() {
            self.end.unwrap_or(0) + missing
        } else {
            0
        };
        self.end = Some((before + tail).min(2));
        match missing {
            0 => text.into(),
            n => format!("{}{text}", "\n".repeat(n)).into(),
        }
    }
}
/// The sign that ends a block of code which `text` leaves open. Without it the block would
/// take in all that follows.
pub(crate) fn open_fence(text: &str) -> Option<&str> {
    let mut open = None::<&str>;
    for line in text.lines().map(str::trim) {
        let sign = line.chars().next().filter(|c| matches!(c, '`' | '~'));
        let long = sign.map_or(0, |c| line.len() - line.trim_start_matches(c).len());
        match open {
            None if long >= 3 => open = Some(&line[..long]),
            Some(fence) if line.len() == long && line.starts_with(fence) => open = None,
            _ => (),
        }
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` stands for a split.
    fn put_together(texts: &[&str]) -> String {
        let mut pieces = Pieces::default();
        let mut all = String::new();
        for text in texts {
            match *text {
                "|" => pieces.split(),
                text => all.push_str(&pieces.next(text)),
            }
        }
        all
    }

    #[test]
    fn pieces_are_one_blank_line_apart() {
        for (texts, all) in [
            (&["a", "b"][..], "ab"),
            (&["a", "|", "b"], "a\n\nb"),
            (&["|", "a", "|", "|", "b", "c"], "a\n\nbc"),
            (&["a\n", "|", "b"], "a\n\nb"),
            (&["a", "|", "\nb"], "a\n\nb"),
            (&["a\n\n", "|", "b"], "a\n\nb"),
            (&["a", "\n", "|", "b"], "a\n\nb"),
            (&["a", "|", "\n", "b"], "a\n\nb"),
            (&["a", "|", "\n\n\nb"], "a\n\n\nb"),
            (&["a", "|", "", "b"], "a\n\nb"),
        ] {
            assert_eq!(put_together(texts), all, "{texts:?}");
        }
    }

    #[test]
    fn only_a_block_of_code_that_is_open_has_to_end() {
        for (text, sign) in [
            ("bir iki", None),
            ("```rust\nfn a() {", Some("```")),
            ("```\na\n```\nsonra", None),
            ("````md\n```\na\n```\n", Some("````")),
            ("~~~\n```", Some("~~~")),
            ("a `b` ve ``c", None),
        ] {
            assert_eq!(open_fence(text), sign, "{text}")
        }
    }
}
