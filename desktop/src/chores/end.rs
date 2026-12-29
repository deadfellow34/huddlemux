//! Ending what runs in the background. It has no way back, and a server that has run for an
//! hour may be somebody's work, so a command that is not new is ended after a second press.
use super::{Act, App, Chore, ENDS, since};
use crate::{
    app::Msg,
    kit::{Look, press, press_small},
    lang::say,
    theme::Ink,
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{container, row},
};
use std::time::{Duration, Instant};

/// Whoever ends a younger one has just seen it begin.
const YOUNG: Duration = Duration::from_secs(60);
const FLOW: &str = "İş akışının bütün ajanları durur. Durdurulsun mu?";

fn asks_first(chore: &Chore) -> bool {
    chore.workflow || chore.since.elapsed() > YOUNG
}
fn question(chore: &Chore) -> String {
    match chore.workflow {
        true => say(FLOW).into_owned(),
        false => format!("{} çalışıyor. Durdurulsun mu?", since(chore.since)),
    }
}

impl App {
    /// The first press. What is young ends at once.
    pub(super) fn chore_end(&mut self, id: String) -> Task<Msg> {
        let t = self.tab();
        let Some(chore) = t.chores().iter().find(|c| c.id == id && c.ends) else {
            return Task::none();
        };
        if asks_first(chore) && t.chores.asks.as_ref() != Some(&id) {
            t.chores.asks = Some(id);
            return Task::none();
        }
        self.chore_ends(id)
    }
    pub(super) fn chore_ends(&mut self, id: String) -> Task<Msg> {
        let t = self.tab();
        t.chores.asks = None;
        let there = t.ssh.is_some().then_some(t.id);
        match &t.worker {
            _ if there.is_some() => {}
            Some(worker) => worker.end(id.clone()),
            None => return Task::none(),
        }
        t.chores.ending = Some((id.clone(), Instant::now()));
        there.map_or_else(Task::none, |tab| self.far_ends_chore(tab, &id))
    }
    /// The user is asked about this one.
    pub(super) fn chore_asks(&self, chore: &Chore) -> bool {
        self.current().chores.asks.as_ref() == Some(&chore.id)
    }
    /// The first button. None for what cannot be ended, and while the question stands there.
    pub(super) fn end_button(&self, chore: &Chore, low: bool) -> Option<El<'_>> {
        let ending = self.current().chores.ending.as_ref();
        let ends = ending.is_some_and(|(id, at)| *id == chore.id && at.elapsed() < ENDS);
        let words = if ends { "Durduruluyor…" } else { "Durdur" };
        let msg = (!ends).then(|| Act::End(chore.id.clone()).into());
        let press = if low { press_small } else { press };
        (chore.ends && !self.chore_asks(chore)).then(|| press(words, Look::Outline, msg))
    }
    /// The question with its two answers. "Vazgeç" comes to where the first button was, so a
    /// double press ends nothing.
    pub(super) fn end_question(&self, chore: &Chore, low: bool, c: Ink) -> Option<El<'_>> {
        let press = if low { press_small } else { press };
        let yes = press(
            "Evet, durdur",
            Look::Danger,
            Some(Act::EndNow(chore.id.clone()).into()),
        );
        let no = press("Vazgeç", Look::Outline, Some(Act::Keep.into()));
        let words = container(small(question(chore), c.fg)).width(Fill);
        self.chore_asks(chore)
            .then(|| row![words, yes, no].spacing(8).align_y(Center).into())
    }
}
