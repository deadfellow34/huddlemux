//! Lines that somebody chooses for a question to an API. They are taken and
//! noted like the lines for a message, only that a line may go without a word.
use super::{Noting, view};
use crate::{
    app::{Msg, Tab},
    diff::{Between, Page},
    platform::Prefs,
    theme::Ink,
    view::El,
};
use huddlemux_core::git::opinion::Selection;
use iced::widget::text_editor::{Action, Content, Motion};
use std::ops::Range;

/// Longest question about one line, as the core takes it.
const MOST: usize = 512;

/// Chosen lines that follow each other. The question stands at the last one, so
/// they end at the line whose question is being written.
fn groups(s: &Selection, open: Option<usize>) -> Vec<Range<usize>> {
    let mut groups: Vec<Range<usize>> = Vec::new();
    for &i in s.notes.keys().filter(|&&i| i < s.lines.len()) {
        match groups.last_mut() {
            Some(last) if last.end == i && open != Some(i - 1) && joins(s, i - 1, i) => {
                last.end = i + 1
            }
            _ => groups.push(i..i + 1),
        }
    }
    groups
}
/// Whether the second line goes on with what is chosen above it.
fn joins(s: &Selection, above: usize, below: usize) -> bool {
    let silent = s.notes.get(&above).is_some_and(String::is_empty);
    silent && s.lines[above].path == s.lines[below].path
}
/// "3–5", as the lines are counted in the file.
fn about(s: &Selection, own: &Range<usize>) -> String {
    let (first, last) = (s.lines[own.start].number, s.lines[own.end - 1].number);
    match first == last {
        true => format!("Satır {first}"),
        false => format!("Satır {}–{}", first.min(last), first.max(last)),
    }
}
impl Tab {
    /// Chooses lines and asks what somebody wants to know about them.
    pub(super) fn take_lines(&mut self, lines: Range<usize>) -> bool {
        let Some(s) = &mut self.git.selection else {
            return false;
        };
        let free = |i: &usize| s.lines.get(*i).is_some_and(|line| line.held().is_none());
        let lines: Vec<_> = lines.filter(free).collect();
        let Some(&last) = lines.last() else {
            return false;
        };
        // Whoever gives the field up keeps a question that was there before.
        let asked = s.notes.get(&last).is_some_and(|note| !note.is_empty());
        let new = !asked && lines.iter().any(|i| !s.notes.contains_key(i));
        for i in lines {
            s.notes.entry(i).or_default();
        }
        self.ask_line(last, new);
        true
    }
    pub(super) fn ask_line(&mut self, i: usize, new: bool) {
        let note = self.git.selection.as_ref().and_then(|s| s.notes.get(&i));
        let Some(note) = note else { return };
        let mut words = Content::with_text(note);
        words.perform(Action::Move(Motion::DocumentEnd));
        self.noting = Some(Noting {
            key: i as u64,
            was: (!new).then(|| note.clone()),
            words,
            picks: true,
            left: false,
        })
    }
    /// What the field holds now, as far as it can be sent.
    pub(super) fn note_line(&mut self, i: usize, text: &str) {
        let note = self
            .git
            .selection
            .as_mut()
            .and_then(|s| s.notes.get_mut(&i));
        if let Some(note) = note {
            *note = text[..text.floor_char_boundary(MOST)].to_owned()
        }
    }
    /// These lines are not chosen any more. `i` is the last of them.
    pub(super) fn unpick(&mut self, i: usize) {
        let open = self.noting.take_if(|noting| noting.picks);
        let open = open.map_or(i, |noting| noting.key as usize);
        if let Some(s) = &mut self.git.selection {
            let mut all = groups(s, Some(open)).into_iter();
            let own = all.find(|own| own.contains(&i));
            for i in own.into_iter().flatten() {
                s.notes.remove(&i);
            }
        }
    }
}
/// What stands between the lines of one file. They begin at `from` in the
/// selection.
pub(crate) fn between<'a>(
    (s, from): (&'a Selection, usize),
    (noting, prefs): (Option<&'a Noting>, &Prefs),
    page: &Page,
    room: f32,
    c: Ink,
) -> Between<'a> {
    let end = from + page.lines.len();
    let noting = noting.filter(|noting| noting.picks);
    let open = noting.map(|noting| noting.key as usize);
    let mut cards: Vec<(Range<usize>, El<'a>)> = Vec::new();
    for own in groups(s, open)
        .into_iter()
        .filter(|own| own.start >= from && own.end <= end)
    {
        let last = own.end - 1;
        let open = noting.filter(|noting| noting.key == last as u64);
        let face = match open {
            Some(noting) => view::field(noting, about(s, &own), prefs, c),
            None => view::picked(last, about(s, &own), &s.notes[&last], c),
        };
        let place = own.start - from..own.end - from;
        let card = (place, view::between(face, room));
        match open {
            Some(_) => cards.insert(0, card),
            None => cards.push(card),
        }
    }
    // Lines that nobody can choose say why, once for those with one reason.
    let held = |i: usize| s.lines.get(i).filter(|_| i < end)?.held();
    for i in from..end {
        if let Some(why) = held(i).filter(|why| held(i + 1) != Some(why)) {
            cards.push((i - from..i - from + 1, view::held(why, c)))
        }
    }
    Between {
        loose: Vec::new(),
        cards,
        take: Some(Box::new(move |_: &Page, lines: Range<usize>| -> Msg {
            super::Act::Pick(from + lines.start..from + lines.end).into()
        })),
    }
}
