//! How the chats stand that a program of Huddlemux works on without a terminal: one small
//! file for each, so that every window on this computer sees what another one has begun. It
//! says that a chat waits, works or has failed, and never what was said in it.
use crate::{
    json::{self, quote},
    model::safe_id,
    system, time,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

const FOLDER: &str = "stands";
/// Whoever works says so again after this time, and is not believed after the other one: the
/// program was ended or the computer was switched off.
pub const BEAT: i64 = 20;
const LATE: i64 = 90;
/// A failure is told for so long.
const KEPT: i64 = 7 * time::DAY;
/// And so long that a plan or a question waits, whose assistant is not there any more.
const ASKED: i64 = time::DAY;
/// That a chat rests is told for so long. Its logs may look as if somebody still worked on it.
const RESTS: i64 = 60 * 60;
const LARGEST: u64 = 4096;
const MOST: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    /// It stands still until the user says yes or no.
    Permission,
    Question,
    /// A plan is there and waits for a go-ahead.
    Plan,
    /// An answer is written, or sub-agents go on after it.
    Runs,
    Failed,
    /// Whoever worked on it has let go of it.
    #[default]
    Idle,
}
impl Mood {
    const ALL: [(Self, &str); 6] = [
        (Self::Permission, "permission"),
        (Self::Question, "question"),
        (Self::Plan, "plan"),
        (Self::Runs, "runs"),
        (Self::Failed, "failed"),
        (Self::Idle, "idle"),
    ];
    pub fn name(self) -> &'static str {
        let own = Self::ALL.iter().find(|(mood, _)| *mood == self);
        own.map_or("idle", |(_, name)| name)
    }
    pub fn parse(name: &str) -> Option<Self> {
        let own = Self::ALL.iter().find(|(_, own)| *own == name);
        own.map(|(mood, _)| *mood)
    }
    pub fn waits(self) -> bool {
        matches!(self, Self::Permission | Self::Question | Self::Plan)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stand {
    /// The program of the assistant, as `Provider::bin` names it.
    pub bin: String,
    pub session: String,
    pub mood: Mood,
    /// Sub-agents that work.
    pub agents: usize,
    /// Commands that were left running.
    pub tasks: usize,
    /// Those of them that show no page. The others are servers and never end.
    pub jobs: usize,
    /// Since when it stands so, in Unix seconds.
    pub since: i64,
    /// The assistant is gone. What it has asked waits for the next message.
    pub rests: bool,
}
impl Stand {
    /// Nothing of it goes on.
    pub fn over(&self) -> bool {
        let still = self.rests || matches!(self.mood, Mood::Idle | Mood::Failed);
        still && self.agents == 0 && self.tasks == 0
    }
    /// How old the word may be. What goes on has to be said again and again.
    fn patience(&self) -> i64 {
        match self.mood {
            _ if !self.over() => LATE,
            Mood::Failed => KEPT,
            _ if self.mood.waits() => ASKED,
            _ => RESTS,
        }
    }
    fn file(&self) -> Option<String> {
        let named = safe_id(&self.bin) && safe_id(&self.session);
        named.then(|| format!("{}-{}.json", self.bin, self.session))
    }
    fn write(&self) -> String {
        format!(
            r#"{{"bin":{},"session":{},"mood":"{}","agents":{},"tasks":{},"jobs":{},"since":{},"rests":{}}}"#,
            quote(&self.bin),
            quote(&self.session),
            self.mood.name(),
            self.agents,
            self.tasks,
            self.jobs,
            self.since,
            self.rests
        )
    }
    fn read(bytes: &[u8]) -> Option<Self> {
        let v = json::parse(bytes)?;
        let stand = Self {
            bin: v["bin"].text().into(),
            session: v["session"].text().into(),
            mood: Mood::parse(v["mood"].text())?,
            agents: v["agents"].number::<usize>()?.min(999),
            tasks: v["tasks"].number::<usize>()?.min(999),
            // An older program does not tell them apart.
            jobs: v["jobs"].number::<usize>().unwrap_or(0).min(999),
            since: v["since"].number()?,
            rests: v["rests"].yes(),
        };
        stand.file().is_some().then_some(stand)
    }
}
/// Where the files are. Tests have a folder of their own.
#[derive(Clone, Debug)]
pub struct Board(PathBuf);
impl Board {
    pub fn open() -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        Self::at(&system::own().ok()?)
    }
    pub fn at(home: &Path) -> Option<Self> {
        let dir = home.join(FOLDER);
        system::private(&dir).ok()?;
        let real = fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir());
        real.then_some(Self(dir))
    }
    /// Takes the place of what was said of this chat before.
    pub fn tell(&self, stand: &Stand) -> io::Result<()> {
        let Some(name) = stand.file() else {
            return Ok(());
        };
        system::atomic(&self.0.join(name), stand.write().as_bytes())
    }
    /// It is still so, unless somebody else has spoken for the chat meanwhile.
    pub fn beat(&self, stand: &Stand) -> io::Result<()> {
        let Some(name) = stand.file().filter(|_| !stand.over()) else {
            return Ok(());
        };
        let path = self.0.join(name);
        match read(&path) {
            Some(now) if now == *stand => {
                let file = File::options().write(true).open(path)?;
                file.set_modified(SystemTime::now())
            }
            Some(_) => Ok(()),
            // Somebody has cleaned up.
            None => self.tell(stand),
        }
    }
    /// This is the last word about its chat, so whoever said it may take it back.
    pub fn last(&self, stand: &Stand) -> bool {
        let now = stand.file().and_then(|name| read(&self.0.join(name)));
        now.is_none_or(|now| now == *stand)
    }
    /// All that are true now. Those that nobody stands for any more are taken away.
    pub fn all(&self) -> Vec<Stand> {
        self.at_time(time::now())
    }
    fn at_time(&self, now: i64) -> Vec<Stand> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut all = Vec::new();
        for entry in files.take(4 * MOST) {
            let path = entry.path();
            let Some(meta) = entry.metadata().ok().filter(|m| m.is_file()) else {
                continue;
            };
            let age = now - meta.modified().map_or(0, time::seconds);
            let stand = path
                .extension()
                .filter(|e| *e == "json" && meta.len() <= LARGEST)
                .and_then(|_| read(&path));
            let until = stand.as_ref().map_or(KEPT, Stand::patience);
            if age > until {
                // The one who works may only have been asleep, and says it again.
                if age > until.max(RESTS) {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            all.extend(stand);
            if all.len() >= MOST {
                break;
            }
        }
        all
    }
}
fn read(path: &Path) -> Option<Stand> {
    let mut bytes = Vec::new();
    let file = File::open(path).ok()?;
    file.take(LARGEST).read_to_end(&mut bytes).ok()?;
    let stand = Stand::read(&bytes)?;
    // A file speaks for the chat of its name only.
    let own = stand.file()?;
    (path.file_name()?.to_str()? == own).then_some(stand)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) struct Home(pub PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn home(name: &str) -> (Home, Board) {
        let name = format!("ortak-stands-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        let board = Board::at(&dir).unwrap();
        (Home(dir), board)
    }
    fn stand(session: &str, mood: Mood) -> Stand {
        Stand {
            bin: "claude".into(),
            session: session.into(),
            mood,
            since: 10,
            ..Default::default()
        }
    }

    #[test]
    fn the_last_word_about_a_chat_counts() {
        let (_home, board) = home("told");
        let mut waits = stand("a", Mood::Permission);
        waits.agents = 3;
        board.tell(&waits).unwrap();
        board.tell(&stand("b", Mood::Failed)).unwrap();
        let mut all = board.all();
        all.sort_by(|a, b| a.session.cmp(&b.session));
        assert_eq!(all, [waits, stand("b", Mood::Failed)]);
        // A command that was left running is no rest.
        let mut server = stand("a", Mood::Idle);
        assert!(server.over());
        server.tasks = 1;
        assert!(!server.over());
        board.tell(&server).unwrap();
        assert!(board.all().contains(&server));
    }
    #[test]
    fn who_does_not_say_it_again_is_not_believed_for_long() {
        let (_home, board) = home("beat");
        board.tell(&stand("a", Mood::Runs)).unwrap();
        board.tell(&stand("b", Mood::Failed)).unwrap();
        board.tell(&stand("c", Mood::Idle)).unwrap();
        let now = time::now();
        let names = |at: i64| {
            let all = board.at_time(at).into_iter();
            let mut all: Vec<_> = all.map(|s| s.session).collect();
            all.sort();
            all.join("")
        };
        assert_eq!(names(now), "abc");
        assert_eq!(names(now + LATE + 5), "bc");
        assert_eq!(names(now + RESTS + 5), "b");
        assert_eq!(names(now + KEPT + 5), "");
        assert_eq!(names(now), "", "they were taken away");
        // The next beat brings back what is still true.
        board.beat(&stand("a", Mood::Runs)).unwrap();
        board.beat(&stand("b", Mood::Failed)).unwrap();
        assert_eq!(names(now), "a");
    }
    #[test]
    fn a_question_outlives_its_assistant_and_nobody_speaks_over_another() {
        let (_home, board) = home("asked");
        let mut plan = stand("a", Mood::Plan);
        assert!(!plan.over() && plan.patience() == LATE);
        plan.rests = true;
        assert!(plan.over() && plan.patience() == ASKED);
        board.tell(&plan).unwrap();
        assert_eq!(board.all(), [plan.clone()]);
        assert!(board.last(&plan) && board.last(&stand("b", Mood::Runs)));
        // Another program goes on with the chat. The first one does not call it its own again.
        let runs = stand("a", Mood::Runs);
        board.tell(&runs).unwrap();
        assert!(!board.last(&plan));
        board.beat(&stand("a", Mood::Permission)).unwrap();
        assert_eq!(board.all(), [runs]);
    }
    #[test]
    fn what_is_no_name_never_becomes_a_path() {
        let (home, board) = home("names");
        for session in ["../x", "", "-a", "a/b"] {
            board.tell(&stand(session, Mood::Runs)).unwrap()
        }
        assert!(board.all().is_empty() && !home.0.join("x.json").exists());
        // Nor does a file speak for another chat.
        fs::write(
            board.0.join("claude-a.json"),
            stand("b", Mood::Runs).write(),
        )
        .unwrap();
        fs::write(board.0.join("claude-c.json"), "{").unwrap();
        assert!(board.all().is_empty());
    }
}
