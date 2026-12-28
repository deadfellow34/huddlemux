//! A message with quotes, taken apart again for the assistant after the next one.
use super::{HEADER, NOTE, note::missing, open, read, summary};

pub struct Carried<'a> {
    pub quotes: Vec<(bool, String)>,
    /// How many messages the note says are missing, and whether there are even more.
    pub missed: usize,
    pub older: bool,
    /// What the user wrote to go with them. A draft can still be without it.
    pub words: &'a str,
}
/// None for a message without quotes.
pub fn carried(text: &str) -> Option<Carried<'_>> {
    // The line before the words has lost its end when there are none and it was sent.
    let bare = || {
        let whole = text.starts_with(HEADER).then(|| format!("{text}\n"))?;
        let (rows, words) = open(&whole, true)?;
        words.is_empty().then_some((rows, ""))
    };
    let (rows, words) = open(text, true).or_else(bare)?;
    let note = rows.iter().find_map(|(user, row)| match user {
        true => None,
        false => row.strip_prefix(NOTE),
    });
    let (missed, older) = note.map_or((0, false), missing);
    Some(Carried {
        quotes: own_words(rows),
        missed,
        older,
        words,
    })
}
/// The quotes as somebody said them.
pub(super) fn own_words(mut rows: Vec<(bool, String)>) -> Vec<(bool, String)> {
    // Nobody has said it in the conversation.
    rows.retain(|(user, row)| *user || !row.starts_with(NOTE));
    for (user, row) in &mut rows {
        if *user && let Some((_, request)) = read(row) {
            *row = request.to_owned();
        }
    }
    rows
}
/// How many messages these are. A summary can stand in several quotes.
pub fn messages(rows: &[(bool, String)]) -> usize {
    summary::written(rows.len(), &|i| (rows[i].0, &rows[i].1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connection::Connection, handoff::Transfer};

    #[test]
    fn a_draft_with_quotes_tells_how_many_messages_are_missing() {
        let rows = [(true, "3 dosya, en az bir test"), (false, "Oldu")];
        for (missed, older) in [(0, false), (0, true), (7, false), (7, true)] {
            let to = Connection::Codex;
            let mut change = Transfer::preview(to, String::new(), None, 0, 2, |i| rows[i]);
            (change.missed, change.older) = (missed, older);
            change.rebuild();
            for words in ["", "Devam"] {
                let draft = format!("{}{words}", change.prefix);
                let told = carried(&draft).unwrap();
                assert_eq!((told.missed, told.older), (missed, older));
                assert_eq!((messages(&told.quotes), told.words), (2, words));
                assert_eq!(told.quotes[1], (false, "Oldu".to_owned()));
            }
            let sent = carried(change.prefix.trim()).unwrap();
            assert_eq!((sent.quotes.len(), sent.words), (2, ""));
        }
        assert!(carried("Devam").is_none());
    }
}
