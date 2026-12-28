//! Each comparison starts at one checked commit. Creating the worktrees,
//! submitting paid turns and executing the user's test are three separate actions.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, field, glyph, press, press_small,
    small,
};
use crate::{kit::segmented, lang::pick, view::cut};
use huddlemux_core::{
    connection::{Connection, Profile},
    git::{
        self,
        worktree::{Impact, MergeCheck, Worktree},
    },
    jobs::{Jobs, Plan},
    model::clean,
};
use iced::{
    Length::Fill,
    widget::{Column, column, row, space, text},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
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
    review: Option<Arc<Review>>,
    page: usize,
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
            review: None,
            page: 0,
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
    Inspect(usize),
    Inspected(PathBuf, Result<Arc<Review>, String>),
    Page(Option<usize>),
    Reset,
}
fn msg(a: Action) -> Msg {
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
    if !intact(tree) || !tree.attached()? {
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
    if !tree.attached()? {
        return Err("Dal değişti. Kopyayı elle incele.".into());
    }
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
            Action::Inspected(origin, result) => {
                if let Some(t) = self.extra.suite.ghost.0.get_mut(&origin) {
                    t.pending = false;
                    t.page = 0;
                    match result {
                        Ok(review) => t.review = Some(review),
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
            Action::Compare(test) if !running && (!test || !t.test.trim().is_empty()) => {
                let Some(pair) = t.copies.clone() else {
                    return Task::none();
                };
                t.pending = true;
                t.review = None;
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
                    move |r| msg(Action::Inspected(dir.clone(), r)),
                );
            }
            Action::Page(Some(n)) if t.review.as_ref().is_some_and(|r| n < r.pages.len()) => {
                t.page = n
            }
            Action::Page(None) => t.review = None,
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
                        press_small(
                            pick("Fark ve birleştirme etkisi", "Diff and merge impact"),
                            Look::Outline,
                            ready.then(|| msg(Action::Inspect(i)))
                        ),
                        small(&t.report[i], c.fg)
                    ]
                    .width(Fill)
                    .spacing(6)
                };
                body = body
                    .push(row![side(0), side(1)].spacing(16))
                    .push(
                        t.review
                            .as_ref()
                            .map(|review| review.show(t.page, c, |n| msg(Action::Page(n)))),
                    )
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
                title: super::DialogKind::Ghost.title().into(),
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

/// A read-only snapshot. Paginate by byte range so one oversized line cannot
/// dominate layout. No information from this view authorizes an actual merge.
#[derive(Debug)]
pub struct Review {
    branch: String,
    commit: String,
    impact: Result<Vec<Impact>, String>,
    patch: String,
    pub(super) pages: Vec<std::ops::Range<usize>>,
    truncated: bool,
}

fn paginate(patch: &str) -> Vec<std::ops::Range<usize>> {
    let mut pages = vec![];
    let mut start = 0;
    while start < patch.len() {
        let rest = &patch[start..];
        let limit = rest.floor_char_boundary(rest.len().min(8192));
        let bytes = rest[..limit]
            .split_inclusive('\n')
            .take(70)
            .map(str::len)
            .sum::<usize>();
        pages.push(start..start + bytes);
        start += bytes;
    }
    pages
}

impl Review {
    pub(super) fn load(tree: &Worktree) -> Result<Self, String> {
        if !tree.attached()? {
            return Err("Dal değişti. Kopyayı elle incele.".into());
        }
        let dir = tree.path();
        let status = git::status::status(dir)?;
        let mut truncated = status.truncated;
        let mut patch = String::new();
        if status.oid != tree.head() {
            let committed = git::log::show_since(dir, tree.head())?;
            truncated |= committed.cut;
            patch.push_str(&format!(
                "{} → HEAD\n{}\n",
                &tree.head()[..10],
                committed.patch
            ));
        }
        let (local, cut) = git::status::uncommitted(&status)?;
        truncated |= cut || local.contains(git::status::LONG);
        if !local.is_empty() {
            patch.push_str(pick("Yerel düzenlemeler\n", "Uncommitted changes\n"));
            patch.push_str(&local);
        }
        let impact = tree.impact();
        if !tree.attached()? || git::status::status(dir)?.oid != status.oid {
            return Err("Dal veya hedef değişti. Yeniden dene.".into());
        }
        let pages = paginate(&patch);
        Ok(Self {
            branch: tree.branch().into(),
            commit: status.oid,
            patch,
            pages,
            truncated,
            impact,
        })
    }
    pub(super) fn show(&self, page: usize, c: Ink, nav: impl Fn(Option<usize>) -> Msg) -> El<'_> {
        let mut body = Column::new().spacing(5).push(
            row![
                small(format!("{} · {}", self.branch, cut(&self.commit, 12)), c.fg),
                space().width(Fill),
                press_small(pick("Kapat", "Close"), Look::Plain, Some(nav(None)))
            ]
            .align_y(iced::Alignment::Center),
        );
        body=body.push(small(pick(
            "Son kontrol · Aynı depodaki işlerin kayıtlı sürümleri karşılaştırıldı. Değişikliklerden sonra tekrar kontrol et. Git sürücüleri çalışabilir. Birleştirme yapılmaz.",
            "Last check · Compares committed tips in the same repository. Check again after changes. Git drivers may run. No branches are merged."), c.muted));
        let unknown = pick("Denetlenemedi", "Not checked");
        match &self.impact {
            Err(why) => body = body.push(small(format!("{unknown} · {}", clean(why)), c.gold)),
            Ok(items) => {
                for item in items {
                    let (message, tone) = match &item.check {
                        MergeCheck::Clean => (
                            pick("Metin çakışması yok", "No textual conflicts").to_owned(),
                            c.success,
                        ),
                        MergeCheck::Dirty => (
                            pick(
                                "Yerel düzenlemeler var · Denetlenemedi",
                                "Uncommitted changes · Not checked",
                            )
                            .to_owned(),
                            c.gold,
                        ),
                        MergeCheck::Conflict(files) => (
                            format!(
                                "{} ({}) · {}",
                                pick("Çakışma", "Conflict"),
                                files.len(),
                                cut(&clean(&files.join(", ")), 380)
                            ),
                            c.red,
                        ),
                        MergeCheck::Unknown(why) => {
                            (format!("{unknown} · {}", cut(&clean(why), 180)), c.gold)
                        }
                    };
                    body = body.push(small(
                        format!(
                            "{} · {} · {message}",
                            clean(&item.target),
                            cut(&item.target_head, 12)
                        ),
                        tone,
                    ));
                }
            }
        }
        if self.truncated {
            body = body.push(small(
                pick(
                    "Büyük farkın bir bölümü sığmadı. Dosyaları çalışma ağacında incele.",
                    "Part of the diff exceeded the limit. Review the files in the worktree.",
                ),
                c.gold,
            ));
        }
        if let Some(range) = self.pages.get(page) {
            let controls = row![
                press_small(
                    "‹",
                    Look::Outline,
                    page.checked_sub(1).map(|n| nav(Some(n)))
                ),
                small(format!("{} / {}", page + 1, self.pages.len()), c.muted),
                press_small(
                    "›",
                    Look::Outline,
                    (page + 1 < self.pages.len()).then(|| nav(Some(page + 1)))
                )
            ]
            .align_y(iced::Alignment::Center)
            .spacing(5);
            body = body.push(controls);
            for line in self.patch[range.clone()].lines() {
                let tone = match line.as_bytes().first() {
                    Some(b'+') => c.success,
                    Some(b'-') => c.red,
                    Some(b'@') => c.copper,
                    _ => c.fg,
                };
                body = body.push(text(line).font(crate::fonts::mono()).size(12).color(tone));
            }
        } else {
            body = body.push(small(
                pick("Gösterilecek yama yok.", "No patch to display."),
                c.muted,
            ));
        }
        body.into()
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
        let review = Review::load(&pair[0]).unwrap();
        assert!(review.patch.contains("+lane-a"));
        assert!(
            review
                .impact
                .unwrap()
                .iter()
                .all(|i| i.check == MergeCheck::Dirty)
        );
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

    #[test]
    fn full_review_paginates_mixed_unicode_without_dropping_content() {
        let patch = format!("{}{}", "ç漢字".repeat(10000), "hello\n".repeat(800));
        let pages = paginate(&patch);
        assert!(pages.len() > 10);
        assert!(pages.iter().all(|p| p.len() <= 8192));
        assert_eq!(
            pages.into_iter().map(|r| &patch[r]).collect::<String>(),
            patch
        );
    }
}
