//! Work that a list hands to an assistant: it begins in a new chat behind the open one, and
//! the list learns which chat that is and how it ended.
use crate::{
    app::{App, Msg, Tab},
    timed::past::End,
    worker::{Command, Message},
};
use huddlemux_core::connection::Connection;
use iced::Task;
use std::path::PathBuf;

/// The list that waits for news.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    Board,
    Timed,
}
pub struct Job {
    of: Of,
    /// Its number in the list.
    entry: u64,
    tab: u64,
    /// The list knows the chat.
    known: bool,
}

impl App {
    /// Where the notes keep an open chat, once it has a name of its own.
    pub(crate) fn chat_key(&self, t: &Tab) -> Option<String> {
        match t.ssh.is_some() {
            true => self.far_key(t),
            false => crate::notes::key(&t.chat),
        }
    }
    /// Sends a message in a new chat behind the open one, as the user would have done it.
    /// `far` is a project of another computer, else `dir` is a folder of this one.
    pub(crate) fn begins(
        &mut self,
        (dir, far): (&str, Option<&str>),
        conn: Connection,
        text: String,
    ) -> Result<(u64, Task<Msg>), String> {
        self.begins_configured((dir, far), conn, text, None, None)
    }

    pub(crate) fn check_job_budget(&self) -> Result<(), String> {
        let cap = self.prefs.cap;
        if cap.stop && cap.day > 0 && self.spent_today() >= cap.day.into() {
            return Err("Bugünkü harcama sınırı doldu.".into());
        }
        Ok(())
    }

    /// Apply any explicit step settings to the new tab before the first message.
    pub(crate) fn begins_configured(
        &mut self,
        (dir, far): (&str, Option<&str>),
        conn: Connection,
        text: String,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<(u64, Task<Msg>), String> {
        for value in model.iter().chain(effort.iter()) {
            huddlemux_core::chat::validate(value)?;
        }
        let dir = PathBuf::from(dir);
        if far.is_none() && !dir.is_dir() {
            return Err("Klasör yerinde yok.".into());
        }
        self.check_job_budget()?;
        match far {
            Some(space) => drop(self.far_chat(space, conn)),
            None => {
                let chat = self.fresh_chat(conn, dir);
                self.serial += 1;
                let mut tab = Tab::new(self.serial, chat, "Yeni sohbet".into());
                self.begin_mode(&mut tab);
                self.tabs.push(tab);
                // No test starts an assistant.
                #[cfg(test)]
                if let Some(t) = self.tabs.last_mut() {
                    let (idle, asked) = crate::worker::Handle::idle();
                    std::mem::forget(asked);
                    t.worker = Some(idle)
                }
            }
        }
        if model.is_some() || effort.is_some() {
            self.tabs
                .last_mut()
                .expect("new job tab")
                .chat
                .select(model, effort)?;
        }
        let open = std::mem::replace(&mut self.active, self.tabs.len() - 1);
        self.behind = true;
        let message = Message {
            text,
            pictures: Vec::new(),
        };
        let sent = self.dispatch(Command::Send(message), None);
        let (went, id) = (self.current().turn > 0, self.current().id);
        self.active = open;
        self.behind = false;
        self.arrange();
        match went {
            true => Ok((id, sent)),
            false => Err("Asistan başlamadı.".into()),
        }
    }
    pub(crate) fn job(&mut self, of: Of, entry: u64, tab: u64) {
        self.extra.jobs.push(Job {
            of,
            entry,
            tab,
            known: false,
        })
    }
    /// After every step of the window: tells the lists what is new.
    pub(crate) fn jobs_follow(&mut self) -> Task<Msg> {
        if self.extra.jobs.is_empty() {
            return Task::none();
        }
        enum News {
            Chat(String),
            End(End),
        }
        let mut news = Vec::new();
        let mut jobs = std::mem::take(&mut self.extra.jobs);
        jobs.retain_mut(|job| {
            let Some(t) = self.tabs.iter().find(|t| t.id == job.tab) else {
                return false;
            };
            if let Some(key) = self.chat_key(t).filter(|_| !job.known) {
                job.known = true;
                news.push((job.of, job.entry, News::Chat(key)))
            }
            if job.of == Of::Board {
                return !job.known;
            }
            let ended = !t.busy && !t.waiting();
            if ended {
                news.push((job.of, job.entry, News::End(end(t))))
            }
            !ended
        });
        self.extra.jobs.append(&mut jobs);
        let news = news.into_iter().map(|(of, entry, news)| match (of, news) {
            (Of::Board, News::Chat(key)) => self.board_chat(entry, key),
            (Of::Timed, News::Chat(key)) => {
                self.past_change(entry, move |v| v["key"] = serde_json::json!(key))
            }
            (Of::Timed, News::End(end)) => self.past_ends(entry, end),
            (Of::Board, News::End(_)) => Task::none(),
        });
        Task::batch(news.collect::<Vec<_>>())
    }
    /// This window waits for the end of this one.
    pub(crate) fn follows(&self, of: Of, entry: u64) -> bool {
        self.extra
            .jobs
            .iter()
            .any(|job| job.of == of && job.entry == entry)
    }
}
fn end(t: &Tab) -> End {
    let answer = crate::compare::answer(t).unwrap_or_default();
    let (state, words) = match failed(t) {
        _ if t.cancelled => ("stopped", answer),
        Some(why) => ("failed", why),
        None => ("done", answer),
    };
    End { state, words }
}
/// Why the last turn of a chat has not brought what was asked for.
pub(crate) fn failed(t: &Tab) -> Option<String> {
    if !t.error.is_empty() {
        return Some(t.error.clone());
    }
    let last = t.docs.iter().rev().find_map(|d| d.attempt.as_ref())?;
    let why = last.failure.as_ref()?;
    let own = last.refusal.clone();
    Some(own.unwrap_or_else(|| why.message().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::failure::Kind;

    fn ended(how: impl Fn(&mut Tab)) -> End {
        let mut a = App::new().0;
        let t = a.tab();
        t.turn = 1;
        t.begin_turn(Message::from("dene"), Some(1), None);
        t.add_doc(crate::app::Doc::new(false, "Yarım yanıt".into()));
        how(t);
        end(t)
    }

    #[test]
    fn a_job_that_failed_is_not_said_to_be_done() {
        let done = ended(|_| ());
        assert_eq!((done.state, &*done.words), ("done", "Yarım yanıt"));
        // The reason stands in the turn, and the chat itself has no error.
        let broke = ended(|t| {
            let a = t.docs.iter_mut().rev().find_map(|d| d.attempt.as_mut());
            a.unwrap().failure = Some(huddlemux_core::failure::Failure::of(Kind::Quota));
        });
        assert_eq!(
            (broke.state, &*broke.words),
            ("failed", "Bu hesabın kotası doldu.")
        );
        let refused = ended(|t| {
            let a = t
                .docs
                .iter_mut()
                .rev()
                .find_map(|d| d.attempt.as_mut())
                .unwrap();
            a.failure = Some(huddlemux_core::failure::Failure::of(Kind::Unknown));
            a.refusal = Some("Mesajın gönderilmedi.".into());
        });
        assert_eq!(
            (refused.state, &*refused.words),
            ("failed", "Mesajın gönderilmedi.")
        );
        let stopped = ended(|t| t.cancelled = true);
        assert_eq!(stopped.state, "stopped");
    }
}
