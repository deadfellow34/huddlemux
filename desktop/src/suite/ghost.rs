//! Each comparison starts at one checked commit. Creating the worktrees,
//! submitting paid turns and executing the user's test are three separate actions.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, field, glyph, press, press_small,
    small,
};
use crate::{kit::segmented, view::cut};
use huddlemux_core::{
    connection::{Connection, Profile},
    git::{self, worktree::Worktree},
    jobs::{Jobs, Plan},
    model::clean,
};
use iced::{
    Length::Fill,
    widget::{column, row},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const AGENTS: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];
const NAMES: [&str; 3] = ["Claude", "Codex", "AGY"];

#[derive(Default)]
pub struct State(HashMap<PathBuf, Trial>);

struct Trial {
    prompt: String,
    test: String,
    agents: [usize; 2],
    copies: Option<[Worktree; 2]>,
    tabs: [Option<u64>; 2],
    report: [String; 2],
    pending: bool,
    error: String,
}

impl Default for Trial {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            test: String::new(),
            agents: [0, 1],
            copies: None,
            tabs: [None; 2],
            report: Default::default(),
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
    Compare(bool),
    Report(PathBuf, [String; 2]),
    Reset,
}
fn msg(a: Action) -> Msg {
    Act::Ghost(a).into()
}

fn prepare(dir: &Path) -> Result<Box<[Worktree; 2]>, String> {
    let tag = huddlemux_core::cache::hash((std::process::id(), SystemTime::now()));
    let a = Worktree::prepare(dir, &format!("ghost-{tag:016x}-a"))?;
    let b = Worktree::prepare(dir, &format!("ghost-{tag:016x}-b"))?;
    if a.root().canonicalize().ok() != Some(dir.canonicalize().map_err(|e| e.to_string())?) {
        return Err("Git deposunun kök klasörünü aç.".into());
    }
    if a.head() != b.head() || a.root() != b.root() {
        return Err("Başlangıç commit’i değişti.".into());
    }
    if !a.along().is_empty() || !b.along().is_empty() {
        return Err("Yerel dosyaların otomatik kopyalanmasını önlemek için .worktreeinclude içeren projelerde bu işlem kapalı.".into());
    }
    a.clone().apply(dir)?;
    b.clone()
        .apply(dir)
        .map_err(|e| format!("{e} · A: {}", a.path().display()))?;
    Ok(Box::new([a, b]))
}

fn intact(tree: &Worktree) -> bool {
    let p = tree.path();
    !p.is_symlink() && p.join(".git").symlink_metadata().is_ok_and(|m| m.is_file())
}

fn run_test(dir: &Path, cmd: &str) -> Result<String, String> {
    let plan = Plan::new(dir, &format!("!{cmd}"))?;
    // Dropping a timed-out Jobs instance terminates its entire process group.
    let mut jobs = Jobs::default();
    jobs.run(plan)?;
    let start = Instant::now();
    while jobs.poll().is_none() {
        if start.elapsed() >= Duration::from_secs(300) {
            return Err("Test zaman aşımı (5 dk)".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let job = &jobs.jobs[0];
    let output = job.text();
    let tail = output
        .lines()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|s| clean(&cut(s, 130)))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "{} · {:.1}s\n{}",
        crate::lang::say(&job.state),
        start.elapsed().as_secs_f64(),
        tail
    ))
}

fn excerpt(patch: &str, truncated: bool) -> String {
    let mut lines = patch.lines();
    let mut result = lines
        .by_ref()
        .take(48)
        .map(|s| clean(&cut(s, 130)))
        .collect::<Vec<_>>()
        .join("\n");
    if truncated || lines.next().is_some() {
        result.push_str("\n…")
    }
    result
}

fn report(tree: &Worktree, command: Option<&str>) -> Result<String, String> {
    if !intact(tree) {
        return Err("Çalışma ağacı bulunamadı.".into());
    }
    let dir = tree.path();
    let status = git::status::status(dir)?;
    if status.branch() != Some(tree.branch()) {
        return Err("Dal değişti. Kopyayı elle incele.".into());
    }
    let test = command
        .map(|cmd| run_test(dir, cmd).unwrap_or_else(|e| format!("✕ {e}")))
        .unwrap_or_default();
    let mut result = test;
    let status = git::status::status(dir)?;
    if status.oid != tree.head() {
        let shown = git::log::show_since(dir, tree.head())?;
        result.push_str(&format!("\nHEAD\n{}\n", excerpt(&shown.patch, shown.cut)));
    }
    let (patch, truncated) = git::status::uncommitted(&status)?;
    let stats = git::info(dir, "status")?;
    result.push_str(&format!(
        "\n{}\n{}",
        excerpt(&stats, status.truncated),
        excerpt(&patch, truncated)
    ));
    Ok(result)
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
            Action::Report(origin, r) => {
                if let Some(t) = self.extra.suite.ghost.0.get_mut(&origin) {
                    t.pending = false;
                    t.report = r;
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
                t.report = Default::default();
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
                    t.error = "Çalışma ağacı bulunamadı.".into();
                    return Task::none();
                }
                t.error.clear();
                t.report = Default::default();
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
            Action::Compare(test) if !running && (!test || !t.test.trim().is_empty()) => {
                let Some(pair) = t.copies.clone() else {
                    return Task::none();
                };
                t.pending = true;
                t.report = Default::default();
                let command = test.then(|| t.test.clone());
                return blocking(
                    move || {
                        pair.map(|tree| {
                            report(&tree, command.as_deref()).unwrap_or_else(|e| format!("✕ {e}"))
                        })
                    },
                    move |r| msg(Action::Report(dir.clone(), r)),
                );
            }
            Action::Reset if !running => *t = Trial::default(),
            _ => {}
        }
        Task::none()
    }
    pub(super) fn ghost_card(&self, c: Ink) -> El<'_> {
        let mut body=column![small("Aynı Git commit’inden iki dal oluşturur. Yerel düzenlemeler taşınmaz. Git filtreleri çalışabilir. Kopyalar ve dallar diskte kalır.",c.muted)].spacing(9);
        if let Some(t) = self
            .extra
            .suite
            .ghost
            .0
            .get(&self.current().chat.cwd)
            .filter(|_| self.current().ssh.is_none() && self.may_work())
        {
            let fresh = t.tabs == [None; 2];
            let running = t.tabs.iter().flatten().any(|id| {
                self.tabs
                    .iter()
                    .any(|tab| tab.id == *id && (tab.busy || tab.waiting()))
            });
            let ready = !t.pending && !running;
            if fresh {
                let pick = |lane: usize| {
                    segmented(
                        NAMES.iter().enumerate().map(|(i, &name)| {
                            (name, t.agents[lane] == i, msg(Action::Choose(lane, i)))
                        }),
                        c,
                    )
                };
                body = body
                    .push(
                        row![small("A", c.fg), pick(0), small("B", c.fg), pick(1)]
                            .spacing(8)
                            .align_y(iced::Alignment::Center),
                    )
                    .push(
                        field("İki ajana da gönderilecek görev", &t.prompt)
                            .on_input(|s| msg(Action::Prompt(s))),
                    );
            } else {
                body = body.push(small(cut(&t.prompt, 200), c.fg));
            }
            if let Some(pair) = &t.copies {
                body = body.push(small(format!("HEAD · {}", &pair[0].head()[..10]), c.muted));
                if fresh {
                    body=body.push(small("İki ajan da token kullanır. Ayrı klasörler sistem erişimini sınırlamaz.",c.gold))
                     .push(press("İki ajanı başlat",Look::Primary,(ready&&t.agents[0]!=t.agents[1]&&!t.prompt.trim().is_empty()).then(||msg(Action::Launch))));
                }
                let side = |i: usize| {
                    let tab =
                        t.tabs[i].and_then(|id| self.tabs.iter().position(|tab| tab.id == id));
                    column![
                        small(
                            format!(
                                "{} · {}",
                                if i == 0 { "A" } else { "B" },
                                NAMES[t.agents[i]]
                            ),
                            c.fg
                        ),
                        small(pair[i].path().display().to_string(), c.muted),
                        tab.map(|n| press_small("Sohbeti aç", Look::Outline, Some(Msg::Select(n)))),
                        small(&t.report[i], c.fg)
                    ]
                    .width(Fill)
                    .spacing(6)
                };
                body = body
                    .push(row![side(0), side(1)].spacing(16))
                    .push(
                        field("İsteğe bağlı yerel test komutu", &t.test)
                            .on_input(|s| msg(Action::Test(s))),
                    )
                    .push(
                        row![
                            press_small(
                                "Farkları karşılaştır",
                                Look::Outline,
                                ready.then(|| msg(Action::Compare(false)))
                            ),
                            press_small(
                                "İkisinde de test et",
                                Look::Outline,
                                (ready && !t.test.trim().is_empty())
                                    .then(|| msg(Action::Compare(true)))
                            ),
                            press_small(
                                "Yeni karşılaştırma",
                                Look::Plain,
                                ready.then(|| msg(Action::Reset))
                            )
                        ]
                        .spacing(6),
                    );
            } else {
                body = body.push(press(
                    "İki çalışma ağacı oluştur",
                    Look::Primary,
                    ready.then(|| msg(Action::Prepare)),
                ));
            }
            if !t.error.is_empty() {
                body = body.push(small(&t.error, c.red))
            }
            if t.pending || running {
                body = body.push(small("Çalışıyor…", c.muted))
            }
        } else {
            body = body.push(small("Yazılabilir yerel bir Git projesi aç.", c.gold))
        }
        self.dialog(
            Dialog {
                title: "Ghost Workspace".into(),
                sign: glyph("branch", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 760.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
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
        assert!(report(&pair[0], None).unwrap().contains("+lane-a"));
        assert!(!report(&pair[1], None).unwrap().contains("lane-a"));
        assert_eq!(
            fs::read_to_string(source.join("base")).unwrap(),
            "private\n"
        );
        fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn test_command_reports_failure_and_recent_output() {
        let result = run_test(&std::env::temp_dir(), "echo ghost-test-output; exit 7").unwrap();
        assert!(result.contains("ghost-test-output"), "{result}");
        assert!(result.contains('7'), "{result}");
    }

    #[test]
    fn output_limit_is_visible() {
        let output = excerpt(&"a\n".repeat(100), false);
        assert_eq!(output.lines().count(), 49);
        assert!(output.ends_with('…'));
    }
}
