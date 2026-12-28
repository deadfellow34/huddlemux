//! What a long chat is about. Only the last page of its log is open, so an assistant that
//! takes it over would not hear of the first request. That is looked for beside the window
//! as soon as such a chat is open, and goes along like a message of the list.
use crate::app::{App, Msg, Tab, blocking};
use huddlemux_core::archive::goal;
use iced::Task;
use std::time::{Duration, Instant};

/// After a failure, such as too many questions at once over SSH.
const AGAIN: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Goal {
    /// The chat that it was read of. Its first message never changes.
    of: Option<String>,
    known: Known,
}
#[derive(Default)]
enum Known {
    #[default]
    No,
    /// The request that is under way.
    Asked(u64),
    Is(Option<String>),
    Missed(Instant),
}
impl Tab {
    /// What the user wrote first, as long as the page with it is not open.
    pub(crate) fn began(&self) -> Option<&str> {
        let away = self.end.is_some() && self.goal.of == self.chat.id;
        let Known::Is(Some(goal)) = &self.goal.known else {
            return None;
        };
        // The pages before this one can hold nothing that was said.
        let first = self.docs.iter().find(|d| d.asked());
        let here = first.is_some_and(|d| goal::request(&d.raw).as_ref() == Some(goal))
            || self
                .quoted
                .iter()
                .any(|(user, text)| *user && text.trim() == goal);
        (away && !here).then_some(goal)
    }
}
impl App {
    /// Looks for the first request of the open chat, once.
    pub(crate) fn looks_for_goal(&mut self) -> Task<Msg> {
        let t = self.current();
        let lost = t.ssh.as_ref().is_some_and(|s| s.lost);
        if t.end.is_none() || t.loading || t.docs.is_empty() || t.chat.id.is_none() || lost {
            return Task::none();
        }
        let asks = match &t.goal.known {
            _ if t.goal.of != t.chat.id => true,
            Known::No => true,
            Known::Missed(at) => at.elapsed() >= AGAIN,
            Known::Asked(_) | Known::Is(_) => false,
        };
        if !asks {
            return Task::none();
        }
        let (id, serial) = (t.id, self.serial + 1);
        let done = move |r| Msg::Goal(id, serial, r);
        let task = if t.ssh.is_some() {
            self.goal_there().map(|look| blocking(look, done))
        } else {
            let chat = t.chat.clone();
            t.chat.source.clone().map(|path| {
                let look = move || goal::of(&path, &chat).map_err(|e| e.to_string());
                blocking(look, done)
            })
        };
        self.serial = serial;
        let t = self.tab();
        t.goal = Goal {
            of: t.chat.id.clone(),
            known: match task {
                Some(_) => Known::Asked(serial),
                None => Known::Missed(Instant::now()),
            },
        };
        task.unwrap_or_else(Task::none)
    }
    /// Without it the line over the box still says that older messages stay out.
    pub(crate) fn goal_came(&mut self, id: u64, serial: u64, r: Result<Option<String>, String>) {
        let asked =
            |t: &&mut Tab| t.id == id && matches!(t.goal.known, Known::Asked(n) if n == serial);
        if let Some(t) = self.tabs.iter_mut().find(asked) {
            t.goal.known = match r {
                Ok(goal) => Known::Is(goal),
                Err(_) => Known::Missed(Instant::now()),
            }
        }
    }
}

#[cfg(test)]
mod tests;
