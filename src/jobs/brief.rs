//! What a list shows of a background job.
use super::Job;
use crate::model::clean;

/// Stands between the parts of `Job::summary`. SSH hosts send that line.
pub(super) const GAP: &str = "  ·  ";
/// Characters of a command in a list.
const TITLE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Failed,
    Stopped,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    pub id: usize,
    /// "Yerel" for a command, else the assistant: "Codex", "Claude API".
    pub who: String,
    /// The command, or the beginning of the task.
    pub title: String,
    /// The command as it was typed, to run it again. Empty for an agent and
    /// for a job of another computer.
    pub line: String,
    pub state: State,
    /// "Çalışıyor", "Bitti", "Hata 101", "Durduruldu".
    pub told: String,
    pub seconds: u64,
    pub dir: String,
}

impl Job {
    pub fn brief(&self) -> Brief {
        let (who, name) = self.name.split_once(GAP).unwrap_or(("", &self.name));
        let title = if self.line.is_empty() {
            name.to_owned()
        } else {
            let line = self.line.trim_start_matches(super::SHELL_SIGN);
            clean(&line.chars().take(TITLE).collect::<String>())
        };
        let (state, told) = read_state(&self.state, self.child.is_some());
        let length = self.finished.unwrap_or_else(|| self.started.elapsed());
        Brief {
            id: self.id,
            who: who.to_owned(),
            title,
            line: self.line.clone(),
            state,
            told,
            seconds: length.as_secs(),
            dir: self.dir.to_string_lossy().into_owned(),
        }
    }
}
impl Brief {
    /// It runs with the program of this assistant, and not with a key of its own.
    pub fn works_with(&self, provider: crate::model::Provider) -> bool {
        self.state == State::Running && self.who == provider.to_string()
    }
    /// From the line another computer sends: `Job::summary` and the folder.
    /// What cannot be read stays as the title.
    pub fn read(id: usize, text: &str, running: bool) -> Self {
        let mut parts = text.splitn(4, GAP);
        let mut next = || parts.next().unwrap_or("").trim();
        let (state, length, who, rest) = (next(), next(), next(), next());
        let seconds = length.strip_suffix(" sn").and_then(|n| n.parse().ok());
        let Some((seconds, false)) = seconds.map(|n| (n, rest.is_empty())) else {
            let (state, told) = read_state("", running);
            return Self {
                id,
                who: String::new(),
                title: text.trim().to_owned(),
                line: String::new(),
                state,
                told,
                seconds: 0,
                dir: String::new(),
            };
        };
        let state = state.trim_start_matches('#');
        let state = state.trim_start_matches(|c: char| c.is_ascii_digit());
        let (state, told) = read_state(state.trim(), running);
        let (title, dir) = rest.rsplit_once(" · ").unwrap_or((rest, ""));
        Self {
            id,
            who: who.to_owned(),
            title: title.trim().to_owned(),
            line: String::new(),
            state,
            told,
            seconds,
            dir: dir.to_owned(),
        }
    }
    /// An assistant works on it, not a program.
    pub fn agent(&self) -> bool {
        !matches!(self.who.as_str(), "Yerel" | "")
    }
}
/// `Job::state` in one word and a kind.
fn read_state(text: &str, running: bool) -> (State, String) {
    if running {
        return (State::Running, "Çalışıyor".into());
    }
    if text.starts_with("Durduruldu") {
        return (State::Stopped, "Durduruldu".into());
    }
    if text.starts_with("Hata") || text.starts_with("Durum hatası") {
        return (State::Failed, text.to_owned());
    }
    (State::Done, "Bitti".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, running: bool) -> Brief {
        Brief::read(3, text, running)
    }
    #[test]
    fn the_line_of_another_computer_is_read_back() {
        let b = read(
            "#3  Bitti · çıkış 0  ·  72 sn  ·  Yerel  ·  cargo · /srv/proje",
            false,
        );
        assert_eq!(
            (b.id, b.who.as_str(), b.title.as_str()),
            (3, "Yerel", "cargo")
        );
        assert_eq!(
            (b.state, b.told.as_str(), b.seconds),
            (State::Done, "Bitti", 72)
        );
        assert_eq!((b.dir.as_str(), b.agent()), ("/srv/proje", false));
        let b = read(
            "#12  Hata 101  ·  4 sn  ·  Codex API  ·  a · b  ·  c · C:\\iş",
            false,
        );
        assert_eq!((b.state, b.told.as_str()), (State::Failed, "Hata 101"));
        assert_eq!(b.title, "a · b  ·  c");
        // With a key of its own it needs no program.
        let codex = crate::model::Provider::Codex;
        assert!(!read("#1  Çalışıyor  ·  4 sn  ·  Codex API  ·  a", true).works_with(codex));
        assert!(read("#1  Çalışıyor  ·  4 sn  ·  Codex  ·  a", true).works_with(codex));
        assert!(!read("#1  Bitti  ·  4 sn  ·  Codex  ·  a", false).works_with(codex));
        assert_eq!((b.dir.as_str(), b.agent()), ("C:\\iş", true));
        let b = read("#1  Durduruldu  ·  0 sn  ·  Claude  ·  bak · /a", false);
        assert_eq!((b.state, b.who.as_str()), (State::Stopped, "Claude"));
        let b = read("#1  Çalışıyor  ·  9 sn  ·  Claude  ·  bak · /a", true);
        assert_eq!((b.state, b.told.as_str()), (State::Running, "Çalışıyor"));
    }
    #[test]
    fn a_line_of_another_shape_is_kept_whole() {
        for text in [
            "",
            "npm",
            "a  ·  b",
            "#1  Bitti  ·  ? sn  ·  Yerel  ·  x · /a",
        ] {
            let b = read(text, false);
            assert_eq!((b.title.as_str(), b.seconds), (text, 0), "{text}");
            assert_eq!(b.state, State::Done);
        }
        assert_eq!(read("npm", true).state, State::Running);
    }
}
