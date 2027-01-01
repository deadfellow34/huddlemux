//! Stage barriers are implicit in row order. No back edges, each node launches at
//! most once per start. Replaying a failed stage requires an explicit user action.
use super::*;
use crate::lang::pick;
use crate::suite::ghost::Review;
use huddlemux_core::git::worktree::Worktree;
use huddlemux_core::{cache, git, secrets, system};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime},
};

type Receipt = (u64, Option<u64>);
type Check = Result<(bool, i32, String, Option<Receipt>), String>;
const RECOVERY: &str = "Bu projede kayıtlı bir zincir bulunamadı.";
const LIMIT: &str = "Adımın süre, token veya harcama sınırı doldu.";
pub(in crate::suite) const MISSING_COST: &str =
    "Bu modelin fiyatı bilinmiyor, bu yüzden dolar sınırı tam uygulanamaz.";
const NEED_AGENT: &str =
    "Asistan hazır değil. Kurulumunu ve girişini kontrol et veya başka bir asistan seç.";
const NEED_VERIFY: &str = "Test komutunu ve proje bağlantısını kontrol et.";
pub(in crate::suite) const MAX_ROWS: usize = 32;
pub(in crate::suite) const ENGINES: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];
pub(in crate::suite) const GATES: [&str; 3] =
    ["Önceki başarılıysa", "Önceki hata verdiyse", "Her durumda"];
pub(in crate::suite) const SHARES: [&str; 3] = [
    "Yanıtın tamamını",
    "Yanıtın özetini",
    "Hiçbir şey, yalnızca görevi",
];

pub(in crate::suite) const NO_MATCHING_STAGE: &str =
    "Önceki adımın sonucuna uyan bir adım yok. Adımların koşullarına bak.";

pub(super) enum Start {
    Fresh,
    Resume,
}

#[derive(Clone, Debug)]
pub enum Flow {
    Edit(usize),
    Shift(usize, usize),
    Remove(usize),
    Add,
    Gate(usize, u8),
    Agent(usize, usize),
    Share(usize, u8),
    Text(usize, u8, String),
    Parallel(usize),
    Isolate(usize),
    ApproveSetup(usize),
    Prepared(usize, Arc<AtomicBool>, Result<Box<Worktree>, String>),
    Inspect(usize),
    Inspected(Arc<Worktree>, Result<Arc<Review>, String>),
    /// Away from the changes of a step.
    Shut,
    Strict(usize),
    Scan,
    Limit(usize),
    Pause,
    Resume,
    Load,
    Checked(u64, Check),
    Refresh,
    Refreshed(u64, Option<u64>),
}

impl From<Flow> for Msg {
    fn from(f: Flow) -> Self {
        Act::Flow(f).into()
    }
}

#[derive(Default, Clone)]
pub(in crate::suite) struct Config {
    pub(in crate::suite) parallel: bool,
    /// The first row pins its stage's checkout commit, even if that row
    /// itself uses the shared folder. Rewinding restores the original pin.
    pub(in crate::suite) stage_base: Option<String>,
    pub(in crate::suite) isolated: bool,
    pub(in crate::suite) setup: String,
    pub(in crate::suite) approval: Option<Project>,
    // Only a human-readable receipt is persisted. Loaded paths are never used
    // as launch targets. Every retried writer gets a fresh checkout.
    pub(in crate::suite) receipt: String,
    pub(in crate::suite) checkout: Option<(Project, Arc<Worktree>)>,
    pub(in crate::suite) gate: u8,
    pub(in crate::suite) share: u8,
    pub(in crate::suite) model: String,
    pub(in crate::suite) effort: String,
    pub(in crate::suite) minutes: String,
    pub(in crate::suite) dollars: String,
    pub(in crate::suite) tokens: String,
    pub(in crate::suite) strict: bool,
}
impl Config {
    pub(in crate::suite) fn bounds(&self) -> Result<(u64, f64, u64), String> {
        let tokens = if self.tokens.is_empty() {
            0
        } else {
            self.tokens
                .parse::<u64>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or("Token sınırı pozitif olmalı.")?
        };
        let integer = if self.minutes.is_empty() {
            Some(0)
        } else {
            self.minutes
                .parse::<u64>()
                .ok()
                .filter(|m| (1..=1440).contains(m))
        };
        let cost = if self.dollars.is_empty() {
            Some(0.)
        } else {
            self.dollars
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.)
        };
        integer
            .zip(cost)
            .map(|(m, d)| (m, d, tokens))
            .ok_or_else(|| {
                "Süre 1–1440 dakika ve maliyet pozitif olmalı. Sınırsız için boş bırak.".into()
            })
    }
}

pub(in crate::suite) struct Active {
    pub(in crate::suite) run: Run,
    pub(in crate::suite) start: Instant,
    pub(in crate::suite) minutes: u64,
    pub(in crate::suite) dollars: f64,
    pub(in crate::suite) tokens: u64,
}
pub(in crate::suite) struct Preparing {
    pub(in crate::suite) step: usize,
    pub(in crate::suite) start: Instant,
    pub(in crate::suite) cancel: Arc<AtomicBool>,
    pub(in crate::suite) stop: std::sync::mpsc::Sender<()>,
}

pub(in crate::suite) struct Inspection {
    pub(in crate::suite) tree: Arc<Worktree>,
    pub(in crate::suite) result: Option<Result<Arc<Review>, String>>,
}

fn prepare_writer(
    project: &Project,
    base: Option<&str>,
    cancel: &AtomicBool,
    setup: &str,
    stop: std::sync::mpsc::Receiver<()>,
) -> Result<Worktree, String> {
    if project.space.is_some() || cancel.load(Ordering::Relaxed) {
        return Err("İptal edildi.".into());
    }
    let dir = Path::new(&project.dir);
    let name = format!(
        "flow-{:016x}",
        cache::hash((std::process::id(), SystemTime::now()))
    );
    let tree = Worktree::isolated(dir, &name)?;
    if base.is_some_and(|id| id != tree.head()) {
        return Err("Başlangıç commit’i değişti.".into());
    }
    tree.create_isolated(dir, cancel)?;
    let path = tree.path();
    let setup_result = (|| {
        if !setup.trim().is_empty() {
            let (ok, code, tail) =
                local_check(path, setup, stop, std::time::Duration::from_secs(300))?;
            if !ok {
                return Err(format!(
                    "{} ({code}) · {}",
                    pick("Hazırlık başarısız", "Setup failed"),
                    cut(&secrets::redact(&tail), 280)
                ));
            }
        }
        if !tree.attached()? {
            return Err("Dal veya hedef değişti. Yeniden dene.".into());
        }
        Ok(())
    })();
    setup_result.map_err(|why| format!("{why} · {}", path.display()))?;
    Ok(tree)
}

pub(in crate::suite) struct Graph {
    pub(in crate::suite) settings: Vec<Config>,
    pub(in crate::suite) limit: usize,
    pub(in crate::suite) project: Option<Project>,
    pub(in crate::suite) edit: Option<usize>,
    pub(in crate::suite) active: BTreeMap<usize, Active>,
    pub(in crate::suite) preparing: Option<Preparing>,
    pub(in crate::suite) ready: Option<usize>,
    pub(in crate::suite) inspection: Option<Inspection>,
    pub(in crate::suite) pause: bool,
    pub(in crate::suite) stop: bool,
    pub(in crate::suite) first: usize,
    pub(in crate::suite) next: usize,
    pub(in crate::suite) end: usize,
    pub(in crate::suite) input: String,
    pub(in crate::suite) answers: BTreeMap<usize, String>,
    pub(in crate::suite) failed: bool,
    pub(in crate::suite) warning: bool,
    pub(in crate::suite) unpriced: bool,
    pub(in crate::suite) blockers: Vec<String>,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            settings: vec![],
            limit: 2,
            project: None,
            edit: None,
            active: BTreeMap::new(),
            preparing: None,
            ready: None,
            inspection: None,
            pause: false,
            stop: false,
            first: 0,
            next: 0,
            end: 0,
            input: String::new(),
            answers: BTreeMap::new(),
            failed: false,
            warning: false,
            unpriced: false,
            blockers: vec![],
        }
    }
}
impl Graph {
    pub(super) fn reset_recovery(&mut self) {
        self.inspection = None;
        for rule in &mut self.settings {
            rule.stage_base = None;
        }
        self.input.clear();
        self.first = 0;
        self.project = None;
        self.answers.clear();
    }
    /// Its end was asked for.
    pub(super) fn stops(&self) -> bool {
        self.stop
    }
    pub(super) fn target(&self) -> Option<&Project> {
        self.project.as_ref()
    }
    pub(super) fn verifies(&self, run: &Run, project: Option<&Project>) -> bool {
        project == Some(&run.project)
            || (project.is_some()
                && self.project.as_ref() == project
                && self
                    .active
                    .iter()
                    .any(|(&i, active)| self.settings[i].isolated && active.run == *run))
    }
    pub(super) fn live_runs(&mut self) -> impl Iterator<Item = &mut Run> {
        self.active.values_mut().map(|a| &mut a.run)
    }
    fn stage_end(&self, first: usize) -> usize {
        (first + 1..self.settings.len())
            .find(|&i| !self.settings[i].parallel)
            .unwrap_or(self.settings.len())
    }
    pub(in crate::suite) fn stage_complete(&self, steps: &[PipeStep]) -> bool {
        (self.first..self.stage_end(self.first))
            .all(|i| steps[i].done && self.answers.contains_key(&i))
    }
    fn stage(&mut self, first: usize, keep_stage: bool) {
        self.first = first;
        self.next = first;
        self.end = self.stage_end(first);
        self.ready = None;
        self.inspection = None;
        if !keep_stage {
            for rule in &mut self.settings[first..] {
                rule.stage_base = None;
            }
        }
        self.answers.retain(|&i, _| i < first);
        self.failed = false;
    }
    fn stage_output(&self, start: usize, end: usize) -> String {
        self.answers
            .range(start..end)
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    fn invalidate(&mut self, steps: &mut [PipeStep], index: usize) {
        if !steps[index].done && !steps[index].failed {
            return;
        }
        let start = (0..=index)
            .rev()
            .find(|&i| !self.settings[i].parallel)
            .unwrap_or(0);
        let end = self.stage_end(start);
        if start < self.first {
            // Older saves only stored the latest stage. Never pass its output
            // backwards to an edited step if its original input is unavailable.
            let previous = (0..start).rev().find(|&i| steps[i].done || steps[i].failed);
            if (0..end).any(|i| {
                i != index && (steps[i].done || steps[i].failed) && !self.answers.contains_key(&i)
            }) {
                self.reset_recovery();
                for step in steps {
                    step.done = false;
                    step.failed = false;
                    step.tab = None;
                }
                return;
            }
            self.input = previous
                .map(|i| {
                    let first = (0..=i)
                        .rev()
                        .find(|&j| !self.settings[j].parallel)
                        .unwrap_or(0);
                    self.stage_output(first, start)
                })
                .unwrap_or_default();
            self.first = start;
        }
        for (i, step) in steps.iter_mut().enumerate() {
            if i == index || i >= end {
                self.answers.remove(&i);
                step.done = false;
                step.failed = false;
                step.tab = None;
            }
        }
    }
    fn skip_completed(&mut self) {
        while self.next < self.end && self.answers.contains_key(&self.next) {
            self.next += 1;
        }
    }
    fn next_stage(&self, from: usize, failed: bool) -> Option<usize> {
        (from..self.settings.len()).find(|&i| {
            let rule = &self.settings[i];
            !rule.parallel && (rule.gate == 2 || (rule.gate == 1) == failed)
        })
    }
    pub(in crate::suite) fn resume_stage(&self, steps: &[PipeStep]) -> Option<usize> {
        if self.first == 0 {
            return Some(0);
        }
        // Gates may change while paused, including those of skipped branches.
        // The outcome belongs to the entire preceding stage.
        let previous = (0..self.first)
            .rev()
            .find(|&i| !self.settings[i].parallel && (steps[i].done || steps[i].failed))?;
        let failed = steps[previous..self.first].iter().any(|s| s.failed);
        self.next_stage(self.stage_end(previous), failed)
    }
    fn summary(&self, first: usize, steps: &[PipeStep]) -> String {
        const BUDGET: usize = 2000;
        // Old saves only retain a combined input. Do not invent agent labels
        // or borrow from an earlier stage if individual reports are missing.
        let Some(last) = (0..first).rev().find(|&i| steps[i].done || steps[i].failed) else {
            return cut(&self.input, BUDGET);
        };
        let start = (0..=last)
            .rev()
            .find(|&i| !self.settings[i].parallel)
            .unwrap_or(0);
        let reports = self.answers.range(start..=last).collect::<Vec<_>>();
        if reports.len()
            != steps[start..=last]
                .iter()
                .filter(|s| s.done || s.failed)
                .count()
        {
            return cut(&self.input, BUDGET);
        }
        // Reserve every heading first. Short reports release their spare
        // characters to longer siblings, independent of completion order.
        let headings = reports
            .iter()
            .map(|&(&i, _)| {
                let state = if steps[i].failed { "✕" } else { "✓" };
                format!("#{} {} {state} ", i + 1, short_name(steps[i].conn))
            })
            .collect::<Vec<_>>();
        let mut left = BUDGET
            - headings
                .iter()
                .map(|s| s.chars().count() + 1)
                .sum::<usize>();
        let mut order = reports
            .iter()
            .enumerate()
            .map(|(n, (_, s))| (s.chars().count(), n))
            .collect::<Vec<_>>();
        order.sort_unstable();
        let mut lines = headings;
        for (rank, (length, n)) in order.into_iter().enumerate() {
            let room = length.min(left / (reports.len() - rank));
            lines[n].push_str(&cut(reports[n].1, room));
            left -= room;
        }
        lines.join("\n")
    }
    fn payload(&self, first: usize, goal: &str, steps: &[PipeStep]) -> String {
        if first == 0 || self.settings[first].share == 2 {
            return goal.to_string();
        }
        let details = if self.settings[first].share == 1 {
            self.summary(first, steps)
        } else {
            self.input.clone()
        };
        format!("Ana hedef:\n{goal}\n\nÖnceki adımın çıktısı:\n{details}")
    }
}

#[derive(Default)]
pub(in crate::suite) struct Evidence {
    pub(in crate::suite) before: Option<u64>,
    pub(in crate::suite) current: Option<u64>,
}

pub(super) fn stamp(dir: &Path) -> Option<u64> {
    let s = git::status::status(dir).ok()?;
    if s.truncated {
        return None;
    }
    let paths = s.changes.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    Some(git::message::stamp(&s, &paths))
}

fn file(project: &Project) -> Option<PathBuf> {
    let home = system::own().ok()?.join("workflows");
    if home.is_symlink() || system::private(&home).is_err() {
        return None;
    }
    Some(home.join(format!("{:016x}.json", cache::hash(project.storage_key()))))
}

impl PipelineState {
    fn encode(&self, project: &Project) -> Value {
        let g = &self.flow;
        let rows = self
            .steps
            .iter()
            .zip(&g.settings)
            .enumerate()
            .map(|(i, (step, rule))| {
                let answer = g
                    .answers
                    .get(&i)
                    .filter(|_| step.done || (i < g.first && step.failed))
                    .map(|text| secrets::redact(text));
                json!({
                    "role":step.role, "agent":step.conn.provider().bin(), "task":step.instruction,
                    "parallel":rule.parallel, "gate":rule.gate, "share":rule.share,
                    "isolated":rule.isolated, "receipt":rule.receipt, "setup":rule.setup,
                    "stage_base":rule.stage_base,
                    "model":rule.model, "effort":rule.effort,
                    "minutes":rule.minutes, "dollars":rule.dollars,
                    "tokens":rule.tokens, "strict":rule.strict,
                    "done":step.done, "failed":step.failed, "answer":answer
                })
            })
            .collect::<Vec<_>>();
        let resume = self.running || g.first > 0 || !g.answers.is_empty() || g.stop;
        json!({
            "v":1, "space":project.space, "dir":project.dir, "goal":self.prompt,
            "limit":g.limit, "first":g.first, "resume":resume,
            "input":secrets::redact(&g.input), "rows":rows
        })
    }
    fn decode(project: &Project, v: &Value) -> Option<Self> {
        if v["v"] != 1 || v["space"] != json!(project.space) || v["dir"] != project.dir {
            return None;
        }
        let rows = v["rows"].as_array()?;
        let first = usize::try_from(v["first"].as_u64()?).ok()?;
        if rows.len() > MAX_ROWS || first >= rows.len() {
            return None;
        }
        let mut p = Self {
            preset: None,
            prompt: v["goal"].as_str()?.to_owned(),
            steps: vec![],
            ..Default::default()
        };
        for (i, r) in rows.iter().enumerate() {
            let agent = ENGINES
                .into_iter()
                .find(|c| c.provider().bin() == r["agent"].as_str().unwrap_or_default())?;
            p.steps.push(PipeStep {
                role: r["role"].as_str()?.to_owned(),
                instruction: r["task"].as_str()?.to_owned(),
                conn: agent,
                tab: None,
                done: i < first && r["done"] == true,
                failed: i < first && r["failed"] == true,
            });
            if (r["done"] == true || (i < first && r["failed"] == true))
                && let Some(answer) = r["answer"].as_str()
            {
                p.flow.answers.insert(i, answer.into());
                p.steps[i].done = r["done"] == true;
            }
            let rule = Config {
                parallel: i > 0 && r["parallel"] == true,
                isolated: r["isolated"] == true,
                stage_base: match &r["stage_base"] {
                    Value::Null => None,
                    Value::String(id)
                        if matches!(id.len(), 40 | 64)
                            && id.bytes().all(|b| b.is_ascii_hexdigit()) =>
                    {
                        Some(id.clone())
                    }
                    _ => return None,
                },
                receipt: r["receipt"].as_str().unwrap_or_default().into(),
                checkout: None,
                setup: r["setup"].as_str().unwrap_or_default().into(),
                approval: None,
                gate: r["gate"].as_u64()?.min(2) as u8,
                share: r["share"].as_u64()?.min(2) as u8,
                model: r["model"].as_str()?.into(),
                effort: r["effort"].as_str()?.into(),
                minutes: r["minutes"].as_str()?.into(),
                dollars: r["dollars"].as_str()?.into(),
                tokens: r["tokens"].as_str().unwrap_or_default().into(),
                strict: r["strict"] == true,
            };
            rule.bounds().ok()?;
            p.flow.settings.push(rule);
        }
        if p.flow.settings[first].parallel {
            return None;
        }
        p.flow.limit = v["limit"].as_u64()?.clamp(1, 4) as usize;
        p.flow.first = first;
        p.flow.input = v["input"].as_str()?.into();
        p.flow.project = (v["resume"] == true).then(|| project.clone());
        Some(p)
    }
    fn save(&mut self) {
        if cfg!(test) {
            return;
        }
        let Some(project) = self.flow.project.as_ref() else {
            return;
        };
        let save = || {
            let path = file(project)?;
            let bytes = serde_json::to_vec(&self.encode(project)).ok()?;
            if bytes.len() > 1024 * 1024
                || path.is_symlink()
                || !secrets::scan(&self.prompt).is_empty()
                || self.steps.iter().any(|s| {
                    !secrets::scan(&s.instruction).is_empty() || !secrets::scan(&s.role).is_empty()
                })
                || self.flow.settings.iter().any(|r| {
                    !secrets::scan(&r.model).is_empty()
                        || !secrets::scan(&r.effort).is_empty()
                        || !secrets::scan(&r.setup).is_empty()
                })
            {
                return None;
            }
            system::atomic(&path, &bytes).ok()
        };
        self.flow.warning = save().is_none();
    }
}

impl App {
    pub(crate) fn repeated_flow_pause(&self) -> Option<Msg> {
        let p = &self.extra.suite.pipeline;
        (p.running
            && !p.flow.pause
            && p.flow
                .active
                .values()
                .any(|step| step.run.matches(self, self.current())))
        .then(|| Flow::Pause.into())
    }
    pub(in crate::suite) fn cancel_run(&mut self, run: &Run) -> Task<Msg> {
        let Some(pos) = self.tabs.iter().position(|t| run.matches(self, t)) else {
            return Task::none();
        };
        let v = &mut self.extra.suite.verify;
        let waiting = v.queue.len();
        v.queue.retain(|x| x != run);
        if v.queue.len() < waiting {
            // It was not checked, so it does not count as done.
            v.failed.insert(run.tab, run.turn);
        }
        if v.active.as_ref() == Some(run) {
            v.stop_active();
        }
        v.attempts.remove(&run.tab);
        let t = &mut self.tabs[pos];
        if !t.busy || t.cancelled {
            return Task::none();
        }
        if t.ssh.is_some() {
            let prev = (self.active, self.page);
            (self.active, self.page) = (pos, crate::app::Page::Chat);
            let task = self.ssh_route(&Msg::Cancel).unwrap_or_else(Task::none);
            (self.active, self.page) = prev;
            return task;
        }
        if let Some(handle) = &t.worker {
            handle.cancel();
            t.cancelled = true;
            t.pending.clear();
            t.notice = crate::app::STOPPING.into();
        }
        Task::none()
    }
    pub(super) fn cancel_pipeline(&mut self) -> Task<Msg> {
        let p = &mut self.extra.suite.pipeline;
        p.flow.stop = true;
        if let Some(prep) = &p.flow.preparing {
            prep.cancel.store(true, Ordering::Relaxed);
            let _ = prep.stop.send(());
        }
        let runs = p
            .flow
            .active
            .values()
            .map(|a| a.run.clone())
            .collect::<Vec<_>>();
        Task::batch(
            runs.iter()
                .map(|run| self.cancel_run(run))
                .collect::<Vec<_>>(),
        )
    }

    pub(in crate::suite) fn provider_ready(&self, project: &Project, agent: Connection) -> bool {
        if project.space.is_some() {
            return project == &self.automation_project(self.current())
                && self.ssh_installed(agent);
        }
        use crate::probes::State;
        matches!(
            self.diagnostics.state(agent, Path::new(&project.dir)),
            State::Here | State::Works
        )
    }

    fn preflight(&self, idx: usize, project: &Project, keep_stage: bool) -> Vec<String> {
        let p = &self.extra.suite.pipeline;
        let mut failures = Vec::new();
        if !self.project_writable(project)
            || (project.space.is_none()
                && std::fs::metadata(&project.dir)
                    .ok()
                    .is_none_or(|m| !m.is_dir() || m.permissions().readonly()))
        {
            failures.push("Projeye ulaşılamıyor veya yazma izni kapalı.".into());
        }
        // A completed last stage can finish without launching another job.
        let launches = !keep_stage
            || !p.flow.stage_complete(&p.steps)
            || p.flow.next_stage(p.flow.stage_end(idx), false).is_some();
        if !launches {
            return failures;
        }
        if let Err(reason) = self.check_job_budget() {
            failures.push(reason);
        }
        for (i, step) in p
            .steps
            .iter()
            .enumerate()
            .skip(idx)
            .filter(|(i, s)| !keep_stage || !s.done || !p.flow.answers.contains_key(i))
        {
            let label = format!("{}. {}", i + 1, short_name(step.conn));
            if project.space.is_some() && p.flow.settings.get(i).is_some_and(|r| r.isolated) {
                failures.push(
                    pick(
                        "Ayrı kopya için bu bilgisayardaki bir Git projesini aç.",
                        "Open a Git project on this computer to use a separate copy.",
                    )
                    .into(),
                );
            }
            if let Some(rule) = p
                .flow
                .settings
                .get(i)
                .filter(|r| r.isolated && !r.setup.trim().is_empty())
                && (rule.approval.as_ref() != Some(project)
                    || !secrets::scan(&rule.setup).is_empty())
            {
                failures.push(format!(
                    "{label} · {}",
                    pick(
                        "Hazırlık komutunu ve izinleri kontrol et.",
                        "Check the setup command and its approval."
                    )
                ));
            }
            if !self.provider_ready(project, step.conn) {
                failures.push(format!("{label} · {}", crate::lang::say(NEED_AGENT)));
            }
            if !secrets::scan(&step.instruction).is_empty() || !secrets::scan(&p.prompt).is_empty()
            {
                failures.push(format!(
                    "{label} · {}",
                    crate::lang::say("Olası gizli bilgi bulundu. Mesajı gözden geçir.")
                ));
            }
        }
        let verify = &self.extra.suite.verify;
        if verify.enabled && verify.project.as_ref() == Some(project) {
            let missing = match &project.space {
                Some(space) => !self.ssh.links.get(space).is_some_and(|l| l.knows("v20")),
                None => huddlemux_core::jobs::Plan::new(
                    Path::new(&project.dir),
                    &format!("!{}", verify.command),
                )
                .is_err(),
            };
            if missing || verify.command.trim().is_empty() {
                failures.push(NEED_VERIFY.into());
            }
        }
        for path in self.live_conflicts(project).into_iter().take(8) {
            failures.push(format!(
                "{} · {}",
                crate::lang::say("Dosya çakışmaları"),
                cut(&path, 90)
            ));
        }
        failures
    }

    pub(super) fn start_graph(&mut self, idx: usize, project: Project, start: Start) -> Task<Msg> {
        let keep_stage =
            matches!(start, Start::Resume) && idx == self.extra.suite.pipeline.flow.first;
        let blockers = self.preflight(idx, &project, keep_stage);
        if let Some(reason) = blockers.first().cloned() {
            self.extra.suite.pipeline.flow.blockers = blockers;
            return self.toast(Toast::error(reason));
        }
        let p = &mut self.extra.suite.pipeline;
        p.flow.blockers.clear();
        p.flow.settings.resize(p.steps.len(), Config::default());
        if p.steps.is_empty()
            || p.steps.len() > MAX_ROWS
            || p.steps.iter().any(|s| s.instruction.trim().is_empty())
            || p.flow.settings.iter().any(|r| r.bounds().is_err())
        {
            return self.toast(Toast::error(
                "Adım talimatlarını, süre ve bütçeyi kontrol et.",
            ));
        }
        // Only discard saved work after a fresh start or a new branch has
        // passed validation. A resume at index zero can still have results.
        let from = idx.min(p.flow.first);
        if !keep_stage {
            p.flow.answers.retain(|&i, _| i < from);
        }
        for (i, step) in p.steps.iter_mut().enumerate().skip(from) {
            step.done &= p.flow.answers.contains_key(&i);
            step.failed = false;
            step.tab = None;
        }
        p.flow.project = Some(project);
        p.flow.stop = false;
        p.flow.unpriced = false;
        p.flow.pause = false;
        p.flow.edit = None;
        if idx == 0 {
            p.flow.input.clear()
        }
        let saved = std::mem::take(&mut p.flow.answers);
        p.flow.stage(idx, keep_stage);
        for (i, output) in saved {
            if i < idx || (i < p.flow.end && p.steps[i].done) {
                p.flow.answers.insert(i, output);
            }
        }
        p.flow.skip_completed();
        // A limit can stop the workflow as the final result arrives. On
        // explicit resume there may be no worker left to advance this stage.
        if p.flow.next == p.flow.end {
            return self.finish_stage();
        }
        p.running = true;
        p.save();
        self.drive_stage()
    }

    fn drive_stage(&mut self) -> Task<Msg> {
        let mut tasks = vec![];
        loop {
            let p = &mut self.extra.suite.pipeline;
            let g = &mut p.flow;
            if g.next >= g.end
                || g.active.len() >= g.limit
                || g.stop
                || g.pause
                || g.preparing.is_some()
            {
                break;
            }
            let i = g.next;
            let row = &p.steps[i];
            let rule = &g.settings[i];
            let prompt = format!(
                "{}\n\n{}",
                row.instruction,
                g.payload(g.first, p.prompt.trim(), &p.steps)
            );
            let option = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
            let (model, effort) = (option(&rule.model), option(&rule.effort));
            let (minutes, dollars, tokens) = rule.bounds().expect("validated before launch");
            let agent = row.conn;
            let mut project = g.project.clone().expect("active chain");
            if rule.isolated {
                if g.ready.take() == Some(i) {
                    let (_, copy) = rule.checkout.as_ref().expect("prepared checkout");
                    project.dir = copy.path().to_str().expect("validated checkout").to_owned();
                } else {
                    let cancel = Arc::new(AtomicBool::new(false));
                    let (stop, receiver) = std::sync::mpsc::channel();
                    let setup = rule.setup.clone();
                    g.preparing = Some(Preparing {
                        step: i,
                        start: Instant::now(),
                        cancel: cancel.clone(),
                        stop,
                    });
                    let base = g.settings[g.first].stage_base.clone();
                    let worker = cancel.clone();
                    tasks.push(crate::app::blocking(
                        move || {
                            prepare_writer(&project, base.as_deref(), &worker, &setup, receiver)
                                .map(Box::new)
                        },
                        move |r| Flow::Prepared(i, cancel.clone(), r).into(),
                    ));
                    break;
                }
            }
            g.next += 1;
            g.skip_completed();
            let launched = self.configured_run(project, agent, prompt, model, effort);
            let p = &mut self.extra.suite.pipeline;
            match launched {
                Ok((run, task)) => {
                    p.steps[i].tab = Some(run.tab);
                    p.flow.active.insert(
                        i,
                        Active {
                            run,
                            start: Instant::now(),
                            minutes,
                            dollars,
                            tokens,
                        },
                    );
                    tasks.push(task);
                }
                Err(why) => {
                    p.steps[i].failed = true;
                    p.flow.stop = true;
                    tasks.push(
                        self.toast(Toast::error(format!("Zincir adımı başlatılamadı: {why}"))),
                    );
                    break;
                }
            }
        }
        let p = &mut self.extra.suite.pipeline;
        p.active_step = p
            .flow
            .active
            .keys()
            .next()
            .copied()
            .or_else(|| p.flow.preparing.as_ref().map(|p| p.step));
        if p.flow.preparing.is_some() {
            return Task::batch(tasks);
        }
        if p.flow.active.is_empty() {
            p.running = false;
            p.save();
        }
        Task::batch(tasks)
    }

    pub(in crate::suite) fn pipeline_follows(&mut self) -> Task<Msg> {
        let p = &self.extra.suite.pipeline;
        if !p.running {
            return Task::none();
        }
        let mut results = Vec::new();
        let mut unpriced = false;
        for (&i, a) in &p.flow.active {
            let stats = self
                .tabs
                .iter()
                .find(|t| a.run.matches(self, t))
                .map(|t| &t.state.stats);
            let missing = stats
                .is_some_and(|s| s.unpriced || (s.count == 0 && self.run_result(&a.run).is_some()));
            unpriced |= missing;
            let strict = missing && p.flow.settings[i].strict;
            if !p.flow.stop
                && (strict
                    || (a.minutes > 0 && a.start.elapsed().as_secs() >= 60 * a.minutes)
                    || stats.is_some_and(|s| {
                        (a.dollars > 0. && s.usd >= a.dollars)
                            || (a.tokens > 0 && s.tokens.total >= a.tokens)
                    }))
            {
                self.extra.suite.pipeline.flow.unpriced |= unpriced;
                let cancel = self.cancel_pipeline();
                return Task::batch([
                    cancel,
                    self.toast(Toast::error(if strict { MISSING_COST } else { LIMIT })),
                ]);
            }
            if let Some(result) = self.run_result(&a.run) {
                let touched = self
                    .tabs
                    .iter()
                    .find(|t| a.run.matches(self, t))
                    .and_then(|t| t.docs.iter().rev().find_map(|d| d.attempt.as_ref()))
                    .and_then(|a| a.touched.as_ref())
                    .map(|t| {
                        t.files
                            .iter()
                            .take(24)
                            .map(|f| f.path.clone())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                results.push((i, result, touched));
            }
        }
        self.extra.suite.pipeline.flow.unpriced |= unpriced;
        if results.is_empty() {
            return Task::none();
        }
        let p = &mut self.extra.suite.pipeline;
        let g = &mut p.flow;
        for (i, result, files) in results {
            g.active.remove(&i);
            let s = &mut p.steps[i];
            s.done = result.is_ok();
            s.failed = !s.done;
            g.failed |= s.failed;
            let mut answer = result.unwrap_or_else(|reason| reason);
            if !files.is_empty() {
                answer = format!("{files}\n{answer}")
            }
            g.answers.insert(i, answer);
        }
        if g.preparing.is_some() || !g.active.is_empty() || (g.next < g.end && !g.stop && !g.pause)
        {
            p.save();
            return self.drive_stage();
        }
        self.finish_stage()
    }

    fn finish_stage(&mut self) -> Task<Msg> {
        let p = &mut self.extra.suite.pipeline;
        let g = &mut p.flow;
        p.active_step = None;
        p.running = false;
        if g.stop || g.next < g.end {
            p.save();
            return self.toast(Toast::new("Zincir durduruldu."));
        }
        let next = g.next_stage(g.end, g.failed);
        let Some(next) = next else {
            if g.failed {
                let reason = g
                    .answers
                    .range(g.first..g.end)
                    .find(|(i, _)| p.steps[**i].failed)
                    .map(|(_, s)| cut(s, 220))
                    .unwrap_or_default();
                p.save();
                return self.toast(Toast::error(reason));
            }
            g.first = 0;
            g.input.clear();
            g.answers.clear();
            p.save();
            p.flow.project = None;
            return self.toast(Toast::new("Asistan zinciri tamamlandı."));
        };
        g.input = g.stage_output(g.first, g.end);
        g.stage(next, false);
        p.save();
        if p.flow.pause {
            return self.toast(Toast::new("Zincir duraklatıldı."));
        }
        p.running = true;
        self.drive_stage()
    }
}

impl App {
    pub(in crate::suite) fn flow_act(&mut self, act: Flow) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let p = &mut self.extra.suite.pipeline;
        match act {
            Flow::Prepared(i, cancel, result) => {
                let g = &mut p.flow;
                let Some(prep) = g
                    .preparing
                    .as_ref()
                    .filter(|p| p.step == i && Arc::ptr_eq(&p.cancel, &cancel))
                else {
                    return Task::none();
                };
                let elapsed = prep.start.elapsed().as_secs_f32();
                g.preparing = None;
                match result {
                    Ok(tree) => {
                        g.settings[i].receipt = format!(
                            "{} · {:.1}s · {}",
                            tree.branch(),
                            elapsed,
                            tree.path().display()
                        );
                        g.settings[g.first].stage_base = Some(tree.head().to_owned());
                        g.settings[i].checkout =
                            Some((g.project.clone().expect("active chain"), Arc::from(tree)));
                        g.ready = Some(i);
                    }
                    Err(reason) => {
                        g.stop = true;
                        p.steps[i].failed = true;
                        g.blockers
                            .push(format!("{}. {} · {:.1}s", i + 1, reason, elapsed));
                    }
                }
                p.save();
                return self.drive_stage();
            }
            Flow::Checked(seq, res) => {
                let v = &mut self.extra.suite.verify;
                if seq != v.sequence || v.active.is_none() {
                    return Task::none();
                }
                let result = res.and_then(|(ok, code, out, receipt)| {
                    if let Some((before, current)) = receipt {
                        v.evidence = Evidence {
                            before: Some(before),
                            current,
                        };
                        if ok && current != Some(before) {
                            return Err("Test sürerken dosyalar değişti. Yeniden dene.".into());
                        }
                    }
                    Ok((ok, code, out))
                });
                return self.verify_act(Act::VerifyDone(seq, result));
            }
            Flow::Refresh if project.space.is_none() => {
                let v = &mut self.extra.suite.verify;
                let Some(tested) = v.result_for(&project).filter(|t| t.space.is_none()) else {
                    return Task::none();
                };
                let dir = tested.dir.clone();
                let seq = v.sequence;
                return crate::app::blocking(
                    move || stamp(Path::new(&dir)),
                    move |s| Flow::Refreshed(seq, s).into(),
                );
            }
            Flow::Refreshed(seq, s) => {
                let v = &mut self.extra.suite.verify;
                if seq == v.sequence && v.result_for(&project).is_some() {
                    v.evidence.current = s;
                }
                return Task::none();
            }
            Flow::Scan if !p.running && project.space.is_none() => {
                p.flow.blockers.clear();
                return self.scan_programs(true);
            }
            Flow::Pause if p.running => p.flow.pause = true,
            _ if p.running => {}
            Flow::Inspect(i) if project.space.is_none() => {
                let Some((owner, tree)) = p.flow.settings.get(i).and_then(|r| r.checkout.as_ref())
                else {
                    return Task::none();
                };
                if owner != &project
                    || p.flow
                        .inspection
                        .as_ref()
                        .is_some_and(|job| job.result.is_none())
                {
                    return Task::none();
                }
                let inspect = tree.clone();
                let ticket = tree.clone();
                p.flow.inspection = Some(Inspection {
                    tree: tree.clone(),
                    result: None,
                });
                return crate::app::blocking(
                    move || Review::load(&inspect).map(Arc::new),
                    move |r| Flow::Inspected(ticket.clone(), r).into(),
                );
            }
            Flow::Inspected(tree, result) => {
                if let Some(job) = &mut p.flow.inspection
                    && Arc::ptr_eq(&tree, &job.tree)
                {
                    job.result = Some(result);
                }
            }
            Flow::Shut => p.flow.inspection = None,
            Flow::Load => {
                let load = || {
                    let path = file(&project)?;
                    if path.is_symlink() || path.metadata().ok()?.len() > 1024 * 1024 {
                        return None;
                    }
                    let data = std::fs::read(path).ok()?;
                    PipelineState::decode(&project, &serde_json::from_slice(&data).ok()?)
                };
                let Some(saved) = load() else {
                    return self.toast(Toast::error(RECOVERY));
                };
                *p = saved;
                return self.toast(Toast::new(
                    "Zincir yüklendi. Devam etmeden önce adımları kontrol et.",
                ));
            }
            Flow::Resume
                if p.flow
                    .project
                    .as_ref()
                    .is_some_and(|old| old.storage_key() == project.storage_key())
                    && !p.prompt.trim().is_empty() =>
            {
                let Some(idx) = p.flow.resume_stage(&p.steps) else {
                    return self.toast(Toast::error(NO_MATCHING_STAGE));
                };
                return self.start_graph(idx, project, Start::Resume);
            }
            _ => {
                let count = p.steps.len();
                let g = &mut p.flow;
                g.settings.resize(count, Config::default());
                match act {
                    Flow::Edit(i) if i < count => g.edit = (g.edit != Some(i)).then_some(i),
                    Flow::Shift(i, j) if i < count && j < count => {
                        let row = p.steps.remove(i);
                        p.steps.insert(j, row);
                        let rule = g.settings.remove(i);
                        g.settings.insert(j, rule);
                        g.settings[0].parallel = false;
                        g.edit = None;
                        g.reset_recovery();
                    }
                    Flow::Add if count < MAX_ROWS => {
                        p.steps.push(PipeStep {
                            role: format!("{} {}", crate::lang::say("Adım"), count + 1),
                            conn: Connection::Codex,
                            instruction: String::new(),
                            tab: None,
                            done: false,
                            failed: false,
                        });
                        g.settings.push(Config::default());
                        g.edit = Some(count);
                        g.reset_recovery();
                    }
                    Flow::Remove(i) if i < count && count > 1 => {
                        p.steps.remove(i);
                        g.settings.remove(i);
                        g.settings[0].parallel = false;
                        g.reset_recovery();
                        g.edit = None;
                    }
                    Flow::Parallel(i) if i > 0 && i < count => {
                        g.settings[i].parallel = !g.settings[i].parallel;
                        g.reset_recovery();
                    }
                    Flow::Isolate(i)
                        if i < count && (project.space.is_none() || g.settings[i].isolated) =>
                    {
                        g.invalidate(&mut p.steps, i);
                        g.settings[i].isolated ^= true;
                        g.settings[i].approval = None;
                    }
                    Flow::ApproveSetup(i)
                        if i < count && g.settings[i].isolated && project.space.is_none() =>
                    {
                        let r = &mut g.settings[i];
                        r.approval = (r.approval.as_ref() != Some(&project)).then_some(project);
                    }
                    Flow::Strict(i) if i < count => g.settings[i].strict ^= true,
                    Flow::Limit(n) => g.limit = n.clamp(1, 4),
                    Flow::Gate(i, n) if i < count => g.settings[i].gate = n.min(2),
                    Flow::Share(i, n) if i < count => {
                        if !g.settings[i].parallel && g.settings[i].share != n.min(2) {
                            for j in i..count {
                                if j > i && !g.settings[j].parallel {
                                    break;
                                }
                                g.invalidate(&mut p.steps, j);
                            }
                        }
                        g.settings[i].share = n.min(2);
                    }
                    Flow::Agent(i, n) if i < count && n < ENGINES.len() => {
                        g.invalidate(&mut p.steps, i);
                        p.steps[i].conn = ENGINES[n];
                        g.settings[i].model.clear();
                        g.settings[i].effort.clear();
                    }
                    Flow::Text(i, k, text) if i < count && text.len() <= 4096 => {
                        g.invalidate(&mut p.steps, i);
                        let r = &mut g.settings[i];
                        match k {
                            0 => p.steps[i].role = text,
                            1 => p.steps[i].instruction = text,
                            2 => r.model = text,
                            3 => r.effort = text,
                            4 => r.minutes = text,
                            5 => r.dollars = text,
                            6 => r.tokens = text,
                            7 => {
                                r.setup = text;
                                r.approval = None;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, finish, pipeline, planned};
    use super::*;
    use crate::worker::Handle;

    fn local_pipeline() -> (tempfile::TempDir, App) {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        for args in [
            vec!["init", "-q", "--template="],
            vec!["commit", "--allow-empty", "-qm", "start"],
        ] {
            assert!(
                std::process::Command::new("git")
                    .current_dir(&repo)
                    .args([
                        "-c",
                        "user.name=T",
                        "-c",
                        "user.email=test@example.invalid",
                        "-c",
                        "commit.gpgSign=false",
                        "-c",
                        "core.hooksPath=/dev/null"
                    ])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut a = app();
        a.diagnostics = crate::probes::Probes::sample(&repo, 500);
        a.tab().chat.cwd = repo;
        let _ = a.suite_act(Act::PipePrompt("Sınama".into()));
        let p = &mut a.extra.suite.pipeline;
        p.steps.truncate(2);
        for s in &mut p.steps {
            s.conn = Connection::Codex;
        }
        let _ = a.flow_act(Flow::Parallel(1));
        let _ = a.flow_act(Flow::Isolate(0));
        let _ = a.flow_act(Flow::Isolate(1));
        (temp, a)
    }
    fn finish_prep(a: &mut App, task: Task<Msg>) {
        crate::testing::run(a, task, |msg| {
            matches!(
                msg,
                Msg::Extra(extra::Act::Suite(Act::Flow(Flow::Prepared(..))))
            )
        });
    }
    #[test]
    fn parallel_writers_use_different_checkouts_and_keep_project_checks() {
        let (_tmp, mut a) = local_pipeline();
        let origin = a.current().chat.cwd.clone();
        a.enable_verify("echo ok");
        let task = a.suite_act(Act::PipeStart);
        assert_eq!(a.tabs.len(), 1);
        finish_prep(&mut a, task);
        assert_eq!(
            a.tabs.len(),
            3,
            "{:?}",
            a.extra.suite.pipeline.flow.blockers
        );
        let first = a.tabs[1].chat.cwd.clone();
        let second = a.tabs[2].chat.cwd.clone();
        assert_ne!(first, origin);
        assert_ne!(second, origin);
        assert_ne!(first, second);
        assert!(first.join(".git").is_file() && second.join(".git").is_file());
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(
            a.extra.suite.verify.active.as_ref().unwrap().project.dir,
            first.to_str().unwrap()
        );
        std::fs::write(first.join("change"), "isolated change").unwrap();
        let before = stamp(&first).unwrap();
        assert_ne!(stamp(&origin), Some(before));
        let _ = a.flow_act(Flow::Checked(
            1,
            Ok((true, 0, "ok".into(), Some((before, Some(before))))),
        ));
        let v = &a.extra.suite.verify;
        assert_eq!(v.tested.as_ref().unwrap().dir, first.to_str().unwrap());
        assert_eq!(v.project.as_ref().unwrap().dir, origin.to_str().unwrap());
        let text = crate::testing::Window::new()
            .read(a.suite_card(crate::suite::DialogKind::Verify, a.ink()))
            .join("\n");
        assert!(text.contains(first.to_str().unwrap()), "{text}");
        assert!(!text.contains("Test geçti."), "{text}");
        std::fs::write(first.join("change"), "new").unwrap();
        let task = a.flow_act(Flow::Refresh);
        crate::testing::run(&mut a, task, |msg| {
            matches!(
                msg,
                Msg::Extra(extra::Act::Suite(Act::Flow(Flow::Refreshed(..))))
            )
        });
        assert_eq!(a.extra.suite.verify.evidence.current, stamp(&first));
        assert_ne!(a.extra.suite.verify.evidence.current, Some(before));
        assert!(a.extra.suite.pipeline.running);
        let _ = a.suite_act(Act::PipeStop);
        assert!(second.join(".git").is_file());
    }
    #[test]
    fn resume_after_checkout_keeps_the_stage_base_until_a_fresh_start() {
        let (_tmp, mut a) = local_pipeline();
        let _ = a.flow_act(Flow::Limit(1));
        let task = a.suite_act(Act::PipeStart);
        finish_prep(&mut a, task);
        assert_eq!(a.tabs.len(), 2);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let owner = a.automation_project(a.current());
        let p = &a.extra.suite.pipeline;
        assert!(!p.running && p.steps[0].done);
        let pin = p.flow.settings[0].stage_base.clone().unwrap();
        let saved = p.encode(&owner);
        assert!(
            std::process::Command::new("git")
                .current_dir(&owner.dir)
                .args([
                    "-c",
                    "user.name=T",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgSign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "--allow-empty",
                    "-qm",
                    "new HEAD"
                ])
                .status()
                .unwrap()
                .success()
        );
        for reload in [false, true] {
            if reload {
                a.extra.suite.pipeline = PipelineState::decode(&owner, &saved).unwrap();
            }
            let task = a.flow_act(Flow::Resume);
            finish_prep(&mut a, task);
            let p = &a.extra.suite.pipeline;
            assert_eq!(p.flow.settings[0].stage_base.as_ref(), Some(&pin));
            assert!(p.steps[1].failed && !p.running, "{:?}", p.flow.blockers);
            assert_eq!(a.tabs.len(), 2);
        }
        let task = a.suite_act(Act::PipeStart);
        finish_prep(&mut a, task);
        assert_ne!(
            a.extra.suite.pipeline.flow.settings[0].stage_base.as_ref(),
            Some(&pin)
        );
        assert_eq!(a.tabs.len(), 3);
    }
    #[test]
    fn setup_needs_fresh_project_approval_and_failure_or_cancel_does_not_dispatch() {
        crate::suite::tools_tests::with_test_shell(check_setup_approval);
    }

    fn check_setup_approval(exit: &str) {
        let (_tmp, mut a) = local_pipeline();
        let _ = a.flow_act(Flow::Text(0, 7, format!("{exit} 5")));
        let _ = a.suite_act(Act::PipeStart);
        assert!(!a.extra.suite.pipeline.running);
        let _ = a.flow_act(Flow::ApproveSetup(0));
        let p = &a.extra.suite.pipeline;
        let project = a.automation_project(a.current());
        let decoded = PipelineState::decode(&project, &p.encode(&project)).unwrap();
        assert!(decoded.flow.settings[0].isolated);
        assert!(decoded.flow.settings[0].approval.is_none());
        let task = a.suite_act(Act::PipeStart);
        finish_prep(&mut a, task);
        assert!(!a.extra.suite.pipeline.running);
        assert_eq!(a.tabs.len(), 1);
        let p = &a.extra.suite.pipeline;
        assert!(
            p.steps[0].failed && p.flow.blockers.iter().any(|why| why.contains("(5)")),
            "{:?}",
            p.flow.blockers
        );
        let _ = a.flow_act(Flow::Text(0, 7, String::new()));
        assert!(a.extra.suite.pipeline.flow.settings[0].approval.is_none());
        let task = a.suite_act(Act::PipeStart);
        let _ = a.suite_act(Act::PipeStop);
        finish_prep(&mut a, task);
        assert_eq!(a.tabs.len(), 1);
        assert!(!a.extra.suite.pipeline.running);
    }

    #[test]
    fn summary_preserves_middle_findings_and_bounds_unicode_after_reload() {
        let a = app();
        let project = a.automation_project(a.current());
        let mut p = PipelineState::default();
        p.steps.resize(MAX_ROWS, p.steps[0].clone());
        p.flow.settings.resize(MAX_ROWS, Config::default());
        let last = MAX_ROWS - 1;
        p.flow.first = last;
        p.flow.settings[last].share = 1;
        for i in 0..last {
            p.flow.settings[i].parallel = i > 0;
            p.steps[i].failed = i == 1;
            p.steps[i].done = i != 1;
            p.flow.answers.insert(
                i,
                if i == 1 {
                    "MIDDLE_FINDING".into()
                } else {
                    "ş".repeat(1200)
                },
            );
        }
        p.flow.input = p.flow.stage_output(0, last);
        let saved = PipelineState::decode(&project, &p.encode(&project)).unwrap();
        let text = saved.flow.payload(last, "Goal", &saved.steps);
        assert!(text.contains("MIDDLE_FINDING"), "{text}");
        assert!(text.chars().count() <= 2050);
        assert_eq!(text.matches('✓').count() + text.matches('✕').count(), last);
        assert!(text.contains("✕ MIDDLE_FINDING"));
    }

    #[test]
    fn stage_waits_for_every_member_then_only_runs_matching_branch() {
        let mut a = app();
        let _ = a.flow_act(Flow::Parallel(1));
        let _ = a.flow_act(Flow::Gate(2, 1));
        pipeline(&mut a);
        assert_eq!(a.tabs.len(), 3);
        finish(&mut a.tabs[2], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.tabs.len(), 3);
        finish(&mut a.tabs[1], Err("bad".into()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.pipeline.active_step, Some(2));
        assert!(a.tabs[3].docs[0].raw.contains("Yanıt"));
    }

    #[test]
    fn stop_cancels_active_agents_but_never_a_newer_turn() {
        let mut a = app();
        let _ = a.flow_act(Flow::Parallel(1));
        pipeline(&mut a);
        for t in &mut a.tabs[1..] {
            t.worker = Some(Handle::idle().0);
        }
        a.tabs[2].turn += 1;
        let _ = a.suite_act(Act::PipeStop);
        assert!(a.tabs[1].cancelled);
        assert!(!a.tabs[2].cancelled);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert!(!a.extra.suite.pipeline.running);
        assert_eq!(a.tabs.len(), 3);
    }

    #[test]
    fn pause_and_recover_only_in_original_project_with_new_turns() {
        let mut a = app();
        let mut project = a.automation_project(a.current());
        let _ = a.flow_act(Flow::Text(1, 2, "my-model".into()));
        pipeline(&mut a);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert!(!a.extra.suite.pipeline.running);
        let data = a.extra.suite.pipeline.encode(&project);
        let mut saved = PipelineState::decode(&project, &data).unwrap();
        assert!(saved.steps[0].done);
        assert!(saved.steps[0].tab.is_none());
        assert_eq!(saved.flow.first, 1);
        assert_eq!(saved.flow.settings[1].model, "my-model");
        project.dir.push('x');
        assert!(PipelineState::decode(&project, &data).is_none());
        saved.flow.settings[1].share = 2;
        a.extra.suite.pipeline = saved;
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(1));
        assert!(!a.tabs[2].docs[0].raw.contains("Yanıt"));
    }

    #[test]
    fn editing_completed_step_rewinds_recovery_without_stale_input() {
        let mut a = app();
        pipeline(&mut a);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let _ = a.flow_act(Flow::Text(0, 1, "Revised".into()));
        let p = &a.extra.suite.pipeline;
        assert_eq!(p.flow.first, 0);
        assert!(p.flow.input.is_empty());
        assert!(!p.steps[0].done);
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(0));
        assert!(a.tabs[2].docs[0].raw.contains("Revised"));
    }

    #[test]
    fn edited_gates_reselect_the_next_stage_and_its_sharing_rule_on_resume() {
        for initially_skipped in [false, true] {
            let mut a = app();
            let _ = a.flow_act(Flow::Gate(1, u8::from(initially_skipped)));
            let _ = a.flow_act(Flow::Share(2, 2));
            pipeline(&mut a);
            let _ = a.flow_act(Flow::Pause);
            finish(&mut a.tabs[1], Ok(()));
            let _ = a.suite_follows();
            let _ = a.flow_act(Flow::Gate(1, u8::from(!initially_skipped)));
            let project = a.automation_project(a.current());
            let data = a.extra.suite.pipeline.encode(&project);
            a.extra.suite.pipeline = PipelineState::decode(&project, &data).unwrap();
            let expected = if initially_skipped { 1 } else { 2 };
            let p = &a.extra.suite.pipeline;
            assert_eq!(p.flow.resume_stage(&p.steps), Some(expected));
            let _ = a.flow_act(Flow::Resume);
            assert_eq!(a.extra.suite.pipeline.active_step, Some(expected));
            assert_eq!(a.tabs[2].docs[0].raw.contains("Yanıt"), initially_skipped);
        }
    }

    #[test]
    fn rejected_fresh_start_keeps_a_paused_stage_resumable() {
        let mut a = app();
        pipeline(&mut a);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let agent = a.extra.suite.pipeline.steps[0].conn;
        a.extra.suite.pipeline.steps[0].conn = Connection::LocalAcp(Profile::OpenCode);
        let _ = a.suite_act(Act::PipeStart);
        let p = &a.extra.suite.pipeline;
        assert!(!p.flow.blockers.is_empty() && !p.running);
        assert!(p.steps[0].done && p.steps[0].tab == Some(a.tabs[1].id));
        assert_eq!(p.flow.resume_stage(&p.steps), Some(1));
        a.extra.suite.pipeline.steps[0].conn = agent;
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(1));
        assert_eq!(a.tabs.len(), 3);
        assert!(a.tabs[2].docs[0].raw.contains("Yanıt"));
    }

    #[test]
    fn daily_limit_keeps_the_paused_checkpoint_until_work_can_resume() {
        let mut a = app();
        pipeline(&mut a);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let project = a.automation_project(a.current());
        let saved = a.extra.suite.pipeline.encode(&project);
        a.prefs.cap.day = 5;
        a.prefs.cap.stop = true;
        let library = std::sync::Arc::make_mut(&mut a.library);
        library.today = 5.;
        library.day = huddlemux_core::time::day(huddlemux_core::time::now());
        for action in [Act::PipeStart, Act::Flow(Flow::Resume)] {
            let _ = a.suite_act(action);
            let p = &a.extra.suite.pipeline;
            assert_eq!(p.flow.blockers, ["Bugünkü harcama sınırı doldu."]);
            assert_eq!(p.encode(&project), saved);
            assert!(!p.running);
            assert_eq!(a.tabs.len(), 2);
        }
        a.prefs.cap.day = 10;
        let _ = a.flow_act(Flow::Resume);
        assert!(a.extra.suite.pipeline.flow.blockers.is_empty());
        assert_eq!(a.extra.suite.pipeline.active_step, Some(1));
        assert_eq!(a.tabs.len(), 3);
        assert!(a.tabs[2].docs[0].raw.contains("Yanıt"));
    }

    #[test]
    fn completed_workflow_can_finish_at_the_daily_limit_without_launching() {
        let mut a = app();
        let _ = a.flow_act(Flow::Gate(1, 1));
        let _ = a.flow_act(Flow::Gate(2, 1));
        let _ = a.flow_act(Flow::Text(0, 6, "100".into()));
        pipeline(&mut a);
        finish(&mut a.tabs[1], Ok(()));
        a.tabs[1].state.stats.tokens.total = 100;
        let _ = a.suite_follows();
        let _ = a.suite_follows();
        assert!(a.extra.suite.pipeline.steps[0].done);
        a.extra.suite.pipeline.steps[1].conn = Connection::LocalAcp(Profile::OpenCode);
        a.prefs.cap.day = 5;
        a.prefs.cap.stop = true;
        let library = std::sync::Arc::make_mut(&mut a.library);
        library.today = 5.;
        library.day = huddlemux_core::time::day(huddlemux_core::time::now());
        let _ = a.flow_act(Flow::Resume);
        let p = &a.extra.suite.pipeline;
        assert!(!p.running && p.flow.project.is_none() && p.flow.blockers.is_empty());
        assert_eq!(a.tabs.len(), 2);
    }

    #[test]
    fn fresh_start_checks_and_repeats_a_completed_first_stage() {
        let mut a = app();
        let _ = a.flow_act(Flow::Text(0, 6, "100".into()));
        pipeline(&mut a);
        finish(&mut a.tabs[1], Ok(()));
        a.tabs[1].state.stats.tokens.total = 100;
        let _ = a.suite_follows();
        let _ = a.suite_follows();
        let agent = a.extra.suite.pipeline.steps[0].conn;
        a.extra.suite.pipeline.steps[0].conn = Connection::LocalAcp(Profile::OpenCode);
        let _ = a.suite_act(Act::PipeStart);
        let p = &a.extra.suite.pipeline;
        assert!(!p.flow.blockers.is_empty() && p.steps[0].done);
        a.extra.suite.pipeline.steps[0].conn = agent;
        let _ = a.suite_act(Act::PipeStart);
        let p = &a.extra.suite.pipeline;
        assert_eq!(p.active_step, Some(0));
        assert!(p.flow.answers.is_empty() && !p.steps[0].done);
        assert_eq!(a.tabs.len(), 3);
    }

    #[test]
    fn failed_branch_preflight_preserves_the_previous_checkpoint() {
        let mut a = app();
        let _ = a.flow_act(Flow::Text(1, 6, "100".into()));
        pipeline(&mut a);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        finish(&mut a.tabs[2], Ok(()));
        a.tabs[2].state.stats.tokens.total = 100;
        let _ = a.suite_follows();
        let _ = a.suite_follows();
        let _ = a.flow_act(Flow::Gate(1, 1));
        let agent = a.extra.suite.pipeline.steps[2].conn;
        a.extra.suite.pipeline.steps[2].conn = Connection::LocalAcp(Profile::OpenCode);
        let _ = a.flow_act(Flow::Resume);
        let p = &a.extra.suite.pipeline;
        assert!(!p.flow.blockers.is_empty());
        assert!(p.steps[1].done && p.flow.answers.contains_key(&1));
        a.extra.suite.pipeline.steps[2].conn = agent;
        let _ = a.flow_act(Flow::Gate(1, 0));
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(2));
        assert_eq!(a.tabs.len(), 4);
    }

    #[test]
    fn resume_checks_failed_parallel_siblings_before_launching() {
        let mut a = app();
        let _ = a.flow_act(Flow::Parallel(1));
        let _ = a.flow_act(Flow::Gate(2, 1));
        pipeline(&mut a);
        let _ = a.flow_act(Flow::Pause);
        finish(&mut a.tabs[1], Ok(()));
        finish(&mut a.tabs[2], Err("failed".into()));
        let _ = a.suite_follows();
        let _ = a.flow_act(Flow::Gate(2, 0));
        let _ = a.flow_act(Flow::Resume);
        assert!(!a.extra.suite.pipeline.running);
        assert_eq!(a.tabs.len(), 3);
        let _ = a.flow_act(Flow::Gate(2, 2));
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(2));
    }

    #[test]
    fn resume_after_a_limit_on_the_final_result_advances_without_replaying() {
        for reload in [false, true] {
            let mut a = app();
            let _ = a.flow_act(Flow::Text(0, 6, "100".into()));
            let _ = a.flow_act(Flow::Gate(1, 1)); // Only run on failure.
            pipeline(&mut a);
            finish(&mut a.tabs[1], Ok(()));
            a.tabs[1].state.stats.tokens.total = 100;
            let _ = a.suite_follows();
            let _ = a.suite_follows();
            let p = &a.extra.suite.pipeline;
            assert!(p.flow.stop && !p.running && p.steps[0].done);
            assert_eq!(a.tabs.len(), 2);
            if reload {
                let project = a.automation_project(a.current());
                a.extra.suite.pipeline =
                    PipelineState::decode(&project, &p.encode(&project)).unwrap();
            }
            let _ = a.flow_act(Flow::Resume);
            assert_eq!(a.tabs.len(), 3);
            assert_eq!(a.extra.suite.pipeline.active_step, Some(2));
            assert!(a.tabs[2].docs[0].raw.contains("Yanıt"));
        }
    }

    #[test]
    fn recovery_skips_a_successful_parallel_sibling() {
        let mut a = app();
        let project = a.automation_project(a.current());
        let _ = a.flow_act(Flow::Parallel(1));
        pipeline(&mut a);
        a.extra.suite.pipeline.flow.stop = true;
        finish(&mut a.tabs[2], Ok(()));
        let _ = a.suite_follows();
        finish(&mut a.tabs[1], Err("bad".into()));
        let _ = a.suite_follows();
        let data = a.extra.suite.pipeline.encode(&project);
        a.extra.suite.pipeline = PipelineState::decode(&project, &data).unwrap();
        let _ = a.flow_act(Flow::Limit(1));
        let _ = a.flow_act(Flow::Resume);
        assert_eq!(a.tabs.len(), 4);
        finish(&mut a.tabs[3], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.pipeline.active_step, Some(2));
    }

    #[test]
    fn sprint_stop_cancels_worker_and_returns_task_to_board() {
        let mut a = app();
        let project = a.automation_project(a.current());
        planned(&mut a, &[(11, "Test"), (12, "Stop")]);
        let _ = a.advance_sprint(project, Connection::Codex);
        let _ = a.suite_act(Act::SprintStop);
        assert!(a.tabs[1].cancelled);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.tabs.len(), 2);
        assert!(!a.extra.suite.sprint.running);
        assert!(!a.extra.suite.sprint.report[0].1);
    }

    #[test]
    fn changed_files_invalidate_green_check_before_next_agent() {
        let mut a = app();
        a.enable_verify("cargo check");
        pipeline(&mut a);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let _ = a.flow_act(Flow::Checked(
            1,
            Ok((true, 0, "OK".into(), Some((100, Some(101))))),
        ));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.verify.last_ok, Some(false));
        assert_eq!(a.tabs.len(), 2);
        assert!(!a.extra.suite.pipeline.running);
    }

    #[test]
    fn an_unavailable_second_provider_blocks_the_first_call() {
        let mut a = app();
        a.extra.suite.pipeline.steps[1].conn = Connection::LocalAcp(Profile::OpenCode);
        let _ = a.suite_act(Act::PipePrompt("test".into()));
        let _ = a.suite_act(Act::PipeStart);
        assert_eq!(a.tabs.len(), 1);
        let notes = &a.extra.suite.pipeline.flow.blockers;
        assert!(notes.iter().any(|s| s.starts_with("2. ")));
    }

    #[test]
    fn unpriced_pause_and_token_limits_are_independent_and_survive_reload() {
        for strict in [true, false] {
            let mut a = app();
            if strict {
                let _ = a.flow_act(Flow::Strict(0));
            } else {
                let _ = a.flow_act(Flow::Text(0, 6, "100".into()));
            }
            pipeline(&mut a);
            let project = a.automation_project(a.current());
            let saved =
                PipelineState::decode(&project, &a.extra.suite.pipeline.encode(&project)).unwrap();
            assert_eq!(saved.flow.settings[0].strict, strict);
            a.tabs[1].state.stats.unpriced = true;
            let _ = a.pipeline_follows();
            assert!(a.extra.suite.pipeline.flow.unpriced);
            assert_eq!(a.extra.suite.pipeline.flow.stop, strict);
            if !strict {
                assert_eq!(saved.flow.settings[0].tokens, "100");
                a.tabs[1].state.stats.tokens.total = 100;
                let _ = a.pipeline_follows();
                assert!(a.extra.suite.pipeline.flow.stop);
            }
        }
    }

    #[test]
    fn invalid_or_non_finite_budgets_never_start_an_agent() {
        for cost in ["NaN", "inf", "-2", "0"] {
            let mut a = app();
            let _ = a.flow_act(Flow::Text(0, 5, cost.into()));
            let _ = a.suite_act(Act::PipePrompt("Test".into()));
            let _ = a.suite_act(Act::PipeStart);
            assert_eq!(a.tabs.len(), 1);
        }
    }
}
