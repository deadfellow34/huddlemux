//! What runs by itself: a chain of assistants, the test after every answer, and the work of the
//! board one after the other.
mod flow;
use super::{Act, DialogKind};
use crate::{
    app::{App, Msg, Tab},
    extra,
    toast::Toast,
    turn::Phase,
    view::{cut, short_name},
    worker::{Command, Message},
};
pub use flow::Flow;
pub(super) use flow::{
    Config as Rule, ENGINES, GATES, MAX_ROWS, MISSING_COST, NO_MATCHING_STAGE, SHARES,
};
use huddlemux_core::{
    connection::{Connection, Profile},
    jobs::wait::LONGEST,
    remote::bridge::CHECKS,
};
use iced::Task;
use serde_json::json;
use std::collections::{HashMap, VecDeque};

/// Bind an automation to the original host, project and SSH connection.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Project {
    pub(super) dir: String,
    pub(super) space: Option<String>,
    line: Option<u64>,
}

impl Project {
    pub(super) fn storage_key(&self) -> (Option<String>, String) {
        (self.space.clone(), self.dir.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub tab: u64,
    pub turn: u64,
    pub project: Project,
    pub agent: Connection,
}

impl Run {
    fn matches(&self, app: &App, t: &Tab) -> bool {
        t.id == self.tab
            && t.turn == self.turn
            && t.chat.connection == self.agent
            && self.project == app.automation_project(t)
    }
}

fn turn_complete(t: &Tab) -> bool {
    !t.cancelled
        && t.error.is_empty()
        && t.docs
            .iter()
            .rev()
            .find_map(|d| d.attempt.as_ref())
            .is_some_and(|a| a.id == t.turn && a.status == Phase::Complete)
}

/// Whether the last turn went well. None when there is nothing to tell others about it:
/// whoever stopped it knows that, and it is no error.
fn turn_news(t: &Tab) -> Option<bool> {
    let last = t.docs.iter().rev().find_map(|d| d.attempt.as_ref());
    last.filter(|a| a.id == t.turn && !t.cancelled)?;
    Some(turn_complete(t))
}

#[derive(Clone, Debug)]
pub struct PipeStep {
    pub role: String,
    pub conn: Connection,
    pub instruction: String,
    pub tab: Option<u64>,
    pub done: bool,
    pub failed: bool,
}

pub struct PipelineState {
    pub prompt: String,
    pub preset: Option<u8>,
    pub steps: Vec<PipeStep>,
    pub active_step: Option<usize>,
    pub(super) flow: flow::Graph,
    pub running: bool,
}

impl Default for PipelineState {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            preset: Some(0),
            steps: preset_steps(0),
            active_step: None,
            flow: flow::Graph::default(),
            running: false,
        }
    }
}

impl PipelineState {
    /// Another chain comes into view. What the one before it left belongs to that one.
    pub(super) fn takes(&mut self, steps: Vec<PipeStep>) {
        self.steps = steps;
        self.preset = None;
        self.flow = flow::Graph::default();
    }
}

pub fn preset_steps(preset: u8) -> Vec<PipeStep> {
    let agy = Connection::LocalAcp(Profile::Antigravity);
    match preset {
        1 => vec![
            PipeStep {
                role: "Kodla".into(),
                conn: Connection::Codex,
                instruction: "Aşağıdaki görevi uygula ve değiştirdiğin dosyaları özetle:".into(),
                tab: None,
                done: false,
                failed: false,
            },
            PipeStep {
                role: "İncele ve doğrula".into(),
                conn: Connection::Claude,
                instruction: "Önceki adımın kod değişikliklerini hata, güvenlik ve test açısından incele, eksikleri düzelt:".into(),
                tab: None,
                done: false,
                failed: false,
            },
        ],
        2 => vec![
            PipeStep {
                role: "Mimari analiz".into(),
                conn: agy,
                instruction: "Kod tabanını inceleyip net bir uygulama planı çıkar:".into(),
                tab: None,
                done: false,
                failed: false,
            },
            PipeStep {
                role: "Uygula".into(),
                conn: Connection::Claude,
                instruction: "Aşağıdaki planı eksiksiz uygula ve test et:".into(),
                tab: None,
                done: false,
                failed: false,
            },
        ],
        _ => vec![
            PipeStep {
                role: "Planla".into(),
                conn: Connection::Claude,
                instruction: "Aşağıdaki görev için adım adım teknik plan hazırla, dosya adlarını belirt:".into(),
                tab: None,
                done: false,
                failed: false,
            },
            PipeStep {
                role: "Kodla".into(),
                conn: Connection::Codex,
                instruction: "Önceki planı uygula ve gerekli testleri yaz:".into(),
                tab: None,
                done: false,
                failed: false,
            },
            PipeStep {
                role: "İncele ve test et".into(),
                conn: agy,
                instruction: "Yapılan değişiklikleri denetle, testleri çalıştır ve varsa hataları düzelt:".into(),
                tab: None,
                done: false,
                failed: false,
            },
        ],
    }
}

#[derive(Default)]
pub struct VerifyState {
    pub enabled: bool,
    pub command: String,
    pub max_retries: Option<u8>,
    pub(super) project: Option<Project>,
    /// The project above authorizes the command. Its last run may have
    /// verified a different working directory belonging to an isolated step.
    pub(super) tested: Option<Project>,
    /// A retry consumes only the budget of its own tab and next turn.
    attempts: HashMap<u64, (u64, u8)>,
    queue: VecDeque<Run>,
    pub(super) active: Option<Run>,
    sequence: u64,
    failed: HashMap<u64, u64>,
    pub last_ok: Option<bool>,
    pub(super) evidence: flow::Evidence,
    ignore: Option<Run>,
    pub(super) cancel: Option<std::sync::mpsc::Sender<()>>,
    pub last_output: String,
}

impl VerifyState {
    fn clear_result(&mut self) {
        self.tested = None;
        self.last_ok = None;
        self.last_output.clear();
        self.evidence = flow::Evidence::default();
    }

    pub(super) fn result_for(&self, project: &Project) -> Option<&Project> {
        self.tested.as_ref().filter(|tested| {
            self.active.is_none()
                && self.last_ok.is_some()
                && (self.project.as_ref() == Some(project) || *tested == project)
        })
    }

    fn stop_active(&mut self) {
        if let Some(run) = &self.active {
            self.ignore = Some(run.clone());
            self.failed.insert(run.tab, run.turn);
            self.attempts.remove(&run.tab);
            self.cancel.take();
        }
    }
}

fn local_check(
    dir: &std::path::Path,
    command: &str,
    stop: std::sync::mpsc::Receiver<()>,
    timeout: std::time::Duration,
) -> Result<(bool, i32, String), String> {
    use huddlemux_core::jobs::wait::{self, Cut};
    // Dropping a job ends its whole process group before the queue goes on.
    let end = wait::run(dir, command, Some(&stop), timeout).map_err(|cut| match cut {
        Cut::Stopped => "Doğrulama durduruldu.".into(),
        Cut::Late => "Doğrulama zaman aşımına uğradı.".into(),
        Cut::Failed(why) => why,
    })?;
    let code = end.status.code().unwrap_or(-1);
    Ok((end.status.success(), code, end.tail(6000).into()))
}

/// A hook that fails says so with its last line. Nobody would look for it otherwise.
fn hook_told(ok: bool, code: i32, said: &str) -> Result<(), String> {
    if ok {
        return Ok(());
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    let last = huddlemux_core::secrets::redact(last.unwrap_or_default().trim());
    let words = format!("Çıkış kodu {code}. {}", cut(&last, 160));
    Err(words.trim_end().into())
}

#[derive(Default)]
pub struct SprintState {
    read_id: u64,
    pub(super) loading: bool,
    pub(super) preview: Option<(Project, Vec<(u64, String)>)>,
    pub running: bool,
    pub(super) stopping: bool,
    pub queue: Vec<(u64, String)>,
    pub(super) current: Option<(u64, String, Run)>,
    pub report: Vec<(String, bool, String)>,
}

impl App {
    pub(super) fn automation_project(&self, t: &Tab) -> Project {
        let space = t.ssh.as_ref().map(|s| s.space.clone());
        let link = space.as_ref().and_then(|space| self.ssh.links.get(space));
        let dir = match &space {
            Some(_) => link.map(|l| l.place()).unwrap_or_default(),
            None => t.chat.cwd.to_str().unwrap_or_default().to_owned(),
        };
        Project {
            dir,
            space,
            line: link.map(|l| l.line),
        }
    }

    pub(super) fn project_writable(&self, project: &Project) -> bool {
        match &project.space {
            Some(space) => self.ssh.links.get(space).is_some_and(|l| {
                l.write
                    && !l.pipe.closed()
                    && Some(l.line) == project.line
                    && l.place() == project.dir
            }),
            None => !project.dir.is_empty(),
        }
    }

    /// A chain or a night run works there, and a lost connection would end it.
    pub(crate) fn automation_waits_for(&self, space: &str) -> bool {
        let suite = &self.extra.suite;
        let chain = suite.pipeline.flow.target();
        let chain = chain.filter(|_| suite.pipeline.running && !suite.pipeline.flow.stops());
        let night = suite
            .sprint
            .current
            .as_ref()
            .map(|(_, _, run)| &run.project);
        let night = night.filter(|_| !suite.sprint.stopping);
        let there = |p: &Project| p.space.as_deref() == Some(space);
        chain.is_some_and(there) || night.is_some_and(there)
    }

    fn watch_run(&self, t: &Tab) -> Run {
        Run {
            tab: t.id,
            turn: t.turn,
            agent: t.chat.connection,
            project: self.automation_project(t),
        }
    }

    pub(super) fn start_run(
        &mut self,
        target: Project,
        agent: Connection,
        prompt: String,
    ) -> Result<(Run, Task<Msg>), String> {
        self.configured_run(target, agent, prompt, None, None)
    }
    fn configured_run(
        &mut self,
        target: Project,
        agent: Connection,
        prompt: String,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<(Run, Task<Msg>), String> {
        if !self.project_writable(&target) {
            return Err("Projeye ulaşılamıyor veya yazma izni kapalı.".into());
        }
        if prompt.len() > crate::composer::MOST {
            return Err("Mesaj çok uzun.".into());
        }
        if !huddlemux_core::secrets::scan(&prompt).is_empty() {
            return Err("Olası gizli bilgi bulundu. Mesajı gözden geçir.".into());
        }
        let (id, task) = self.begins_configured(
            (&target.dir, target.space.as_deref()),
            agent,
            prompt,
            model,
            effort,
        )?;
        let tab = self
            .tabs
            .iter()
            .find(|t| t.id == id && t.busy)
            .ok_or("Asistan başlamadı.")?;
        Ok((self.watch_run(tab), task))
    }

    /// None means the original turn or its required verification is still running.
    /// A closed, replaced or reused tab must never advance the automation.
    pub(super) fn run_result(&self, run: &Run) -> Option<Result<String, String>> {
        let Some(t) = self.tabs.iter().find(|t| run.matches(self, t)) else {
            return Some(Err("Sohbet kapandı veya hedef değişti.".into()));
        };
        // The reply goes on over there, and its connection comes back by itself.
        let suite = &self.extra.suite;
        let stops = suite.pipeline.flow.stops() || suite.sprint.stopping;
        if !stops && self.ssh_returns(t) {
            return None;
        }
        if !self.project_writable(&run.project) {
            return Some(Err("Projeye ulaşılamıyor veya yazma izni kapalı.".into()));
        }
        if t.busy || t.waiting() {
            return None;
        }
        if !turn_complete(t) {
            return Some(Err(if t.error.is_empty() {
                "Asistan adımı tamamlamadı.".into()
            } else {
                t.error.clone()
            }));
        }
        let v = &self.extra.suite.verify;
        if v.active.as_ref() == Some(run) || v.queue.contains(run) {
            return None;
        }
        if v.failed.get(&t.id) == Some(&t.turn) {
            return Some(Err("Doğrulama başarısız.".into()));
        }
        Some(Ok(crate::compare::answer(t).unwrap_or_default()))
    }

    /// Send a standalone message without taking attachments or text from the main composer.
    pub(crate) fn suite_send(&mut self, id: u64, text: String) -> Result<Task<Msg>, String> {
        let pos = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or("Sohbet kapandı.")?;
        let visible = std::mem::replace(&mut self.active, pos);
        let behind = std::mem::replace(&mut self.behind, true);
        let sent = self.send_separate(text);
        self.active = visible;
        self.behind = behind;
        sent
    }

    fn send_separate(&mut self, text: String) -> Result<Task<Msg>, String> {
        let t = self.current();
        if t.busy
            || t.waiting()
            || t.loading
            || t.transfer.is_some()
            || t.making.is_some()
            || t.runs_there()
            || t.carry.is_some()
            || t.ssh
                .as_ref()
                .is_some_and(|s| s.asks() || !s.files.is_empty() || s.claim.is_some())
            || !self.may_work()
            || self.needs_copy_before_send()
            || self.spent_out(t.id)
            || (t.ssh.is_none() && t.chat.cwd.as_os_str().is_empty())
        {
            return Err("Sohbet gönderime hazır değil. Ana sohbeti kontrol et.".into());
        }
        if text.len() > crate::composer::MOST {
            return Err("Mesaj çok uzun.".into());
        }
        if self.judge(text.trim()) != crate::composer::Line::Message {
            return Err("Komutları ana sohbette çalıştır.".into());
        }
        if !huddlemux_core::secrets::scan(&text).is_empty() {
            return Err("Olası gizli bilgi bulundu. Mesajı gözden geçir.".into());
        }
        let turn = t.turn;
        self.maybe_suggest_rule(&text);
        let draft = std::mem::take(&mut self.tab().draft);
        let sent = self.dispatch(
            Command::Send(Message {
                text: crate::composer::spoken(text),
                pictures: Vec::new(),
            }),
            None,
        );
        let t = self.tab();
        t.draft = draft;
        if !t.busy || turn == t.turn {
            return Err("Mesaj gönderilemedi. Ana sohbeti kontrol et.".into());
        }
        Ok(sent)
    }

    pub(super) fn pipeline_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::PipePrompt(s) if !self.extra.suite.pipeline.running => {
                self.extra.suite.pipeline.flow.reset_recovery();
                self.extra.suite.pipeline.prompt = s
            }
            Act::PipePreset(p) => {
                if !self.extra.suite.pipeline.running {
                    self.extra.suite.pipeline.preset = Some(p);
                    self.extra.suite.pipeline.steps = preset_steps(p);
                    self.extra.suite.pipeline.flow = flow::Graph::default();
                }
            }
            Act::PipeStop => return self.cancel_pipeline(),
            Act::PipeStart if !self.extra.suite.pipeline.running => {
                let goal = self.extra.suite.pipeline.prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Önce zincir için bir görev yaz."));
                }
                return self.start_graph(
                    0,
                    self.automation_project(self.current()),
                    flow::Start::Fresh,
                );
            }
            _ => {}
        }
        Task::none()
    }

    // --- Auto-Verify Loop ---
    pub(crate) fn enable_verify(&mut self, command: &str) {
        let project = self.automation_project(self.current());
        let v = &mut self.extra.suite.verify;
        if v.active.is_some() {
            return;
        }
        v.project = Some(project);
        v.command = command.trim().to_owned();
        v.attempts.clear();
        v.clear_result();
        v.enabled = true;
    }

    pub(super) fn verifying(&self) -> bool {
        let v = &self.extra.suite.verify;
        v.active.is_some() || !v.queue.is_empty()
    }
    pub(super) fn verify_act(&mut self, act: Act) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let v = &mut self.extra.suite.verify;
        match act {
            Act::VerifyCmd(s) if v.active.is_none() => {
                // Half of a line must not run by itself, so it is switched on again when it is
                // whole.
                v.enabled &= v.project.as_ref() == Some(&project) && v.command == s;
                v.project = Some(project);
                v.command = s;
                v.attempts.clear();
                v.clear_result();
            }
            Act::VerifyRetries(n) if v.active.is_none() => v.max_retries = Some(n.min(5)),
            Act::VerifyToggle(on) => {
                if on && v.active.is_some() {
                    return Task::none();
                }
                if on {
                    if v.project.as_ref() != Some(&project) {
                        v.command.clear();
                        v.clear_result();
                    }
                    v.project = Some(project);
                }
                v.enabled = on;
                v.attempts.clear();
                if !on {
                    v.stop_active();
                    for run in v.queue.drain(..) {
                        v.failed.insert(run.tab, run.turn);
                    }
                }
            }
            Act::VerifyStop if v.project.as_ref() == Some(&project) => v.stop_active(),
            Act::VerifyRunNow => {
                if v.active.is_none()
                    && !v.command.trim().is_empty()
                    && v.project.as_ref() == Some(&project)
                {
                    let check = self.watch_run(self.current());
                    self.extra.suite.verify.queue.push_back(check);
                    return self.start_next_check();
                }
            }
            Act::VerifyDone(sequence, res) if v.sequence == sequence => {
                let Some(check) = v.active.take() else {
                    return Task::none();
                };
                v.cancel.take();
                if v.ignore.take().as_ref() == Some(&check) {
                    v.clear_result();
                    return self.start_next_check();
                }
                let retries = v
                    .attempts
                    .get(&check.tab)
                    .filter(|(turn, _)| *turn == check.turn)
                    .map_or(0, |(_, n)| *n);
                let record = match &res {
                    Ok((passed, code, _)) if self.tabs.iter().any(|t| check.matches(self, t)) => {
                        super::timeline::checked(&check, *passed, *code, retries)
                    }
                    _ => Task::none(),
                };
                let finished = self.finish_check(check, res);
                return Task::batch([record, finished, self.start_next_check()]);
            }
            _ => {}
        }
        Task::none()
    }

    fn finish_check(&mut self, run: Run, res: Result<(bool, i32, String), String>) -> Task<Msg> {
        if !self.tabs.iter().any(|t| run.matches(self, t)) {
            return Task::none();
        }
        let v = &mut self.extra.suite.verify;
        let attempts = v
            .attempts
            .remove(&run.tab)
            .filter(|(turn, _)| *turn == run.turn)
            .map_or(0, |(_, n)| n);
        v.tested = Some(run.project.clone());
        v.last_ok = Some(false);
        v.failed.insert(run.tab, run.turn);
        let (ok, code, out) = match res {
            Ok(res) => res,
            Err(why) => {
                v.last_output = why.clone();
                return self.toast(Toast::error(why));
            }
        };
        v.last_output = out.clone();
        if ok {
            v.last_ok = Some(true);
            v.failed.remove(&run.tab);
            let message = crate::lang::say("Test geçti.");
            let success = if v.project.as_ref() != Some(&run.project) {
                format!("{message} · {}", cut(&run.project.dir, 90))
            } else {
                message.into_owned()
            };
            return self.toast(Toast::new(success));
        }
        let max = v.max_retries.unwrap_or(1).min(5);
        if !v.enabled
            || !self
                .extra
                .suite
                .pipeline
                .flow
                .verifies(&run, v.project.as_ref())
            || attempts >= max
        {
            return self.toast(Toast::error(format!("Test başarısız (çıkış kodu {code}).")));
        }
        let attempt = attempts + 1;
        let cmd = &v.command;
        let msg = format!(
            "`{cmd}` testi başarısız oldu (çıkış kodu {code}, deneme {attempt}/{max}). Hataları düzelt:\n```\n{out}\n```"
        );
        let sent = match self.suite_send(run.tab, msg) {
            Ok(task) => task,
            Err(why) => return self.toast(Toast::error(why)),
        };
        let next = run.turn + 1;
        let suite = &mut self.extra.suite;
        suite.verify.attempts.insert(run.tab, (next, attempt));
        // A retry still needs a passing check, even if verification changes while it runs.
        suite.verify.failed.insert(run.tab, next);
        // Follow only the retry we dispatched, never a user's later message.
        let watched = suite
            .pipeline
            .flow
            .live_runs()
            .chain(suite.sprint.current.iter_mut().map(|(_, _, run)| run))
            .chain(
                suite
                    .pro
                    .council_tabs
                    .iter_mut()
                    .filter_map(|m| m.run.as_mut().ok()),
            )
            .chain(suite.pro.council_summary.iter_mut());
        for tracked in watched.filter(|tracked| **tracked == run) {
            tracked.turn = next;
        }
        Task::batch([
            sent,
            self.toast(Toast::new(format!(
                "Test başarısız, hata asistana gönderildi ({attempt}/{max})."
            ))),
        ])
    }

    fn start_next_check(&mut self) -> Task<Msg> {
        if self.extra.suite.verify.active.is_some() {
            return Task::none();
        }
        let (run, tab) = loop {
            let Some(run) = self.extra.suite.verify.queue.pop_front() else {
                return Task::none();
            };
            if let Some(tab) = self.tabs.iter().find(|t| run.matches(self, t)) {
                break (run, tab);
            }
        };
        let allowed = self.project_writable(&run.project);
        let v = &mut self.extra.suite.verify;
        let cmd_line = v.command.trim().to_owned();
        v.active = Some(run);
        v.clear_result();
        v.sequence += 1;
        let sequence = v.sequence;
        if !allowed {
            return Task::done(
                Act::VerifyDone(
                    sequence,
                    Err("Projeye ulaşılamıyor veya yazma izni kapalı.".into()),
                )
                .into(),
            );
        }
        let (cancel, stop) = std::sync::mpsc::channel();
        // An older host runs it to its end, whatever is said here.
        let far = tab.ssh.as_ref().map(|s| self.ssh.links.get(&s.space));
        let stops = |link: Option<&crate::ssh::Link>| link.is_some_and(|l| l.knows(CHECKS));
        // Without its sender it would be stopped at once, so that lives as long as the check.
        let (goes_on, cancel) = match far.is_none_or(stops) {
            true => (None, Some(cancel)),
            false => (Some(cancel), None),
        };
        v.cancel = cancel;
        let cmd_local = cmd_line.clone();
        self.suite_check(
            tab,
            json!({"op":"verify","command":cmd_line}),
            stop,
            |v| {
                Ok((
                    v["ok"] == true,
                    v["code"].as_i64().unwrap_or(-1) as i32,
                    v["output"].as_str().unwrap_or_default().to_owned(),
                    None,
                ))
            },
            move |dir, stop| {
                let _goes_on = goes_on;
                let before = flow::stamp(&dir);
                let (ok, code, tail) = local_check(&dir, &cmd_local, stop, LONGEST)?;
                let stamp = before.map(|before| (before, flow::stamp(&dir)));
                Ok((ok, code, tail, stamp))
            },
            move |res| Act::Flow(Flow::Checked(sequence, res)).into(),
        )
    }

    // --- Autonomous Sprint / Night Runner ---
    pub(super) fn refresh_sprint(&mut self, start: bool) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let sp = &mut self.extra.suite.sprint;
        if sp.running || (start && sp.loading) {
            return Task::none();
        }
        sp.read_id += 1;
        sp.loading = true;
        let id = sp.read_id;
        self.read_sprint_board(move |result| {
            Act::SprintRead(id, project.clone(), start, result).into()
        })
    }

    pub(super) fn sprint_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::SprintStop => {
                let sp = &mut self.extra.suite.sprint;
                sp.read_id += 1;
                sp.loading = false;
                sp.queue.clear();
                if let Some((_, _, run)) = sp.current.clone() {
                    sp.stopping = true;
                    return self.cancel_run(&run);
                }
                sp.running = false;
                Task::none()
            }
            Act::SprintStart => self.refresh_sprint(true),
            Act::SprintRead(id, project, start, result)
                if id == self.extra.suite.sprint.read_id && self.extra.suite.sprint.loading =>
            {
                self.extra.suite.sprint.loading = false;
                if self.automation_project(self.current()) != project
                    || !matches!(
                        self.extra.card,
                        Some(extra::Card::Suite(DialogKind::Sprint))
                    )
                {
                    return Task::none();
                }
                let Ok(board) = result else {
                    self.extra.suite.sprint.preview = None;
                    return self.board_act(crate::board::Act::Read(result));
                };
                let _ = self.board_act(crate::board::Act::Read(Ok(board)));
                let todo = self.board_todo_items();
                let preview = (project, todo.clone());
                let changed = self.extra.suite.sprint.preview.as_ref() != Some(&preview);
                self.extra.suite.sprint.preview = Some(preview);
                if !start {
                    return Task::none();
                }
                if changed {
                    return self.toast(Toast::error(
                        "Görevler değişti. Listeyi kontrol edip yeniden başlat.",
                    ));
                }
                if todo.is_empty() {
                    return self.toast(Toast::error(
                        "İş panosunda “Yapılacak” görev yok. Önce İş panosuna görev ekle.",
                    ));
                }
                self.extra.suite.sprint.queue = todo;
                self.extra.suite.sprint.report.clear();
                self.extra.suite.sprint.stopping = false;
                self.extra.suite.sprint.running = true;
                self.extra.suite.sprint.current = None;
                self.advance_sprint(
                    self.automation_project(self.current()),
                    self.current().chat.connection,
                )
            }
            _ => Task::none(),
        }
    }

    fn advance_sprint(&mut self, project: Project, conn: Connection) -> Task<Msg> {
        if !self.extra.suite.sprint.running {
            return Task::none();
        }
        // An entry may have been deleted, finished or begun by hand in the meantime.
        let mut queue = std::mem::take(&mut self.extra.suite.sprint.queue);
        queue.retain(|(id, _)| self.board_waits(*id));
        self.extra.suite.sprint.queue = queue;
        let Some((entry_id, text)) = self.extra.suite.sprint.queue.first().cloned() else {
            self.extra.suite.sprint.running = false;
            self.extra.suite.sprint.current = None;
            let ok = self
                .extra
                .suite
                .sprint
                .report
                .iter()
                .filter(|r| r.1)
                .count();
            let total = self.extra.suite.sprint.report.len();
            return self.toast(Toast::new(format!(
                "İşler bitti: {ok}/{total} görev tamamlandı."
            )));
        };
        self.extra.suite.sprint.queue.remove(0);
        match self.start_run(project, conn, text.clone()) {
            Ok((run, task)) => {
                let mark = self.board_begun(entry_id, run.tab);
                self.extra.suite.sprint.current = Some((entry_id, text, run));
                Task::batch([task, mark])
            }
            Err(why) => {
                self.extra
                    .suite
                    .sprint
                    .report
                    .push((text, false, why.clone()));
                self.extra.suite.sprint.running = false;
                self.toast(Toast::error(why))
            }
        }
    }

    pub(super) fn sprint_follows(&mut self) -> Task<Msg> {
        let Some((_, _, run)) = &self.extra.suite.sprint.current else {
            return Task::none();
        };
        let Some(mut result) = self.run_result(run) else {
            return Task::none();
        };
        let sp = &mut self.extra.suite.sprint;
        let Some((entry, title, run)) = sp.current.take() else {
            return Task::none();
        };
        if std::mem::take(&mut sp.stopping) {
            result = Err("İşler durduruldu.".to_owned());
        }
        match result {
            Ok(answer) => {
                let answer = huddlemux_core::model::clean(&answer);
                sp.report.push((title, true, cut(&answer, 140)));
                let mark = self.board_act(crate::board::Act::Move(entry, 2));
                Task::batch([mark, self.advance_sprint(run.project, run.agent)])
            }
            Err(why) => {
                sp.report.push((title, false, why.clone()));
                sp.running = false;
                let reset = self.board_act(crate::board::Act::Move(entry, 0));
                Task::batch([reset, self.toast(Toast::error(why))])
            }
        }
    }

    /// Watches completed turns to trigger Auto-Verify, Outbound Webhooks, and Decision extraction.
    pub(super) fn turn_hooks_follow(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        // Approval waiting webhook
        let hook_on = self.extra.suite.hook.enabled && self.extra.suite.hook.configured();
        if hook_on && self.extra.suite.hook.on_approval {
            for (title, tool) in self.new_approvals() {
                let hook = self.extra.suite.hook.clone();
                std::thread::spawn(move || {
                    let _ = hook.send(&title, &tool);
                });
            }
        }
        // Finished turn checks across tabs
        for t in &self.tabs {
            if t.turn == 0
                || t.busy
                || t.waiting()
                || self.ssh_returns(t)
                || self.extra.suite.seen_done.get(&t.id).copied() == Some(t.turn)
            {
                continue;
            }
            self.extra.suite.seen_done.insert(t.id, t.turn);
            let Some(ok) = turn_news(t) else {
                continue;
            };
            let run = self.watch_run(t);
            let answer = if ok && (hook_on || self.extra.suite.auto_decisions) {
                crate::compare::answer(t).unwrap_or_default()
            } else {
                String::new()
            };
            // Outbound Webhook on done/error
            if hook_on
                && ((ok && self.extra.suite.hook.on_done)
                    || (!ok && self.extra.suite.hook.on_error))
            {
                let hook = self.extra.suite.hook.clone();
                let title = &t.title;
                let head = if ok {
                    format!("Yanıt hazır · {title}")
                } else {
                    format!("Hata · {title}")
                };
                let body = if ok {
                    cut(&answer, 240)
                } else {
                    t.error.clone()
                };
                let body = body + &self.remote.link_of(t.id);
                std::thread::spawn(move || {
                    let _ = hook.send(&head, &body);
                });
            }
            // Auto-extract decisions from finished replies
            if ok
                && self.extra.suite.auto_decisions
                && !answer.is_empty()
                && self.project_writable(&run.project)
                && huddlemux_core::profile::DecisionLog::default().extract_from_reply(&answer) > 0
            {
                let text = answer;
                let project = run.project.clone();
                tasks.push(self.suite_bridge_for(
                    t,
                    json!({"op":"decisions","action":"extract","text":text}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::profile::DecisionLog::decode(&p))
                    },
                    move |dir| {
                        let _lock = huddlemux_core::profile::DecisionLog::lock(&dir)?;
                        let mut log = huddlemux_core::profile::DecisionLog::load(&dir);
                        if log.extract_from_reply(&text) > 0 {
                            log.save(&dir)?;
                        }
                        Ok(log)
                    },
                    move |res| Act::DecLoaded(project.clone(), res).into(),
                ));
            }
            // #2 Keep every completed turn in the configured project, even behind another tab.
            if ok
                && self.extra.suite.verify.enabled
                && !self.extra.suite.verify.command.trim().is_empty()
                && self
                    .extra
                    .suite
                    .pipeline
                    .flow
                    .verifies(&run, self.extra.suite.verify.project.as_ref())
            {
                self.extra.suite.verify.queue.push_back(run);
            }
            // #24 Trusted Project Event Hooks (`on_turn_done` / `on_error`) — 0 tokens, opt-in only
            tasks.push(self.project_hook(t, ok));
        }
        tasks.push(self.start_next_check());
        Task::batch(tasks)
    }

    /// What waits for the user in any chat and was not told yet.
    fn new_approvals(&mut self) -> Vec<(String, String)> {
        let tabs = &self.tabs;
        let seen = &mut self.extra.suite.seen_approval;
        seen.retain(|id, _| tabs.iter().any(|t| t.id == *id));
        let mut news = Vec::new();
        for t in tabs {
            if let Some(req) = t.pending.first()
                && seen.insert(t.id, req.key) != Some(req.key)
            {
                let tab_title = &t.title;
                let title = format!("İzin bekliyor · {tab_title}");
                let link = self.remote.link_of(t.id);
                news.push((title, req.ask.action.clone() + &link))
            }
        }
        news
    }

    /// The hook of the project whose reply is over. Its profile is read the first time: the
    /// permission of the user is kept, and must not wait for the window of the profile.
    fn project_hook(&self, t: &Tab, ok: bool) -> Task<Msg> {
        let key = Self::profile_key_of(t);
        if self.extra.suite.profiles.contains_key(&key) {
            return match self.trusted_project_hook(&key, ok) {
                Some(cmd) => self.run_trusted_hook(t, cmd),
                None => Task::none(),
            };
        }
        // Nothing was ever allowed, so nothing has to be read.
        if !huddlemux_core::workspace_meta::any_hook_trusted() {
            return Task::none();
        }
        let id = t.id;
        self.read_profile(t, move |res| match res {
            Ok(profile) => Act::ProfileSeen(id, ok, key.clone(), Box::new(profile)).into(),
            // An older host has no profiles.
            Err(_) => Msg::Seen,
        })
    }
    pub(super) fn profile_seen(
        &mut self,
        id: u64,
        ok: bool,
        key: String,
        profile: huddlemux_core::profile::ProjectProfile,
    ) -> Task<Msg> {
        self.extra.suite.profiles.insert(key.clone(), profile);
        let tab = self.tabs.iter().find(|t| t.id == id);
        match tab.filter(|t| Self::profile_key_of(t) == key) {
            Some(t) => self.project_hook(t, ok),
            None => Task::none(),
        }
    }

    fn trusted_project_hook(&self, key: &str, ok: bool) -> Option<String> {
        if !self.trusts_profile(key) {
            return None;
        }
        let prof = self.extra.suite.profiles.get(key)?;
        let cmd = if ok {
            &prof.on_turn_done
        } else {
            &prof.on_error
        };
        let cmd = cmd.trim();
        (!cmd.is_empty()).then(|| cmd.to_owned())
    }

    pub(super) fn run_trusted_hook(&self, t: &Tab, cmd_line: String) -> Task<Msg> {
        if !self.project_writable(&self.automation_project(t)) {
            return Task::none();
        }
        let Some(p) = self.extra.suite.profiles.get(&Self::profile_key_of(t)) else {
            return Task::none();
        };
        let expected = p.encode();
        let cmd_local = cmd_line.clone();
        self.suite_bridge_for(
            t,
            json!({"op":"profile-hook","command":cmd_line,"expected":expected}),
            |v| {
                let code = v["code"].as_i64().unwrap_or(-1) as i32;
                let said = v["output"].as_str().unwrap_or_default();
                hook_told(v["ok"] == true, code, said)
            },
            move |dir| {
                if huddlemux_core::profile::ProjectProfile::load(&dir).encode() != expected {
                    return Err("Profil değişti. Yenileyip tekrar onayla.".into());
                }
                let plan = huddlemux_core::jobs::Plan::new(&dir, &format!("!{cmd_local}"))?;
                // What it starts may go on after its end, so its output is not waited for.
                let mut child = plan.command();
                let status = child
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                let status = status.map_err(|e| e.to_string())?;
                hook_told(status.success(), status.code().unwrap_or(-1), "")
            },
            |end| match end {
                Ok(()) => Msg::Seen,
                Err(why) => Msg::Say(Toast::error(format!("Proje kancası çalışmadı. {why}"))),
            },
        )
    }

    pub(crate) fn open_verify_dialog(&mut self) -> Task<Msg> {
        self.suite_act(Act::Open(DialogKind::Verify))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Doc,
        compare::left_out,
        worker::{Handle, Output},
    };
    use huddlemux_core::profile::DecisionLog;
    use iced::widget::text_editor::Content;

    pub(super) fn app() -> App {
        let mut app = App::new().0;
        app.tab().chat.cwd = std::env::temp_dir();
        let dir = app.current().chat.cwd.clone();
        app.diagnostics = crate::probes::Probes::sample(&dir, 500);
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let _ = app.probe(agy, crate::probes::Probe::Check);
        let mut row = app.diagnostics.row(agy, &dir).unwrap().clone();
        row.ticket.id = 1;
        row.ticket.action = crate::probes::Probe::Check;
        row.status = Ok(Some(crate::probes::Found {
            version: "1".into(),
            words: "ok".into(),
        }));
        assert!(app.accept_probe(std::sync::Arc::new(row)));
        app
    }

    pub(super) fn finish(t: &mut Tab, result: Result<(), String>) {
        t.apply_output(Output::Delta("Yanıt".into()));
        t.apply_output(Output::Done(Box::new(t.chat.clone()), result));
    }

    pub(super) fn pipeline(a: &mut App) {
        let _ = a.suite_act(Act::PipePrompt("Sınama".into()));
        let _ = a.suite_act(Act::PipeStart);
        assert!(a.extra.suite.pipeline.running);
        assert!(a.tabs.last().unwrap().busy);
    }

    #[test]
    fn sprint_reads_on_open_and_rechecks_the_same_project_before_running() {
        let mut a = app();
        let project = a.automation_project(a.current());
        let _ = a.suite_act(Act::Open(DialogKind::Sprint));
        assert!(a.extra.suite.sprint.loading);
        let dir = a.home_of(&a.current().chat.cwd).to_owned();
        let entry = |id| json!({"id":id,"text":"task","state":0,"space":"","dir":dir});
        let _ = a.suite_act(Act::SprintRead(
            1,
            project.clone(),
            false,
            Ok((vec![entry(1)], vec![])),
        ));
        assert_eq!(a.board_todo_items().len(), 1);
        let _ = a.suite_act(Act::SprintStart);
        let _ = a.suite_act(Act::SprintRead(
            2,
            project.clone(),
            true,
            Ok((vec![entry(2)], vec![])),
        ));
        assert_eq!(a.tabs.len(), 1);
        let _ = a.suite_act(Act::SprintStart);
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        let _ = a.suite_act(Act::SprintRead(
            3,
            project,
            true,
            Ok((vec![entry(2)], vec![])),
        ));
        assert!(!a.extra.suite.sprint.running);
    }

    #[test]
    fn council_deduplicates_launch_and_requires_explicit_partial_synthesis() {
        let mut a = app();
        let _ = a.suite_act(Act::CouncilPrompt("test".into()));
        let _ = a.suite_act(Act::CouncilStart);
        let _ = a.suite_act(Act::CouncilStart);
        assert_eq!(a.extra.suite.pro.council_id, 1);
        assert_eq!(a.tabs.len(), 4);
        finish(&mut a.tabs[1], Ok(()));
        finish(&mut a.tabs[2], Ok(()));
        finish(&mut a.tabs[3], Err("failed".into()));
        let _ = a.suite_act(Act::CouncilSynthesize(1, false));
        assert_eq!(a.tabs.len(), 4);
        let _ = a.suite_act(Act::CouncilRetry(1, 0));
        assert_eq!(a.tabs.len(), 4);
        let _ = a.suite_act(Act::CouncilRetry(1, 2));
        assert_eq!(a.tabs.len(), 5);
        finish(&mut a.tabs[4], Err("failed".into()));
        let _ = a.suite_act(Act::CouncilSynthesize(1, true));
        assert_eq!(a.tabs.len(), 6);
        assert!(a.tabs[5].docs[0].raw.contains("Yanıt eksik."));
        let _ = a.suite_act(Act::CouncilStop(0));
        assert!(!a.tabs[5].cancelled);
        let _ = a.suite_act(Act::CouncilStop(1));
        assert!(a.tabs[5].cancelled);
    }

    #[test]
    fn the_referee_of_the_council_reads_the_whole_answers() {
        let sums_up = |long: usize| {
            let mut a = app();
            let _ = a.suite_act(Act::CouncilPrompt("test".into()));
            let _ = a.suite_act(Act::CouncilStart);
            for (at, t) in a.tabs[1..4].iter_mut().enumerate() {
                let half = "ş".repeat(long / 2);
                t.apply_output(Output::Delta(format!("{half} orta{at} {half}")));
                finish(t, Ok(()));
            }
            let _ = a.suite_act(Act::CouncilSynthesize(1, false));
            assert_eq!(a.tabs.len(), 5, "{long}");
            a.tabs[4].docs[0].raw.clone()
        };
        let told = sums_up(8000);
        assert!((0..3).all(|at| told.contains(&format!("orta{at}"))));
        assert!(!told.contains(left_out()));
        // What does not fit into one message is cut, and the referee is told.
        let told = sums_up(60_000);
        assert_eq!(told.matches(left_out()).count(), 3);
    }

    #[test]
    fn stopped_verification_cannot_schedule_a_retry() {
        let mut a = app();
        a.enable_verify("echo test");
        pipeline(&mut a);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        let _ = a.suite_act(Act::VerifyStop);
        assert!(a.extra.suite.verify.cancel.is_none());
        let _ = a.suite_act(Act::VerifyDone(1, Ok((false, 1, "late".into()))));
        let _ = a.suite_follows();
        assert!(!a.verifying());
        assert_eq!(a.tabs[1].turn, 1);
        assert!(!a.extra.suite.pipeline.running);
    }

    #[cfg(unix)]
    #[test]
    fn local_verification_bounds_output_and_stops_an_endless_command() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir();
        let (tx, rx) = std::sync::mpsc::channel();
        let (_, code, out) = local_check(
            &dir,
            "printf '%200000sTAIL' x; exit 37",
            rx,
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(code, 37);
        assert!(out.ends_with("TAIL") && out.len() <= 6000);
        drop(tx);
        let (tx, rx) = std::sync::mpsc::channel();
        let started = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(tx);
        });
        assert!(local_check(&dir, "sleep 30 & wait", rx, Duration::from_secs(15)).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        let (_tx, rx) = std::sync::mpsc::channel();
        assert!(
            local_check(&dir, "sleep 30", rx, Duration::ZERO)
                .unwrap_err()
                .contains("zaman")
        );
    }

    #[test]
    fn a_step_whose_check_was_still_waiting_when_it_stopped_is_not_done() {
        let mut a = app();
        a.enable_verify("echo test");
        pipeline(&mut a);
        let other = a.watch_run(a.current());
        a.extra.suite.verify.active = Some(other);
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.verify.queue.len(), 1);
        let _ = a.suite_act(Act::PipeStop);
        let _ = a.suite_follows();
        let step = &a.extra.suite.pipeline.steps[0];
        assert!(!step.done && step.failed);
    }

    #[test]
    fn half_of_a_command_never_runs_by_itself() {
        let mut a = app();
        a.enable_verify("cargo test");
        let _ = a.suite_act(Act::VerifyCmd("cargo test".into()));
        assert!(a.extra.suite.verify.enabled);
        let _ = a.suite_act(Act::VerifyCmd("cargo tes".into()));
        assert!(!a.extra.suite.verify.enabled);
        let _ = a.suite_act(Act::VerifyToggle(true));
        assert!(a.extra.suite.verify.enabled);
        assert_eq!(a.extra.suite.verify.command, "cargo tes");
    }

    #[test]
    fn a_run_waits_for_a_connection_that_comes_back_by_itself() {
        let mut a = app();
        a.far("Ofis", "/srv/site".into());
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        let t = a.tab();
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("iş".into(), None);
        let run = a.watch_run(a.current());
        a.extra.suite.sprint.current = Some((1, "iş".into(), run.clone()));
        assert!(a.automation_waits_for(&space));
        // The link breaks and the chat says so.
        a.ssh.links[&space].pipe.close();
        a.tab().busy = false;
        a.tab().error = "kesildi".into();
        assert!(a.run_result(&run).is_none());
        let _ = a.turn_hooks_follow();
        assert!(!a.extra.suite.seen_done.contains_key(&run.tab));
        // The same connection goes on, and the reply is asked for again.
        let link = a.ssh.links.get_mut(&space).unwrap();
        link.pipe = crate::ssh::Pipe::to(|_| Ok(json!({})));
        link.generation += 1;
        a.tab().ssh.as_mut().unwrap().reattach = true;
        assert!(a.run_result(&run).is_none());
        a.tab().ssh.as_mut().unwrap().reattach = false;
        a.tab().error.clear();
        a.tab().busy = true;
        assert!(a.run_result(&run).is_none());
        // Whoever stops it does not wait for a link.
        a.ssh.links[&space].pipe.close();
        a.tab().busy = false;
        a.extra.suite.sprint.stopping = true;
        assert!(a.run_result(&run).unwrap().is_err());
        // Another connection brings no permission of the one before.
        a.extra.suite.sprint.stopping = false;
        a.ssh.links.get_mut(&space).unwrap().line += 1;
        assert!(a.run_result(&run).unwrap().is_err());
    }

    #[test]
    fn a_chat_behind_that_waits_for_the_user_is_told_once() {
        let mut a = app();
        let waits = |t: &mut Tab, key| {
            let ask = crate::worker::Request::new(t.id, 1, key, "Bash".into(), "{}".into());
            t.pending = vec![ask]
        };
        a.tab().title = "Öndeki".into();
        waits(a.tab(), 1);
        let (id, chat) = (a.current().id + 1, a.current().chat.clone());
        let mut behind = Tab::new(id, chat, "Arkadaki".into());
        waits(&mut behind, 1);
        a.tabs.push(behind);
        let names = |a: &mut App| {
            let news = a.new_approvals().into_iter();
            news.map(|(title, _)| title).collect::<Vec<_>>()
        };
        assert_eq!(
            names(&mut a),
            ["İzin bekliyor · Öndeki", "İzin bekliyor · Arkadaki"]
        );
        assert!(names(&mut a).is_empty());
        waits(&mut a.tabs[1], 2);
        assert_eq!(names(&mut a), ["İzin bekliyor · Arkadaki"]);
    }

    #[test]
    fn failed_attempt_with_no_tab_error_stops_the_pipeline() {
        let mut a = app();
        pipeline(&mut a);
        let t = a.tabs.last_mut().unwrap();
        finish(t, Err("Bağlantı kesildi".into()));
        assert!(t.error.is_empty());
        let _ = a.suite_follows();
        assert!(!a.extra.suite.pipeline.running);
        assert!(a.extra.suite.pipeline.steps[0].failed);
        assert_eq!(a.tabs.len(), 2);
    }

    #[test]
    fn another_active_project_cannot_redirect_or_replace_a_running_chain() {
        let mut a = app();
        let original = a.current().chat.cwd.clone();
        pipeline(&mut a);
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        let _ = a.suite_act(Act::PipePrompt("Diğer hedef".into()));
        let _ = a.suite_act(Act::PipeStart);
        assert_eq!(a.tabs.len(), 2);
        finish(a.tabs.last_mut().unwrap(), Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.pipeline.active_step, Some(1));
        let next = a.tabs.last().unwrap();
        assert_eq!(next.chat.cwd, original);
        assert!(next.docs[0].raw.contains("Sınama"));
        assert!(!next.docs[0].raw.contains("Diğer hedef"));
    }

    #[test]
    fn a_reused_or_closed_tab_can_never_supply_the_next_step() {
        for closed in [true, false] {
            let mut a = app();
            pipeline(&mut a);
            if closed {
                a.tabs.pop();
            } else {
                let t = a.tabs.last_mut().unwrap();
                finish(t, Ok(()));
                t.turn += 1;
            }
            let _ = a.suite_follows();
            assert!(!a.extra.suite.pipeline.running);
            assert!(a.extra.suite.pipeline.steps[0].failed);
        }
    }

    #[test]
    fn chain_waits_for_background_verification_and_preserves_the_main_draft_on_retry() {
        let mut a = app();
        a.enable_verify("cargo check");
        pipeline(&mut a);
        let t = a.tabs.last_mut().unwrap();
        let id = t.id;
        let (worker, inbox) = Handle::idle();
        t.worker = Some(worker);
        finish(t, Ok(()));
        t.draft = Content::with_text("Ana taslak");
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        let _ = a.suite_act(Act::Open(DialogKind::Verify));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.verify.active.as_ref().unwrap().tab, id);
        assert_eq!(a.extra.suite.pipeline.active_step, Some(0));
        let _ = a.suite_act(Act::VerifyDone(1, Ok((false, 1, "Test hatası".into()))));
        assert_eq!(inbox.try_recv().unwrap().turn, 2);
        let t = a.tabs.last_mut().unwrap();
        assert_eq!(t.draft.text(), "Ana taslak");
        finish(t, Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.pipeline.active_step, Some(0));
        let _ = a.suite_act(Act::VerifyDone(1, Ok((true, 0, String::new()))));
        assert!(a.extra.suite.verify.active.is_some());
        let _ = a.suite_act(Act::VerifyDone(2, Ok((true, 0, String::new()))));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.pipeline.active_step, Some(1));
        assert_eq!(a.tabs.last().unwrap().chat.cwd, std::env::temp_dir());
    }

    #[test]
    fn changing_verification_during_a_retry_cannot_advance_the_chain() {
        for switch_project in [false, true] {
            let mut a = app();
            a.enable_verify("cargo check");
            pipeline(&mut a);
            let t = a.tabs.last_mut().unwrap();
            let (worker, inbox) = Handle::idle();
            t.worker = Some(worker);
            finish(t, Ok(()));
            let _ = a.suite_follows();
            let _ = a.suite_act(Act::VerifyDone(1, Ok((false, 1, "Test hatası".into()))));
            assert_eq!(inbox.try_recv().unwrap().turn, 2);
            if switch_project {
                a.tab().chat.cwd = std::env::current_dir().unwrap();
                a.enable_verify("cargo test");
            } else {
                let _ = a.verify_act(Act::VerifyToggle(false));
            }
            finish(a.tabs.last_mut().unwrap(), Ok(()));
            let _ = a.suite_follows();
            assert!(a.extra.suite.verify.active.is_none());
            assert!(!a.extra.suite.pipeline.running);
            assert!(a.extra.suite.pipeline.steps[0].failed);
            assert_eq!(a.tabs.len(), 2);
        }
    }

    #[test]
    fn an_unrelated_project_cannot_run_a_saved_verification_command() {
        let mut a = app();
        a.enable_verify("cargo check");
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        let _ = a.verify_act(Act::VerifyRunNow);
        assert!(a.extra.suite.verify.active.is_none());
        let _ = a.verify_act(Act::VerifyToggle(true));
        assert!(a.extra.suite.verify.command.is_empty());
    }

    #[test]
    fn verification_queue_is_per_turn_and_failures_cannot_be_skipped() {
        let mut a = app();
        a.enable_verify("cargo check");
        pipeline(&mut a);
        let project = a.automation_project(a.current());
        let (second, _) = a
            .start_run(project, Connection::Claude, "İkinci".into())
            .unwrap();
        finish(a.tabs.last_mut().unwrap(), Ok(()));
        finish(&mut a.tabs[1], Ok(()));
        let _ = a.suite_follows();
        assert_eq!(a.extra.suite.verify.queue.len(), 1);
        let _ = a.suite_act(Act::VerifyDone(1, Err("Çalışmadı".into())));
        let _ = a.suite_follows();
        assert!(!a.extra.suite.pipeline.running);
        assert_eq!(a.extra.suite.verify.active.as_ref(), Some(&second));
    }

    #[test]
    fn sprint_stays_in_its_project_and_stops_on_failed_turn() {
        let mut a = app();
        let target = a.automation_project(a.current());
        planned(&mut a, &[(11, "Başla"), (12, "Son")]);
        let _ = a.advance_sprint(target.clone(), Connection::Claude);
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        finish(a.tabs.last_mut().unwrap(), Ok(()));
        let _ = a.suite_follows();
        let t = a.tabs.last_mut().unwrap();
        assert_eq!(t.chat.cwd, std::env::temp_dir());
        assert_eq!(t.chat.connection, Connection::Claude);
        finish(t, Err("Hata".into()));
        let _ = a.suite_follows();
        assert!(!a.extra.suite.sprint.running);
        assert!(a.extra.suite.sprint.report[0].1);
        assert!(!a.extra.suite.sprint.report[1].1);
    }

    #[test]
    fn a_turn_that_was_stopped_by_hand_is_no_error_for_telegram_and_the_hooks() {
        let mut a = app();
        let t = a.tab();
        let end = |t: &mut Tab, stopped: bool, result| {
            t.turn += 1;
            t.begin_attempt("iş".into(), None);
            t.cancelled = stopped;
            finish(t, result);
            turn_news(t)
        };
        assert_eq!(end(t, false, Ok(())), Some(true));
        assert_eq!(end(t, false, Err("Hata".into())), Some(false));
        assert_eq!(end(t, true, Ok(())), None);
        assert_eq!(end(t, true, Err("Durduruldu".into())), None);
    }

    /// Work of the open project that waits on the board.
    pub(super) fn planned(a: &mut App, all: &[(u64, &str)]) {
        let dir = a.home_of(&a.current().chat.cwd).to_owned();
        let entry = |(id, text): &(u64, &str)| json!({"id":id,"text":text,"state":0,"space":"","dir":dir,"key":"old"});
        a.extra.board.all = all.iter().map(entry).collect();
        a.extra.suite.sprint.queue = a.board_todo_items();
        a.extra.suite.sprint.running = true;
    }

    #[test]
    fn the_board_opens_the_chat_in_which_the_sprint_does_a_job() {
        let mut a = app();
        planned(&mut a, &[(11, "Başla")]);
        let target = a.automation_project(a.current());
        let task = a.advance_sprint(target, Connection::Codex);
        for msg in crate::testing::answers(task) {
            if matches!(msg, Msg::Extra(_)) {
                let _ = a.update(msg);
            }
        }
        let new = a.tabs.last().unwrap().id;
        assert_ne!(a.current().id, new);
        assert_eq!(a.extra.board.all[0]["state"], 1);
        assert_eq!(
            a.extra.board.all[0]["key"], "",
            "the chat of an earlier try"
        );
        let _ = a.board_act(crate::board::Act::Go(11));
        assert_eq!(a.current().id, new);
    }

    #[test]
    fn the_sprint_leaves_out_what_no_longer_waits_on_the_board() {
        let mut a = app();
        planned(
            &mut a,
            &[(11, "Bir"), (12, "Silinen"), (13, "Biten"), (14, "Son")],
        );
        let target = a.automation_project(a.current());
        let _ = a.advance_sprint(target, Connection::Codex);
        a.extra.board.all.remove(1);
        a.extra.board.all[1]["state"] = json!(2);
        finish(a.tabs.last_mut().unwrap(), Ok(()));
        let _ = a.suite_follows();
        let begun: Vec<_> = a.tabs[1..].iter().map(|t| t.docs[0].raw.clone()).collect();
        assert_eq!(begun, ["Bir", "Son"]);
    }

    #[test]
    fn prune_keeps_the_whole_selected_text_in_an_unsent_draft() {
        let mut a = app();
        let body = "ş".repeat(1600);
        a.tab().add_doc(Doc::new(true, "Atla".into()));
        a.tab().add_doc(Doc::new(false, body.clone()));
        let _ = a.suite_act(Act::Open(DialogKind::Prune));
        let original = a.current().id;
        let _ = a.suite_act(Act::PruneToggle(original, a.current().docs[0].key));
        let _ = a.suite_act(Act::PruneFork);
        assert_ne!(a.current().id, original);
        assert_eq!(a.current().turn, 0);
        assert!(!a.current().draft.text().contains("Atla"));
        assert!(a.current().draft.text().contains(&body));
        assert!(a.tabs[0].docs[0].raw.contains("Atla"));
    }

    #[test]
    fn a_late_decision_result_cannot_replace_another_projects_log() {
        let mut a = app();
        let origin = a.automation_project(a.current());
        let mut log = DecisionLog::default();
        assert!(log.add("Sadece birinci proje", false));
        a.tab().chat.cwd = std::env::current_dir().unwrap();
        let _ = a.suite_act(Act::DecLoaded(origin, Ok(log)));
        assert!(a.extra.suite.decisions.items.is_empty());
    }
}
