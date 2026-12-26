//! Stage barriers are implicit in row order. No back edges, each node launches at
//! most once per start. Replaying a failed stage requires an explicit user action.
use super::*;
use huddlemux_core::{cache, git, secrets, system};
use iced::widget::mouse_area;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Instant,
};

type Receipt = (u64, Option<u64>);
type Check = Result<(bool, i32, String, Option<Receipt>), String>;
const RECOVERY: &str = "Kayıt bulunamadı veya bu projeye ait değil.";
const LIMIT: &str = "Adımın süre veya maliyet sınırına ulaşıldı.";
const MAX_ROWS: usize = 32;
const ENGINES: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];
const GATES: [&str; 3] = ["Başarılıysa", "Hata olursa", "Her durumda"];
const SHARES: [&str; 3] = ["Tam yanıt", "Özet", "Yalnızca hedef"];

#[derive(Clone, Debug)]
pub enum Flow {
    Edit(usize),
    Drag(usize),
    Drop(usize),
    Shift(usize, usize),
    Remove(usize),
    Add,
    Gate(usize, u8),
    Agent(usize, usize),
    Share(usize, u8),
    Text(usize, u8, String),
    Parallel(usize),
    Limit(usize),
    Pause,
    Resume,
    Load,
    Save,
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
struct Config {
    parallel: bool,
    gate: u8,
    share: u8,
    model: String,
    effort: String,
    minutes: String,
    dollars: String,
}
impl Config {
    fn bounds(&self) -> Result<(u64, f64), String> {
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
        integer.zip(cost).ok_or_else(|| {
            "Süre 1–1440 dakika ve maliyet pozitif olmalı. Sınırsız için boş bırak.".into()
        })
    }
}

struct Active {
    run: Run,
    start: Instant,
    minutes: u64,
    dollars: f64,
}
pub(super) struct Graph {
    settings: Vec<Config>,
    limit: usize,
    project: Option<Project>,
    edit: Option<usize>,
    drag: Option<usize>,
    active: BTreeMap<usize, Active>,
    pause: bool,
    stop: bool,
    first: usize,
    next: usize,
    end: usize,
    input: String,
    answers: BTreeMap<usize, String>,
    failed: bool,
    warning: bool,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            settings: vec![],
            limit: 2,
            project: None,
            edit: None,
            drag: None,
            active: BTreeMap::new(),
            pause: false,
            stop: false,
            first: 0,
            next: 0,
            end: 0,
            input: String::new(),
            answers: BTreeMap::new(),
            failed: false,
            warning: false,
        }
    }
}
impl Graph {
    pub(super) fn reset_recovery(&mut self) {
        self.input.clear();
        self.first = 0;
        self.project = None;
        self.answers.clear();
    }
    pub(super) fn target(&self) -> Option<&Project> {
        self.project.as_ref()
    }
    pub(super) fn live_runs(&mut self) -> impl Iterator<Item = &mut Run> {
        self.active.values_mut().map(|a| &mut a.run)
    }
    fn stage(&mut self, first: usize) {
        self.first = first;
        self.next = first;
        self.end = first + 1;
        while self.end < self.settings.len() && self.settings[self.end].parallel {
            self.end += 1;
        }
        self.answers.clear();
        self.failed = false;
    }
    fn skip_completed(&mut self) {
        while self.next < self.end && self.answers.contains_key(&self.next) {
            self.next += 1;
        }
    }
    fn applicable(&self, index: usize) -> bool {
        self.settings
            .get(index)
            .is_some_and(|r| r.gate == 2 || (r.gate == 1) == self.failed)
    }
    fn payload(&self, goal: &str) -> String {
        if self.first == 0 || self.settings[self.first].share == 2 {
            return goal.to_string();
        }
        let details = if self.settings[self.first].share == 1 {
            cut(&self.input, 2000)
        } else {
            self.input.clone()
        };
        format!("Ana hedef:\n{goal}\n\nÖnceki adımın çıktısı:\n{details}")
    }
}

#[derive(Default)]
pub(super) struct Evidence {
    pub(super) before: Option<u64>,
    pub(super) current: Option<u64>,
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
                    .filter(|_| step.done)
                    .map(|text| secrets::redact(text));
                json!({
                    "role":step.role, "agent":step.conn.provider().bin(), "task":step.instruction,
                    "parallel":rule.parallel, "gate":rule.gate, "share":rule.share,
                    "model":rule.model, "effort":rule.effort,
                    "minutes":rule.minutes, "dollars":rule.dollars,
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
            if i >= first
                && r["done"] == true
                && let Some(answer) = r["answer"].as_str()
            {
                p.flow.answers.insert(i, answer.into());
                p.steps[i].done = true;
            }
            let rule = Config {
                parallel: i > 0 && r["parallel"] == true,
                gate: r["gate"].as_u64()?.min(2) as u8,
                share: r["share"].as_u64()?.min(2) as u8,
                model: r["model"].as_str()?.into(),
                effort: r["effort"].as_str()?.into(),
                minutes: r["minutes"].as_str()?.into(),
                dollars: r["dollars"].as_str()?.into(),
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
                    !secrets::scan(&r.model).is_empty() || !secrets::scan(&r.effort).is_empty()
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
    pub(super) fn cancel_run(&mut self, run: &Run) -> Task<Msg> {
        let Some(pos) = self.tabs.iter().position(|t| run.matches(self, t)) else {
            return Task::none();
        };
        let v = &mut self.extra.suite.verify;
        v.queue.retain(|x| x != run);
        if v.active.as_ref() == Some(run) {
            v.ignore = Some(run.clone());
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
    pub(in crate::suite) fn launch_pipeline_step(
        &mut self,
        idx: usize,
        _input: String,
        project: Project,
    ) -> Task<Msg> {
        let p = &mut self.extra.suite.pipeline;
        // Custom templates carry no execution settings. Never inherit another chain's permissions.
        p.flow = Graph::default();
        self.start_graph(idx, project)
    }

    pub(super) fn start_graph(&mut self, idx: usize, project: Project) -> Task<Msg> {
        let p = &mut self.extra.suite.pipeline;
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
        p.flow.project = Some(project);
        p.flow.stop = false;
        p.flow.pause = false;
        p.flow.edit = None;
        p.flow.drag = None;
        if idx == 0 {
            p.flow.input.clear()
        }
        let saved = std::mem::take(&mut p.flow.answers);
        p.flow.stage(idx);
        for (i, output) in saved {
            if (idx..p.flow.end).contains(&i) && p.steps[i].done {
                p.flow.answers.insert(i, output);
            }
        }
        p.flow.skip_completed();
        p.running = true;
        p.save();
        self.drive_stage()
    }

    fn drive_stage(&mut self) -> Task<Msg> {
        let mut tasks = vec![];
        loop {
            let p = &mut self.extra.suite.pipeline;
            let g = &mut p.flow;
            if g.next >= g.end || g.active.len() >= g.limit || g.stop || g.pause {
                break;
            }
            let i = g.next;
            let row = &p.steps[i];
            let rule = &g.settings[i];
            let prompt = format!("{}\n\n{}", row.instruction, g.payload(p.prompt.trim()));
            let option = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
            let (model, effort) = (option(&rule.model), option(&rule.effort));
            let (minutes, dollars) = rule.bounds().expect("validated before launch");
            let agent = row.conn;
            let project = g.project.clone().expect("active chain");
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
        p.active_step = p.flow.active.keys().next().copied();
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
        for (&i, a) in &p.flow.active {
            if !p.flow.stop
                && ((a.minutes > 0 && a.start.elapsed().as_secs() >= 60 * a.minutes)
                    || (a.dollars > 0.
                        && self
                            .tabs
                            .iter()
                            .any(|t| a.run.matches(self, t) && t.state.stats.usd >= a.dollars)))
            {
                let cancel = self.cancel_pipeline();
                return Task::batch([cancel, self.toast(Toast::error(LIMIT))]);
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
        if results.is_empty() {
            return Task::none();
        }
        let p = &mut self.extra.suite.pipeline;
        let g = &mut p.flow;
        for (i, result, files) in results {
            g.active.remove(&i);
            let s = &mut p.steps[i];
            s.done = result.is_ok() && !g.stop;
            s.failed = !s.done;
            g.failed |= s.failed;
            let mut answer = result.unwrap_or_else(|reason| reason);
            if !files.is_empty() {
                answer = format!("{files}\n{answer}")
            }
            g.answers.insert(i, answer);
        }
        if !g.active.is_empty() || (g.next < g.end && !g.stop && !g.pause) {
            p.save();
            return self.drive_stage();
        }
        p.active_step = None;
        p.running = false;
        if g.stop || g.next < g.end {
            p.save();
            return self.toast(Toast::new("Zincir durduruldu."));
        }
        let next = (g.end..p.steps.len()).find(|&i| !g.settings[i].parallel && g.applicable(i));
        let Some(next) = next else {
            if g.failed {
                let reason = g
                    .answers
                    .iter()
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
            return self.toast(Toast::new("Orkestratör zinciri tamamlandı."));
        };
        g.input = g.answers.values().cloned().collect::<Vec<_>>().join("\n\n");
        g.stage(next);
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
                            return Err(
                                "Doğrulama sırasında dosyalar değişti. Yeniden dene.".into()
                            );
                        }
                    }
                    Ok((ok, code, out))
                });
                return self.verify_act(Act::VerifyDone(seq, result));
            }
            Flow::Refresh if project.space.is_none() => {
                let v = &mut self.extra.suite.verify;
                if v.project.as_ref() != Some(&project) || v.active.is_some() {
                    return Task::none();
                }
                let seq = v.sequence;
                return crate::app::blocking(
                    move || stamp(Path::new(&project.dir)),
                    move |s| Flow::Refreshed(seq, s).into(),
                );
            }
            Flow::Refreshed(seq, s) => {
                let v = &mut self.extra.suite.verify;
                if seq == v.sequence && v.active.is_none() && v.project.as_ref() == Some(&project) {
                    v.evidence.current = s;
                }
                return Task::none();
            }
            Flow::Pause if p.running => p.flow.pause = true,
            _ if p.running => {}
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
                let idx = p.flow.first;
                for (i, step) in p.steps.iter_mut().enumerate().skip(idx) {
                    step.done &= p.flow.answers.contains_key(&i);
                    step.failed = false;
                    step.tab = None
                }
                return self.start_graph(idx, project);
            }
            _ => {
                let count = p.steps.len();
                let g = &mut p.flow;
                g.settings.resize(count, Config::default());
                match act {
                    Flow::Edit(i) if i < count => g.edit = (g.edit != Some(i)).then_some(i),
                    Flow::Drag(i) if i < count => g.drag = Some(i),
                    Flow::Drop(i) if i < count => {
                        if let Some(j) = g.drag.take().filter(|&j| j != i && j < count) {
                            return self.flow_act(Flow::Shift(j, i));
                        }
                    }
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
                            role: format!("Step {}", count + 1),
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
                    Flow::Limit(n) => g.limit = n.clamp(1, 4),
                    Flow::Gate(i, n) if i < count => g.settings[i].gate = n.min(2),
                    Flow::Share(i, n) if i < count => g.settings[i].share = n.min(2),
                    Flow::Agent(i, n) if i < count && n < ENGINES.len() => {
                        g.answers.remove(&i);
                        p.steps[i].conn = ENGINES[n];
                        g.settings[i].model.clear();
                        g.settings[i].effort.clear();
                    }
                    Flow::Text(i, k, text) if i < count && text.len() <= 4096 => {
                        g.answers.remove(&i);
                        let r = &mut g.settings[i];
                        match k {
                            0 => p.steps[i].role = text,
                            1 => p.steps[i].instruction = text,
                            2 => r.model = text,
                            3 => r.effort = text,
                            4 => r.minutes = text,
                            5 => r.dollars = text,
                            _ => {}
                        }
                    }
                    Flow::Save => {
                        if g.project
                            .as_ref()
                            .is_none_or(|old| old.storage_key() != project.storage_key())
                        {
                            g.reset_recovery();
                        }
                        g.project = Some(project);
                        p.save();
                        if !p.flow.warning {
                            return self.toast(Toast::new("Zincir kaydedildi."));
                        }
                    }
                    _ => {}
                }
            }
        }
        Task::none()
    }

    pub(super) fn evidence_view(&self, c: Ink) -> El<'_> {
        let v = &self.extra.suite.verify;
        let e = &v.evidence;
        let (title, color) = match (e.before, e.current) {
            (Some(a), Some(b)) if a == b => ("Son kontrolde dosyalar aynıydı.", c.muted),
            (Some(_), Some(_)) => ("Dosyalar değişti. Son sonuç güncel değil.", c.gold),
            _ => ("Dosya durumu doğrulanamadı.", c.muted),
        };
        row![
            small(title, color),
            space().width(Fill),
            e.before.map(|_| press_small(
                "Güncelliği kontrol et",
                Look::Outline,
                Some(Flow::Refresh.into())
            ))
        ]
        .align_y(Center)
        .into()
    }

    pub(super) fn graph_editor(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pipeline;
        let g = &p.flow;
        let target = self.automation_project(self.current());
        let resume = g
            .project
            .as_ref()
            .is_some_and(|old| old.storage_key() == target.storage_key());
        let parallel = g.settings.iter().any(|r| r.parallel);
        let mut body = Column::new().spacing(6);
        if !p.running {
            body = body.push(
                row![
                    small("Eşzamanlı adım", c.muted),
                    segmented(
                        ["1", "2", "3", "4"].into_iter().enumerate().map(|(i, t)| (
                            t,
                            i + 1 == g.limit,
                            Flow::Limit(i + 1).into()
                        )),
                        c
                    ),
                    space().width(Fill),
                    press_small("Yükle", Look::Outline, Some(Flow::Load.into())),
                    press_small("Kaydet", Look::Outline, Some(Flow::Save.into())),
                    press_small(
                        "+",
                        Look::Outline,
                        (p.steps.len() < MAX_ROWS).then_some(Flow::Add.into())
                    )
                ]
                .align_y(Center)
                .spacing(5),
            );
        }
        if parallel {
            body = body.push(small(
                "Paralel adımlar aynı klasörde çalışır. Yalnızca bağımsız işler seç.",
                c.gold,
            ));
        }
        if g.stop && p.running {
            body = body.push(small(crate::app::STOPPING, c.gold))
        }
        if g.pause && p.running {
            body = body.push(small("Çalışan adımlar bitince duracak.", c.gold))
        }
        let mut stage = 0;
        for (i, s) in p.steps.iter().enumerate() {
            let rule = g.settings.get(i).cloned().unwrap_or_default();
            if !rule.parallel {
                stage += 1
            }
            let tone = if s.failed {
                c.red
            } else if s.done {
                c.success
            } else if g.active.contains_key(&i) {
                c.copper
            } else {
                c.muted
            };
            let symbol = if rule.parallel { "⤷" } else { "↓" };
            let mut line = row![
                lamp(tone),
                small(
                    format!(
                        "{symbol} {stage} · {} · {}",
                        cut(&s.role, 28),
                        short_name(s.conn)
                    ),
                    c.fg
                )
            ]
            .align_y(Center)
            .spacing(5);
            if !rule.parallel && i > 0 {
                line = line.push(small(GATES[rule.gate as usize], c.muted))
            }
            line = line.push(space().width(Fill));
            if let Some(id) = s.tab {
                line = line.push(press_small(
                    "Sohbete git",
                    Look::Outline,
                    Some(Msg::Focus(id)),
                ))
            }
            if !p.running {
                line = line
                    .push(press_small(
                        "↑",
                        Look::Plain,
                        i.checked_sub(1).map(|j| Flow::Shift(i, j).into()),
                    ))
                    .push(press_small(
                        "↓",
                        Look::Plain,
                        (i + 1 < p.steps.len()).then(|| Flow::Shift(i, i + 1).into()),
                    ))
                    .push(press_small(
                        "Düzenle",
                        Look::Outline,
                        Some(Flow::Edit(i).into()),
                    ));
            }
            let node = container(line)
                .padding([7, 9])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.));
            let item: El<'_> = if p.running {
                node.into()
            } else {
                mouse_area(node)
                    .on_press(Flow::Drag(i).into())
                    .on_release(Flow::Drop(i).into())
                    .into()
            };
            body = body.push(item);
            if !p.running && g.edit == Some(i) {
                let edit = |label: &str, v: &str, k| {
                    field(label, v).on_input(move |s| Flow::Text(i, k, s).into())
                };
                body = body.push(
                    row![
                        edit("Adım rolü", &s.role, 0),
                        segmented(
                            ["Claude", "Codex", "AGY"]
                                .into_iter()
                                .enumerate()
                                .map(|(n, t)| (t, s.conn == ENGINES[n], Flow::Agent(i, n).into())),
                            c
                        ),
                        press_small(
                            "Sil",
                            Look::Danger,
                            (p.steps.len() > 1).then(|| Flow::Remove(i).into())
                        )
                    ]
                    .spacing(6)
                    .align_y(Center),
                );
                body = body.push(edit("Adım talimatı…", &s.instruction, 1));
                body = body.push(
                    row![
                        edit("Model", &rule.model, 2),
                        edit("Çaba", &rule.effort, 3),
                        edit("Dakika", &rule.minutes, 4),
                        edit("USD", &rule.dollars, 5)
                    ]
                    .spacing(6),
                );
                body = body.push(small(
                    "Sınırlar bildirilen maliyete ve geçen süreye göre uygulanır.",
                    c.muted,
                ));
                if rule.bounds().is_err() {
                    body = body.push(small(
                        "Süre 1–1440 dakika ve maliyet pozitif olmalı. Sınırsız için boş bırak.",
                        c.red,
                    ));
                }
                if i > 0 {
                    body = body.push(
                        row![
                            small("Öncekiyle paralel", c.fg),
                            switch(rule.parallel, Flow::Parallel(i).into(), c)
                        ]
                        .spacing(6)
                        .align_y(Center),
                    );
                    if !rule.parallel {
                        body = body.push(segmented(
                            GATES.into_iter().enumerate().map(|(n, label)| {
                                (label, rule.gate == n as u8, Flow::Gate(i, n as u8).into())
                            }),
                            c,
                        ));
                        body = body.push(
                            row![
                                small("Aktarım", c.muted),
                                segmented(
                                    SHARES.into_iter().enumerate().map(|(n, label)| (
                                        label,
                                        rule.share == n as u8,
                                        Flow::Share(i, n as u8).into()
                                    )),
                                    c
                                )
                            ]
                            .spacing(6)
                            .align_y(Center),
                        );
                        body = body.push(small(
                            "Özet, önceki çıktının ilk 2.000 karakterini kullanır.",
                            c.muted,
                        ));
                    }
                }
            }
        }
        if g.warning {
            body = body.push(small("Zincir kaydedilemedi.", c.red))
        }
        if !p.running && resume {
            let estimate = g.payload(&p.prompt).chars().count().div_ceil(4);
            body = body.push(
                row![
                    small(
                        format!(
                            "{} · {} · ~{estimate} token",
                            crate::lang::say("Adım"),
                            g.first + 1
                        ),
                        c.muted
                    ),
                    space().width(Fill),
                    press_small(
                        "Aşamadan devam et",
                        Look::Outline,
                        (!p.prompt.trim().is_empty()).then(|| Flow::Resume.into())
                    )
                ]
                .align_y(Center),
            );
            if !g.input.is_empty() {
                body = body.push(small(cut(&g.payload(&p.prompt), 280), c.muted))
            }
        }
        body.into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, finish, pipeline};
    use super::*;
    use crate::worker::Handle;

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
    fn recovery_skips_a_successful_parallel_sibling() {
        let mut a = app();
        let project = a.automation_project(a.current());
        let _ = a.flow_act(Flow::Parallel(1));
        pipeline(&mut a);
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
        a.extra.suite.sprint.running = true;
        a.extra.suite.sprint.queue = vec![(11, "Test".into()), (12, "Stop".into())];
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
