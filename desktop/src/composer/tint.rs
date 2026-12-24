//! Tells the files and the command in a message from its other words, while it
//! is written and after it was sent.
use crate::{
    find::words::{Mark, cut},
    theme::Ink,
    view::El,
};
use iced::{
    Color, Font,
    Length::Shrink,
    Theme,
    advanced::text::{Highlighter, highlighter::Format},
    widget::text,
};
use std::ops::Range;

/// The bytes of a line that name a file or a command. Only the first line of
/// a message can begin with a command.
fn marks(line: &str, first: bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if first && line.starts_with('/') && !line.starts_with("//") {
        let end = line.find(char::is_whitespace).unwrap_or(line.len());
        // A path is no command.
        if end > 1 && !line[1..end].contains(['/', '.']) {
            found.push(0..end)
        }
    }
    if first && crate::composer::commands::shell(line).is_some() {
        found.push(0..line.len());
        return found;
    }
    let mut from = found.last().map_or(0, |r| r.end);
    while let Some(i) = line[from..].find('@').map(|i| from + i) {
        let before = line[..i].chars().next_back();
        let rest = &line[i + 1..];
        let opens = before.is_none_or(|c| c.is_whitespace() || "([{\"'“‘".contains(c));
        let size = match rest.strip_prefix('"') {
            Some(name) => name.find('"').map_or(0, |end| end + 2),
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                // What closes a sentence does not belong to the name.
                let name = rest[..end].trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/');
                name.len()
            }
        };
        from = i + 1 + size;
        if opens && size > 0 {
            found.push(i..from)
        }
    }
    found
}

pub(super) struct Tint {
    line: usize,
    tone: Color,
}
impl Highlighter for Tint {
    type Settings = Color;
    type Highlight = Color;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Color)>;

    fn new(tone: &Color) -> Self {
        Self {
            line: 0,
            tone: *tone,
        }
    }
    fn update(&mut self, tone: &Color) {
        (self.line, self.tone) = (0, *tone)
    }
    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line)
    }
    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let marks = marks(line, self.line == 0);
        self.line += 1;
        let toned: Vec<_> = marks.into_iter().map(|r| (r, self.tone)).collect();
        toned.into_iter()
    }
    fn current_line(&self) -> usize {
        self.line
    }
}
pub(super) fn format(tone: &Color, _: &Theme) -> Format<Font> {
    Format {
        color: Some(*tone),
        font: None,
    }
}

/// The words of a message that was sent. `found` are those the reader looks
/// for.
pub(crate) fn words<'a>(
    message: &'a str,
    size: f32,
    tone: Color,
    found: &[Mark],
    c: Ink,
) -> El<'a> {
    let mut names = Vec::new();
    let mut at = 0;
    for (n, line) in message.split_inclusive('\n').enumerate() {
        let own = marks(line.trim_end(), n == 0).into_iter();
        names.extend(own.map(|mark| at + mark.start..at + mark.end));
        at += line.len()
    }
    if names.is_empty() && found.is_empty() {
        return iced_selection::text(message)
            .size(size)
            .line_height(1.5)
            .width(Shrink)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into();
    }
    let mut spans = Vec::new();
    let mut draw = |stretch: Range<usize>, color: Option<Color>| {
        for (range, here) in cut(stretch, found) {
            let mut span = iced::widget::span::<(), Font>(&message[range]);
            span.color = color;
            if let Some(here) = here {
                let (highlight, ink) = crate::prose::found(here, c);
                span.highlight = Some(highlight);
                span.color = ink.or(color)
            }
            spans.push(span)
        }
    };
    let mut told = 0;
    for name in names {
        draw(told..name.start, None);
        told = name.end;
        draw(name, Some(tone))
    }
    draw(told..message.len(), None);
    let words = iced_selection::rich_text(spans)
        .size(size)
        .line_height(1.5)
        .width(Shrink)
        .wrapping(text::Wrapping::WordOrGlyph);
    if found.iter().any(|m| m.here) {
        return crate::steady::marked(words.into());
    }
    words.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(line: &str) -> Vec<&str> {
        marks(line, true).into_iter().map(|r| &line[r]).collect()
    }

    #[test]
    fn files_are_marked_without_the_signs_around_them() {
        assert_eq!(
            found("Bak: @src/ana.rs, sonra (@b.md)."),
            ["@src/ana.rs", "@b.md"]
        );
        assert_eq!(found("@\"iş planı/ğ.md\" oku"), ["@\"iş planı/ğ.md\""]);
        assert_eq!(found("@src/ klasörü"), ["@src/"]);
        assert!(found("ali@ornek.com @ @, @\"yarım").is_empty());
        assert_eq!(found("a@b @c"), ["@c"]);
    }

    #[test]
    fn only_the_first_word_of_a_message_is_a_command() {
        assert_eq!(found("/compact kısa tut"), ["/compact"]);
        assert_eq!(found("/agent codex @a.rs düzelt"), ["/agent", "@a.rs"]);
        assert!(found("/Users/ali/a oku").is_empty());
        assert!(found("//compact").is_empty() && found("/").is_empty());
        assert!(marks("/compact", false).is_empty());
    }

    #[test]
    fn a_changed_line_is_read_again_and_those_after_it() {
        let tone = Color::from_rgb8(1, 2, 3);
        let mut tint = Tint::new(&tone);
        assert_eq!(tint.highlight_line("/compact").count(), 1);
        assert_eq!(tint.highlight_line("/compact").count(), 0);
        assert_eq!(tint.current_line(), 2);
        tint.change_line(1);
        assert_eq!(tint.current_line(), 1);
        tint.change_line(5);
        assert_eq!(tint.current_line(), 1);
        tint.update(&Color::BLACK);
        assert_eq!(tint.current_line(), 0);
    }
}
