//! Each comparison starts at one checked commit. Creating the worktrees,
//! submitting paid turns and executing the user's test are three separate actions.
use super::{Act, App, Msg, Task, blocking};
use crate::{diff, view::cut};
use huddlemux_core::{
    connection::{Connection, Profile},
    git::{
        self,
        worktree::{Impact, Worktree},
    },
    jobs::{Jobs, Plan},
    model::clean,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant, SystemTime},
};

const GONE: &str = "Kopya bulunamadı veya dalı değişti. Klasörünü elle incele.";
const AGENTS: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];
pub(super) const NAMES: [&str; 3] = ["Claude", "Codex", "Antigravity"];

#[derive(Default)]
pub struct State(pub(super) HashMap<PathBuf, Trial>);

pub(super) struct Trial {
    pub(super) prompt: String,
    pub(super) test: String,
    pub(super) agents: [usize; 2],
    pub(super) copies: Option<[Worktree; 2]>,
    pub(super) tabs: [Option<u64>; 2],
    /// How the test ended in each copy.
    pub(super) tried: [Option<Tried>; 2],
    /// The changes of the copy in view.
    pub(super) review: Option<(usize, Arc<Review>)>,
    pub(super) pending: bool,
    pub(super) error: String,
}
#[derive(Clone, Debug, Default)]
pub struct Tried {
    pub(super) passed: bool,
    pub(super) told: String,
    pub(super) output: String,
}

impl Default for Trial {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            test: String::new(),
            agents: [0, 1],
            copies: None,
            tabs: [None; 2],
            tried: Default::default(),
            review: None,
            pending: false,
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Prompt(String),
    Test(String),
    Choose(usize, usize),
    Prepare,
    Ready(PathBuf, Result<Box<[Worktree; 2]>, String>),
    Launch,
    /// Runs the test in both copies.
    Try,
    Tried(PathBuf, [Tried; 2]),
    Inspect(usize),
    Inspected(PathBuf, usize, Result<Arc<Review>, String>),
    /// Away from the changes, back to both.
    Shut,
    Reset,
}
pub(super) fn msg(a: Action) -> Msg {
    Act::Ghost(a).into()
}

fn prepare(dir: &Path) -> Result<Box<[Worktree; 2]>, String> {
    let tag = huddlemux_core::cache::hash((std::process::id(), SystemTime::now()));
    let a = Worktree::isolated(dir, &format!("ghost-{tag:016x}-a"))?;
    let b = Worktree::isolated(dir, &format!("ghost-{tag:016x}-b"))?;
    if a.head() != b.head() || a.root() != b.root() {
        return Err("Başlangıç commit’i değişti.".into());
    }
    let cancel = AtomicBool::new(false);
    a.create_isolated(dir, &cancel)?;
    b.create_isolated(dir, &cancel)
        .map_err(|e| format!("{e} · A: {}", a.path().display()))?;
    Ok(Box::new([a, b]))
}

fn intact(tree: &Worktree) -> bool {
    let p = tree.path();
    !p.is_symlink() && p.join(".git").symlink_metadata().is_ok_and(|m| m.is_file())
}

fn run_test(dir: &Path, cmd: &str) -> Result<Tried, String> {
    let plan = Plan::new(dir, &format!("!{cmd}"))?;
    // Dropping a timed-out Jobs instance terminates its entire process group.
    let mut jobs = Jobs::default();
    jobs.run(plan)?;
    let start = Instant::now();
    let job = &mut jobs.jobs[0];
    let status = loop {
        if let Some(status) = job.poll_status()? {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(300) {
            return Err("Test 5 dakikada bitmedi ve durduruldu.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let output = job.text();
    let lines: Vec<_> = output.lines().collect();
    let last = lines[lines.len().saturating_sub(12)..].iter();
    let last: Vec<_> = last.map(|line| clean(&cut(line, 200))).collect();
    let seconds = format!("{:.1}", start.elapsed().as_secs_f64());
    let seconds = super::blocks::point(seconds);
    Ok(Tried {
        passed: status.success(),
        told: match status.success() {
            true => format!("Test geçti · {seconds} sn"),
            false => format!("Test başarısız · {seconds} sn"),
        },
        output: last.join("\n"),
    })
}
/// The test in one copy. Another branch in it would be another work.
fn attempt(tree: &Worktree, command: &str) -> Result<Tried, String> {
    if !intact(tree) || !tree.attached()? {
        return Err(GONE.into());
    }
    let tried = run_test(tree.path(), command)?;
    match tree.attached()? {
        true => Ok(tried),
        false => Err(GONE.into()),
    }
}

impl App {
    pub(super) fn ghost_act(&mut self, action: Action) -> Task<Msg> {
        let dir = self.current().chat.cwd.clone();
        match action {
            Action::Ready(origin, r) => {
                if let Some(t) = self.extra.suite.ghost.0.get_mut(&origin) {
                    t.pending = false;
                    match r {
                        Ok(pair) => t.copies = Some(*pair),
                        Err(e) => t.error = e,
                    }
                }
                return Task::none();
            }
            Action::Tried(origin, r) => {
                if let Some(t) = self.extra.suite.ghost.0.get_mut(&origin) {
                    t.pending = false;
                    t.tried = r.map(Some);
                }
                return Task::none();
            }
            Action::Inspected(origin, lane, result) => {
                if let Some(t) = self.extra.suite.ghost.0.get_mut(&origin) {
                    t.pending = false;
                    match result {
                        Ok(review) => t.review = Some((lane, review)),
                        Err(e) => t.error = e,
                    }
                }
                return Task::none();
            }
            _ => {}
        }
        if self.current().ssh.is_some() || !self.may_work() {
            return Task::none();
        }
        let t = self.extra.suite.ghost.0.entry(dir.clone()).or_default();
        let running = t.tabs.iter().flatten().any(|id| {
            self.tabs
                .iter()
                .any(|tab| tab.id == *id && (tab.busy || tab.waiting()))
        });
        if t.pending {
            return Task::none();
        }
        let fresh = t.tabs == [None; 2];
        match action {
            Action::Choose(lane, agent) if lane < 2 && agent < AGENTS.len() && fresh => {
                t.agents[lane] = agent
            }
            Action::Prompt(s) if fresh => t.prompt = s,
            Action::Test(s) => {
                t.test = s;
                t.tried = Default::default();
            }
            Action::Prepare if t.copies.is_none() => {
                t.pending = true;
                t.error.clear();
                let d = dir.clone();
                return blocking(
                    move || prepare(&d),
                    move |r| msg(Action::Ready(dir.clone(), r)),
                );
            }
            Action::Launch
                if fresh && t.agents[0] != t.agents[1] && !t.prompt.trim().is_empty() =>
            {
                let Some(pair) = t.copies.clone() else {
                    return Task::none();
                };
                let prompt = t.prompt.clone();
                let agents = t.agents;
                if prompt.len() > crate::composer::MOST
                    || !huddlemux_core::secrets::scan(&prompt).is_empty()
                {
                    t.error = "Mesaj çok uzun veya gizli bilgi içeriyor.".into();
                    return Task::none();
                }
                if !pair.iter().all(intact) {
                    t.error = GONE.into();
                    return Task::none();
                }
                t.error.clear();
                t.tried = Default::default();
                t.review = None;
                let mut tasks = Vec::new();
                for (i, tree) in pair.iter().enumerate() {
                    let sent = tree
                        .path()
                        .to_str()
                        .ok_or_else(|| "Geçersiz klasör.".to_string())
                        .and_then(|path| {
                            self.begins((path, None), AGENTS[agents[i]], prompt.clone())
                        });
                    let trial = self
                        .extra
                        .suite
                        .ghost
                        .0
                        .get_mut(&dir)
                        .expect("source trial");
                    match sent {
                        Ok((id, task)) => {
                            trial.tabs[i] = Some(id);
                            tasks.push(task)
                        }
                        Err(e) => {
                            trial.error = format!("{} · {e}", NAMES[agents[i]]);
                            break;
                        }
                    }
                }
                return Task::batch(tasks);
            }
            Action::Try if !running && !t.test.trim().is_empty() => {
                let Some(pair) = t.copies.clone() else {
                    return Task::none();
                };
                t.pending = true;
                t.review = None;
                t.tried = Default::default();
                let command = t.test.clone();
                let one = move |tree: &Worktree| {
                    attempt(tree, &command).unwrap_or_else(|why| Tried {
                        told: why,
                        ..Tried::default()
                    })
                };
                return blocking(
                    move || [one(&pair[0]), one(&pair[1])],
                    move |r| msg(Action::Tried(dir.clone(), r)),
                );
            }
            Action::Inspect(i) if !running && i < 2 => {
                let Some(pair) = &t.copies else {
                    return Task::none();
                };
                let tree = pair[i].clone();
                t.pending = true;
                t.error.clear();
                t.review = None;
                return blocking(
                    move || Review::load(&tree).map(Arc::new),
                    move |r| msg(Action::Inspected(dir.clone(), i, r)),
                );
            }
            Action::Shut => t.review = None,
            Action::Reset if !running => *t = Trial::default(),
            _ => {}
        }
        Task::none()
    }
}

/// What a copy changed, as it was at one moment. Nothing here permits an actual merge.
#[derive(Debug)]
pub struct Review {
    pub(super) impact: Result<Vec<Impact>, String>,
    pub(super) committed: Vec<diff::File>,
    pub(super) local: Vec<diff::File>,
    pub(super) truncated: bool,
}

impl Review {
    pub(super) fn load(tree: &Worktree) -> Result<Self, String> {
        if !tree.attached()? {
            return Err("Dal değişti. Kopyayı elle incele.".into());
        }
        let dir = tree.path();
        let status = git::status::status(dir)?;
        let mut truncated = status.truncated;
        let mut committed = Vec::new();
        if status.oid != tree.head() {
            let shown = git::log::show_since(dir, tree.head())?;
            truncated |= shown.cut;
            committed = diff::read(&shown.patch).0;
        }
        let (local, cut) = git::status::uncommitted(&status)?;
        truncated |= cut || local.contains(git::status::LONG);
        let impact = tree.impact();
        if !tree.attached()? || git::status::status(dir)?.oid != status.oid {
            return Err("Dal veya hedef değişti. Yeniden dene.".into());
        }
        Ok(Self {
            impact,
            committed,
            local: diff::read(&local).0,
            truncated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn independent_lanes_share_only_committed_content() {
        let temp = std::env::temp_dir().join(format!(
            "hm-ghost-{:016x}",
            huddlemux_core::cache::hash(SystemTime::now())
        ));
        let source = temp.join("repo");
        fs::create_dir_all(&source).unwrap();
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(&source)
                    .args([
                        "-c",
                        "user.name=T",
                        "-c",
                        "user.email=t@example.invalid",
                        "-c",
                        "core.hooksPath=/dev/null",
                        "-c",
                        "commit.gpgSign=false"
                    ])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        git(&["init", "--quiet", "--template="]);
        git(&["config", "--local", "core.autocrlf", "false"]);
        fs::write(source.join("base"), "committed\n").unwrap();
        git(&["add", "base"]);
        git(&["commit", "-qm", "one"]);
        fs::write(source.join("base"), "private\n").unwrap();
        fs::write(source.join(".env"), "ignored\n").unwrap();
        let pair = prepare(&source).unwrap();
        assert_ne!(pair[0].path(), pair[1].path());
        for tree in pair.iter() {
            assert_eq!(
                fs::read_to_string(tree.path().join("base")).unwrap(),
                "committed\n"
            );
            assert!(!tree.path().join(".env").exists());
        }
        fs::write(pair[0].path().join("base"), "lane-a\n").unwrap();
        let review = Review::load(&pair[0]).unwrap();
        assert_eq!(review.local[0].path, "base");
        assert!(review.committed.is_empty());
        assert!(
            review
                .impact
                .unwrap()
                .iter()
                .all(|i| i.check == git::worktree::MergeCheck::Dirty)
        );
        assert!(Review::load(&pair[1]).unwrap().local.is_empty());
        assert_eq!(
            fs::read_to_string(source.join("base")).unwrap(),
            "private\n"
        );
        crate::testing::remove_fixture(&temp).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn test_command_reports_failure_and_recent_output() {
        let result = run_test(&std::env::temp_dir(), "echo ghost-test-output; exit 7").unwrap();
        assert!(result.output.contains("ghost-test-output"), "{result:?}");
        assert!(!result.passed, "{result:?}");
    }
}
