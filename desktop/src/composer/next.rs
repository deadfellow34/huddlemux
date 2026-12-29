//! What the user could write next, as pale words in the empty box. Only an assistant that
//! thinks of it by itself is asked (Claude Code). Tab takes the words into the box, a key or
//! the next turn puts them away.
use crate::{
    app::{App, Msg, Tab, focus},
    extra,
    fit::measure,
};
use huddlemux_core::{
    connection::Connection,
    model::{clean, safe},
};
use iced::{
    Task,
    widget::text_editor::{Action, Content, Motion},
};
use std::time::{Duration, Instant};

/// Longer ones are no message that somebody would send as it is.
const MOST: usize = 400;
/// So long a chat of another computer is asked for them after its answer.
const HOPE: Duration = Duration::from_secs(15);
/// Stands behind the words.
const KEY: &str = "Tab ile al";

#[derive(Default)]
pub struct Next {
    /// The turn that they came after, and the words.
    told: Option<(u64, String)>,
    /// Since when they are waited for.
    hopes: Option<Instant>,
}
impl Tab {
    pub(crate) fn next_told(&mut self, words: &str) {
        self.next.hopes = None;
        let words = clean(&safe(words));
        let fits = !words.is_empty() && words.chars().count() <= MOST;
        // Whoever writes already knows what comes next.
        if fits && !self.busy && self.draft.is_empty() {
            self.next.told = Some((self.turn, words))
        }
    }
    /// Something was typed, so they do not come back with the next empty box.
    pub(crate) fn next_leaves(&mut self) {
        self.next = Next::default()
    }
    /// The answer is there, and the host may tell them soon.
    pub(crate) fn next_hoped(&mut self) {
        self.next.hopes = Some(Instant::now())
    }
    /// The host could not say. True when it was asked for nothing else.
    pub(crate) fn hope_fails(&mut self) -> bool {
        let rests = |s: &crate::ssh::Target| s.beside == Default::default();
        let alone = !self.busy && !self.crew_goes_on() && self.ssh.as_ref().is_some_and(rests);
        alone && self.next.hopes.take().is_some()
    }
    pub(crate) fn hopes(&self) -> bool {
        let lately = |at: Instant| at.elapsed() < HOPE;
        !self.busy && self.draft.is_empty() && self.next.hopes.is_some_and(lately)
    }
}
impl App {
    /// Whether the assistant of this chat is asked for them.
    pub(crate) fn wants_next(&self, t: &Tab) -> bool {
        self.prefs.reading.next && t.chat.connection == Connection::Claude
    }
    /// The words that stand in the box now.
    pub(crate) fn next_words(&self) -> Option<&str> {
        let t = self.current();
        let (turn, words) = t.next.told.as_ref()?;
        let free = !t.busy && !t.waiting() && t.draft.is_empty() && t.proposed().is_none();
        let shown = free && *turn == t.turn && self.prefs.reading.next && !self.only_read();
        shown.then_some(words)
    }
    /// The same with its key, in one line.
    pub(super) fn next_hint(&self) -> Option<String> {
        let words = self.next_words()?;
        let key = format!("  ·  {}", crate::lang::say(KEY));
        let size = self.prefs.font as f32;
        let wide = |words: &str| measure(words, size, crate::theme::face());
        let room = self.chat_width() - 4. * super::BESIDE - 12. - wide(&key);
        let part = room / wide(words);
        if part >= 1. {
            return Some(format!("{words}{key}"));
        }
        // Letters are not equally wide, so a few of them stay away as well.
        let most = words.chars().count() as f32 * part.max(0.) * 0.95;
        let line: String = words.chars().take(most as usize).collect();
        Some(format!("{}…{key}", line.trim_end()))
    }
    pub(crate) fn next_takes(&mut self) -> Task<Msg> {
        let Some(words) = self.next_words().map(str::to_owned) else {
            return Task::none();
        };
        let t = self.tab();
        t.next_leaves();
        t.draft = Content::with_text(&words);
        t.draft.perform(Action::Move(Motion::DocumentEnd));
        focus()
    }
}
/// What Tab does while they stand there.
pub(super) fn take() -> Msg {
    extra::Act::Next.into()
}

#[cfg(test)]
mod tests;
