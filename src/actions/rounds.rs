//! Work that goes on in rounds: a command that has to succeed, or a review of what was
//! changed, each time an answer is complete. The user has agreed to it once for all rounds.
use super::*;

/// What came of the wish to look at the work.
#[derive(Clone, Debug)]
pub enum Round {
    /// This job looks at it now. The number stands for the changes that it sees.
    Begun(usize, u64),
    /// Nothing is different since the last time, or there is nothing at all.
    Same,
}
/// How a job ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub brief: crate::jobs::Brief,
    pub output: String,
}

impl Supervisor {
    /// Runs a command of the project, just as `/run` does after its question.
    pub fn round_run(&mut self, chat: &Chat, line: &str) -> Result<Round, String> {
        self.begin(chat, &format!("/run {line}"), 0)
    }
    /// Lets another assistant read the changes. `seen` stands for those of the last round.
    pub fn round_review(
        &mut self,
        chat: &Chat,
        to: Provider,
        seen: Option<u64>,
    ) -> Result<Round, String> {
        let patch = git::diff(&chat.cwd, "")?;
        let seal = crate::cache::hash(&patch);
        if patch.is_empty() || seen == Some(seal) {
            return Ok(Round::Same);
        }
        self.begin(chat, &format!("/review {}", to.bin()), seal)
    }
    /// Asks an assistant that only reads. With `knows` it gets a copy of the whole chat.
    pub fn round_ask(
        &mut self,
        chat: &Chat,
        to: Provider,
        prompt: &str,
        knows: bool,
    ) -> Result<Round, String> {
        let along = match knows {
            true => format!("{} ", crate::jobs::KNOWS),
            // What the prompt begins with is no word for this program.
            false if prompt.starts_with("--") => return Err("Soru “--” ile başlayamaz.".into()),
            false => String::new(),
        };
        self.begin(chat, &format!("/agent {} {along}{prompt}", to.bin()), 0)
    }
    fn begin(&mut self, chat: &Chat, line: &str, seal: u64) -> Result<Round, String> {
        let newest = |jobs: &Jobs| jobs.jobs.last().map(|j| j.id);
        let before = newest(&self.jobs);
        if let ResultView::Confirm(ask) = self.command(chat, line)? {
            self.execute(chat, ask.action)?;
        }
        match newest(&self.jobs).filter(|id| Some(*id) != before) {
            Some(id) => Ok(Round::Begun(id, seal)),
            None => Err("Görev başlatılamadı.".into()),
        }
    }
    /// None while it runs, and an error when nothing is known of it any more.
    pub fn outcome(&mut self, id: usize) -> Result<Option<Outcome>, String> {
        self.jobs.poll();
        let job = self.jobs.jobs.iter().find(|j| j.id == id);
        let job = job.ok_or("Görev listede yok.")?;
        let brief = job.brief();
        let done = brief.state != crate::jobs::State::Running;
        Ok(done.then(|| Outcome {
            brief,
            output: job.text(),
        }))
    }
    /// What it has printed so far, whether it still runs or not.
    pub fn printed(&mut self, id: usize) -> Result<String, String> {
        self.jobs.poll();
        let job = self.jobs.jobs.iter().find(|j| j.id == id);
        Ok(job.ok_or("Görev listede yok.")?.text())
    }
    pub fn stop(&mut self, id: usize) {
        if let Ok(i) = self.jobs.index(&id.to_string()) {
            self.jobs.stop_at(i)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{connection::Connection, jobs::State};

    #[test]
    fn a_command_is_run_and_its_end_is_told() {
        let mut all = Supervisor::default();
        let chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
        let mut run = |line: &str| {
            let Round::Begun(id, _) = all.round_run(&chat, line).unwrap() else {
                panic!("it begins")
            };
            loop {
                if let Some(end) = all.outcome(id).unwrap() {
                    return end;
                }
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
        };
        assert_eq!(run("true").brief.state, State::Done);
        assert_eq!(run("false").brief.state, State::Failed);
        assert!(run("echo merhaba").output.contains("merhaba"));
        assert!(all.outcome(99).is_err());
        assert!(all.round_run(&chat, "").is_err());
    }
}
