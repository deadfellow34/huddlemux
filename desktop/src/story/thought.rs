//! What an assistant shares of its thinking. Only the thought that is still being thought lies
//! open. An earlier one is a line with its first words, which opens it.
use super::{Kind, Piece, step::pressed};
use crate::{
    app::{Doc, Msg},
    fit::raw,
    theme::Ink,
    turn::Attempt,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    widget::{column, row},
};

const HEIGHT: f32 = 24.;

/// Its first words, without the signs of Markdown around them.
fn first(text: &str) -> &str {
    let sign = |c: char| c.is_whitespace() || matches!(c, '*' | '#' | '`' | '_' | '>');
    let lines = text.lines().map(|line| line.trim_matches(sign));
    lines
        .into_iter()
        .find(|line| !line.is_empty())
        .unwrap_or("")
}
impl Doc {
    /// Nothing has come after this thought yet.
    pub(super) fn thinks(&self, a: &Attempt, n: usize) -> bool {
        a.end.is_none() && self.newest(n)
    }
    /// The user has pressed the line of a thought.
    pub(crate) fn turn_thought(&mut self, n: usize) {
        if let Some(piece) = self.pieces.get_mut(n).filter(|p| p.kind == Kind::Thought) {
            piece.open = !piece.open
        }
    }
}
/// The line of a thought that is over, and below it all of it when it is open. `key`: that of
/// its message.
pub(super) fn line<'a>(key: u64, n: usize, piece: &'a Piece, whole: El<'a>, c: Ink) -> El<'a> {
    let first = (!piece.open).then(|| {
        let words = raw(first(&piece.text)).size(13.).color(c.muted);
        row![small("·", c.muted), words].spacing(6).align_y(Center)
    });
    let sign = glyph(if piece.open { "down" } else { "next" }, c.muted, 13.);
    let words = row![small("Düşündü", c.muted), first, sign]
        .spacing(6)
        .align_y(Center)
        .height(HEIGHT);
    let head = pressed(words, 0., Msg::Thought(key, n));
    match piece.open {
        true => column![head, whole].spacing(6).into(),
        false => head,
    }
}

#[cfg(test)]
mod tests {
    use super::first;

    #[test]
    fn the_line_says_the_first_words() {
        for (text, words) in [
            ("**Raporu incelemek**\n\nRapor …", "Raporu incelemek"),
            ("\n\n## Plan\nOku", "Plan"),
            (
                "Önce `main.rs` okunmalı.\nSonra",
                "Önce `main.rs` okunmalı.",
            ),
            ("  ", ""),
        ] {
            assert_eq!(first(text), words);
        }
    }
}
