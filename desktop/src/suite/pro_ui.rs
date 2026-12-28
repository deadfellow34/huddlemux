//! Pro suite modals (all zero-hidden-token, local + SSH parity, clean Dialog layouts):
//! #1 Council, #3 Smart Quota Failover, #4 Live Log Watcher, #5 Single-Hunk Revert,
//! #6 Secret/PII Guard, #9 Symbol Picker & #18 Web Docs Cache, #10 SSH File Browser,
//! #11 Multi-SSH Fleet, #12 Docker/Services, #16 Read-Only DB Inspector,
//! #17 Surgical Context Pruning, #19 Tags & Workspaces, #23 TTS, #25 Encrypted Backup.
use super::{Act, place::Wrote};
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    extra,
    kit::{Look, field, lamp, notice, press, press_small, segmented, switch},
    theme::{Ink, mono, surface, weight},
    toast::Toast,
    view::{El, cut, glyph, short_name, small},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    git::leaks::{self, Staged},
    ops::{DiffHunk, FsEntry, Services},
    secrets::Finding,
    symbols::SymbolHit,
    workspace_meta::{self, CustomPipeline, CustomStep, TagStore},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, row, space},
};
use serde_json::json;
use std::collections::HashSet;

pub(super) struct CouncilMember {
    pub agent: Connection,
    pub run: Result<super::automation::Run, String>,
}

/// How the scan of the staged changes went. Nothing is called clean that was not read.
#[derive(Debug, Default, PartialEq)]
pub(super) enum StagedScan {
    #[default]
    Idle,
    Runs(u64),
    Seen(Staged),
    Failed(String),
}

#[derive(Default)]
pub(super) enum SymbolStatus {
    #[default]
    Idle,
    Searching,
    Complete,
    /// Not all of the project was searched.
    Part,
    Failed(String),
}

#[derive(Default)]
pub struct ProState {
    // #1 Council (3-agent + referee)
    pub council_prompt: String,
    pub(super) council_tabs: Vec<CouncilMember>,
    pub(super) council_id: u64,
    pub(super) council_project: Option<super::automation::Project>,
    pub(super) council_summary: Option<super::automation::Run>,
    pub council_goal: String,
    pub council_referee: Option<Connection>,
    // #2 Custom Pipeline Builder
    pub pipe_tab: u8, // 0 = presets, 1 = custom builder, 2 = council
    pub custom_pipes: Vec<CustomPipeline>,
    pub custom_loaded: bool,
    pub new_pipe_name: String,
    pub new_step_role: String,
    pub new_step_conn: u8, // 0=Claude, 1=Codex, 2=Antigravity
    pub new_step_instr: String,
    pub draft_steps: Vec<CustomStep>,
    // #4 Log Watcher
    pub log_source: String,
    pub log_output: String,
    pub log_busy: bool,
    /// The log was looked through and has no errors.
    pub log_clean: bool,
    // #5 Single-Hunk Revert
    pub hunks: Vec<DiffHunk>,
    pub hunks_busy: bool,
    hunk_id: u64,
    hunk_project: String,
    hunk_tree: String,
    // #6 Secret Guard
    pub secret_findings: Vec<Finding>,
    pub(super) staged: StagedScan,
    pub(super) pending_send: Option<super::Submission>,
    pub(super) approved: Option<super::Submission>,
    // #9 Symbols & #18 Web Docs
    pub ctx_tab: u8, // 0 = symbols, 1 = web url
    pub sym_query: String,
    pub sym_hits: Vec<SymbolHit>,
    pub(super) sym_status: SymbolStatus,
    pub web_url: String,
    pub web_preview: String,
    pub web_busy: bool,
    // #10 SSH / Local File Browser
    pub fs_subdir: String,
    pub fs_shown: usize,
    pub fs_entries: Vec<FsEntry>,
    pub fs_open_path: String,
    pub fs_content: String,
    pub fs_write_path: String,
    pub fs_write_body: String,
    /// The file that is there already, and what it holds.
    pub fs_over: Option<(String, String)>,
    pub fs_busy: bool,
    // #11 Fleet
    pub fleet_cmd: String,
    pub fleet_out: String,
    pub fleet_busy: bool,
    // #12 Services / Docker
    pub services: Services,
    pub service_log: String,
    /// The project of the last log, query, command and services.
    shown_of: Option<super::automation::Project>,
    /// Where these services run.
    services_of: Option<super::automation::Project>,
    pub services_busy: bool,
    // #16 Read-Only DB Inspector
    pub db_target: String,
    pub db_sql: String,
    pub db_output: String,
    pub db_busy: bool,
    // #17 Surgical Context Pruner
    pub prune_drop: HashSet<(u64, u64)>,
    // #19 Tags & Workspaces
    pub tags: TagStore,
    pub tags_loaded: bool,
    pub tag_input: String,
    pub tag_filter: String,
    // #23 TTS
    pub speaking: bool,
    // #25 Encrypted Backup
    pub backup_pass: String,
    pub backup_path: String,
    pub backup_busy: bool,
    pub backup_missing: Vec<&'static str>,
    pub backup_preview: Option<workspace_meta::RestorePlan>,
    pub backup_revision: u64,
}

fn conn_from_idx(i: u8) -> Connection {
    match i {
        1 => Connection::Codex,
        2 => Connection::LocalAcp(Profile::Antigravity),
        _ => Connection::Claude,
    }
}

fn conn_from_bin(bin: &str) -> Connection {
    match bin {
        "codex" => Connection::Codex,
        "agy" | "antigravity" => Connection::LocalAcp(Profile::Antigravity),
        _ => Connection::Claude,
    }
}

impl ProState {
    fn commit_custom(
        &mut self,
        delete: Option<usize>,
        save: impl FnOnce(&[CustomPipeline]) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.custom_pipes.clone();
        if let Some(i) = delete {
            if i >= next.len() {
                return Ok(());
            }
            next.remove(i);
        } else {
            if self.draft_steps.len() > super::automation::MAX_ROWS {
                return Err(STEP_LIMIT.into());
            }
            let name = self.new_pipe_name.trim().to_owned();
            if name.is_empty() || self.draft_steps.is_empty() {
                return Err("Zincir adı ve en az 1 adım ekle.".into());
            }
            next.retain(|p| !p.name.eq_ignore_ascii_case(&name));
            next.push(CustomPipeline {
                name,
                steps: self.draft_steps.clone(),
            });
        }
        save(&next)?;
        self.custom_pipes = next;
        if delete.is_none() {
            self.draft_steps.clear();
            self.new_pipe_name.clear();
        }
        Ok(())
    }
}

const STEP_LIMIT: &str = "Bir zincirde en fazla 32 adım olabilir.";
#[test]
fn failed_custom_writes_preserve_draft_and_previous_record() {
    let mut pro = ProState::default();
    let step = CustomStep {
        role: "test".into(),
        assistant: "codex".into(),
        instruction: "run".into(),
    };
    pro.new_pipe_name = "test".into();
    pro.draft_steps = vec![step; 9];
    pro.custom_pipes.push(CustomPipeline {
        name: "test".into(),
        steps: vec![],
    });
    for action in [None, Some(0)] {
        assert!(pro.commit_custom(action, |_| Err("denied".into())).is_err());
        assert_eq!(pro.new_pipe_name, "test");
        assert_eq!(pro.draft_steps.len(), 9);
        assert!(pro.custom_pipes[0].steps.is_empty());
    }
    pro.commit_custom(None, |_| Ok(())).unwrap();
    assert_eq!(pro.custom_pipes[0].steps.len(), 9);
    assert!(pro.draft_steps.is_empty());
    pro.draft_steps = vec![pro.custom_pipes[0].steps[0].clone(); super::automation::MAX_ROWS + 1];
    assert_eq!(
        pro.commit_custom(None, |_| panic!("must not save"))
            .unwrap_err(),
        STEP_LIMIT
    );
}

impl ProState {
    /// It is read aloud. Nobody tells when the voice has come to its end.
    pub(crate) fn speaks(&self) -> bool {
        self.speaking && (cfg!(test) || workspace_meta::is_speaking())
    }
    /// An answer that is not shown any more. The next question may be asked.
    pub(super) fn dropped(&mut self, answer: &Act) {
        match answer {
            Act::LogLoaded(_) => self.log_busy = false,
            Act::WebLoaded(_) => self.web_busy = false,
            Act::FleetDone(_) => self.fleet_busy = false,
            Act::DbDone(_) => self.db_busy = false,
            Act::ServicesLoaded(_) => self.services_busy = false,
            _ => {}
        }
    }
    /// What stands in these windows belongs to one project and goes with it.
    pub(super) fn opens_in(&mut self, project: super::automation::Project) {
        if self.shown_of.as_ref() == Some(&project) {
            return;
        }
        self.shown_of = Some(project);
        self.services = Services::default();
        self.log_clean = false;
        for text in [
            &mut self.log_output,
            &mut self.db_output,
            &mut self.fleet_out,
            &mut self.service_log,
        ] {
            text.clear()
        }
    }
}

const FS_PAGE: usize = 40;

impl App {
    pub(super) fn council_busy(&self) -> bool {
        let pro = &self.extra.suite.pro;
        pro.council_tabs
            .iter()
            .filter_map(|m| m.run.as_ref().ok())
            .chain(&pro.council_summary)
            .any(|run| self.run_result(run).is_none())
    }

    pub(super) fn council_result(&self, member: &CouncilMember) -> Option<Result<String, String>> {
        match &member.run {
            Err(e) => Some(Err(e.clone())),
            Ok(run) => match self.run_result(run) {
                Some(Ok(answer)) if answer.trim().is_empty() => Some(Err("Yanıt eksik.".into())),
                other => other,
            },
        }
    }

    fn hunk_project(&self) -> String {
        json!([
            self.current().id,
            self.profile_key(),
            self.ssh_link().map(|l| &l.root)
        ])
        .to_string()
    }

    pub(super) fn pro_act(&mut self, act: Act) -> Task<Msg> {
        let is_password = matches!(&act, Act::BackupPass(_));
        let here = self.answers_here();
        match act {
            // #1 Council + #2 Custom Pipeline Builder
            Act::PipeTab(t) => {
                self.extra.suite.pro.pipe_tab = t.min(2);
                if t == 1 && !self.extra.suite.pro.custom_loaded {
                    self.extra.suite.pro.custom_pipes = workspace_meta::load_pipelines();
                    self.extra.suite.pro.custom_loaded = true;
                }
            }
            Act::CustomName(s) => self.extra.suite.pro.new_pipe_name = s,
            Act::CustomRole(s) => self.extra.suite.pro.new_step_role = s,
            Act::CustomConn(i) => self.extra.suite.pro.new_step_conn = i.min(2),
            Act::CustomInstr(s) => self.extra.suite.pro.new_step_instr = s,
            Act::CustomAddStep => {
                if self.extra.suite.pro.draft_steps.len() >= super::automation::MAX_ROWS {
                    return self.toast(Toast::error(STEP_LIMIT));
                }
                let role = self.extra.suite.pro.new_step_role.trim().to_owned();
                let instr = self.extra.suite.pro.new_step_instr.trim().to_owned();
                if role.is_empty() || instr.is_empty() {
                    return self.toast(Toast::error("Adım rolü ve talimatı yaz."));
                }
                let assistant = conn_from_idx(self.extra.suite.pro.new_step_conn)
                    .provider()
                    .bin()
                    .to_owned();
                self.extra.suite.pro.draft_steps.push(CustomStep {
                    role,
                    assistant,
                    instruction: instr,
                });
                self.extra.suite.pro.new_step_role.clear();
                self.extra.suite.pro.new_step_instr.clear();
            }
            Act::CustomSave | Act::CustomDelete(_) => {
                let delete = if let Act::CustomDelete(i) = act {
                    Some(i)
                } else {
                    None
                };
                match self
                    .extra
                    .suite
                    .pro
                    .commit_custom(delete, workspace_meta::save_pipelines)
                {
                    Err(e) => return self.toast(Toast::error(e)),
                    Ok(()) if delete.is_none() => {
                        return self.toast(Toast::new("Özel zincir kaydedildi."));
                    }
                    Ok(()) => {}
                }
            }
            Act::CustomRun(idx) if !self.extra.suite.pipeline.running => {
                let Some(pipe) = self.extra.suite.pro.custom_pipes.get(idx).cloned() else {
                    return Task::none();
                };
                if pipe.steps.len() > super::automation::MAX_ROWS {
                    return self.toast(Toast::error(STEP_LIMIT));
                }
                let goal = self.extra.suite.pipeline.prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Önce hedef görev yaz."));
                }
                let steps = pipe
                    .steps
                    .into_iter()
                    .map(|s| super::automation::PipeStep {
                        role: s.role,
                        conn: conn_from_bin(&s.assistant),
                        instruction: s.instruction,
                        tab: None,
                        done: false,
                        failed: false,
                    })
                    .collect();
                self.extra.suite.pipeline.steps = steps;
                self.extra.suite.pipeline.preset = None;
                self.extra.suite.pro.pipe_tab = 0;
                return self.launch_pipeline_step(0, goal, self.automation_project(self.current()));
            }
            Act::CouncilPrompt(s) => self.extra.suite.pro.council_prompt = s,
            Act::CouncilStart if !self.council_busy() => {
                let goal = self.extra.suite.pro.council_prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Konsey için bir soru veya görev yaz."));
                }
                let target = self.automation_project(self.current());
                let pro = &mut self.extra.suite.pro;
                pro.council_id += 1;
                pro.council_goal = goal.clone();
                pro.council_project = Some(target.clone());
                pro.council_tabs.clear();
                pro.council_summary = None;
                let mut tasks = Vec::new();
                for agent in [
                    Connection::Claude,
                    Connection::Codex,
                    Connection::LocalAcp(Profile::Antigravity),
                ] {
                    let run =
                        self.start_run(target.clone(), agent, goal.clone())
                            .map(|(run, task)| {
                                tasks.push(task);
                                run
                            });
                    self.extra
                        .suite
                        .pro
                        .council_tabs
                        .push(CouncilMember { agent, run });
                }
                if tasks.is_empty() {
                    return self.toast(Toast::error("Konsey başlatılamadı."));
                }
                tasks.push(self.toast(Toast::new("Ajan Konseyi başladı.")));
                return Task::batch(tasks);
            }
            Act::CouncilStop(id) if id == self.extra.suite.pro.council_id => {
                let pro = &self.extra.suite.pro;
                let runs = pro
                    .council_tabs
                    .iter()
                    .filter_map(|m| m.run.as_ref().ok())
                    .chain(&pro.council_summary)
                    .cloned()
                    .collect::<Vec<_>>();
                return Task::batch(runs.iter().map(|run| self.cancel_run(run)));
            }
            Act::CouncilRetry(id, index) if id == self.extra.suite.pro.council_id => {
                let pro = &self.extra.suite.pro;
                let Some(member) = pro.council_tabs.get(index) else {
                    return Task::none();
                };
                if !matches!(self.council_result(member), Some(Err(_))) || self.council_busy() {
                    return Task::none();
                }
                let Some(project) = pro.council_project.clone() else {
                    return Task::none();
                };
                let result = self.start_run(project, member.agent, pro.council_goal.clone());
                let member = &mut self.extra.suite.pro.council_tabs[index];
                match result {
                    Ok((run, task)) => {
                        member.run = Ok(run);
                        return task;
                    }
                    Err(e) => member.run = Err(e),
                }
            }
            Act::CouncilSynthesize(id, partial)
                if id == self.extra.suite.pro.council_id && !self.council_busy() =>
            {
                let pro = &self.extra.suite.pro;
                let Some(target) = pro.council_project.clone() else {
                    return Task::none();
                };
                let mut report = format!(
                    "Aşağıdaki görev için bağımsız yanıtları karşılaştır. Kaynakları ve eksik görüşleri belirt. Eksik görüşleri varsayma.\n\nGörev: {}\n",
                    pro.council_goal
                );
                let mut ready = 0;
                // All of them have to fit into one message, with their headings.
                let left = crate::composer::MOST.saturating_sub(report.len() + 1024);
                let share = left / pro.council_tabs.len().max(1);
                for member in &pro.council_tabs {
                    report.push_str(&format!("\n### {}\n", short_name(member.agent)));
                    match self.council_result(member) {
                        Some(Ok(ans)) => {
                            ready += 1;
                            report.push_str(&crate::compare::within(&ans, share));
                        }
                        Some(Err(_)) if partial => report.push_str("Yanıt eksik."),
                        _ => {
                            return self
                                .toast(Toast::error("Konsey yanıtları henüz tamamlanmadı."));
                        }
                    }
                }
                if ready == 0 {
                    return self.toast(Toast::error("Henüz tamamlanmış konsey yanıtı yok."));
                }
                let referee = pro.council_referee.unwrap_or(Connection::Claude);
                match self.start_run(target, referee, report) {
                    Ok((run, task)) => {
                        self.extra.card = None;
                        let tab = run.tab;
                        self.extra.suite.pro.council_summary = Some(run);
                        return Task::batch([task, self.update(Msg::Focus(tab))]);
                    }
                    Err(e) => return self.toast(Toast::error(e)),
                }
            }
            Act::FailoverNow => {
                return match self.stand_in() {
                    Some(next) => self.continue_with(next),
                    None => self.update(Msg::Menu(crate::app::Menu::Model)),
                };
            }

            // #4 Live Log / Crash Watcher
            Act::LogSource(s) => {
                self.extra.suite.pro.log_source = s;
                self.extra.suite.pro.log_clean = false;
            }
            Act::LogScan => {
                let src = self.extra.suite.pro.log_source.trim().to_owned();
                if src.is_empty() {
                    return self.toast(Toast::error(
                        "Log dosyası yolu veya `docker:<konteyner>` yaz.",
                    ));
                }
                self.extra.suite.pro.log_busy = true;
                self.extra.suite.pro.log_clean = false;
                let s2 = src.clone();
                return self.suite_bridge_v21(
                    json!({"op":"logwatch","source":src}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::scan_log_errors(&dir, &s2),
                    move |res| here(Act::LogLoaded(res)),
                );
            }
            Act::LogLoaded(Ok(out)) => {
                self.extra.suite.pro.log_busy = false;
                self.extra.suite.pro.log_clean = out.is_empty();
                self.extra.suite.pro.log_output = out;
            }
            Act::LogLoaded(Err(e)) => {
                self.extra.suite.pro.log_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::LogSendToChat => {
                let out = self.extra.suite.pro.log_output.trim().to_owned();
                if out.is_empty() {
                    return Task::none();
                }
                let note = format!(
                    "Log dosyasındaki şu hatayı analiz edip kök nedenini bul ve düzelt:\n```\n{out}\n```"
                );
                self.inject_into_draft(note);
                self.extra.card = None;
                return crate::app::focus();
            }

            // #5 Single-Hunk Revert
            Act::HunksRefresh | Act::HunkRevert(..) => {
                let project = self.hunk_project();
                let writable = self.may_work();
                let p = &mut self.extra.suite.pro;
                let change = if let Act::HunkRevert(id, idx) = act {
                    if !writable || p.hunks_busy || id != p.hunk_id || project != p.hunk_project {
                        return Task::none();
                    }
                    let Some(h) = p.hunks.get(idx) else {
                        return Task::none();
                    };
                    Some((p.hunk_tree.clone(), h.patch.clone()))
                } else {
                    None
                };
                let reverting = change.is_some();
                self.serial += 1;
                let id = self.serial;
                p.hunk_id = id;
                p.hunk_project = project;
                p.hunks_busy = true;
                p.hunks.clear();
                let req = match &change {
                    Some((tree, patch)) => {
                        json!({"op":"hunk","action":"revert","tree":tree,"patch":patch})
                    }
                    None => json!({"op":"hunk","action":"list"}),
                };
                return self.suite_bridge_v21(
                    req,
                    |v| {
                        let tree = v["tree"]
                            .as_str()
                            .ok_or("Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle")?;
                        let raw = v.to_string();
                        let data =
                            huddlemux_core::json::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                        Ok((tree.to_owned(), huddlemux_core::ops::decode_hunks(&data)))
                    },
                    move |dir| {
                        use huddlemux_core::ops::{hunk_tree, list_hunks, revert_hunk};
                        let tree = hunk_tree(&dir)?;
                        let root = std::path::Path::new(&tree);
                        if let Some((expected, patch)) = change {
                            if tree != expected {
                                return Err("Dosya değişti. Blokları yenile.".into());
                            }
                            revert_hunk(root, &patch)?;
                        }
                        Ok((tree.clone(), list_hunks(root)?))
                    },
                    move |res| Act::HunksLoaded(id, reverting, res).into(),
                );
            }
            Act::HunksLoaded(id, reverted, result) => {
                let project = self.hunk_project();
                let p = &mut self.extra.suite.pro;
                if id != p.hunk_id || !p.hunks_busy || project != p.hunk_project {
                    return Task::none();
                }
                p.hunks_busy = false;
                match result {
                    Ok((tree, list)) => {
                        p.hunk_tree = tree;
                        p.hunks = list;
                        if reverted {
                            return self.toast(Toast::new("Seçili değişiklik bloğu geri alındı."));
                        }
                    }
                    Err(e) => return self.toast(Toast::error(e)),
                }
            }

            // #6 Secret / PII Guard
            Act::SecretRedactAndSend => return self.confirm_secret(true),
            Act::SecretSendAnyway => return self.confirm_secret(false),
            Act::SecretScanStaged => {
                let pro = &mut self.extra.suite.pro;
                pro.pending_send = None;
                pro.secret_findings.clear();
                let old = |l: &crate::ssh::Link| !l.knows(leaks::FEATURE);
                if self.current().ssh.is_some() && self.ssh_link().is_some_and(old) {
                    let why =
                        "Uzak bilgisayardaki Huddlemux bu taramayı bilmiyor. Önce orayı güncelle.";
                    self.extra.suite.pro.staged = StagedScan::Failed(why.into());
                    return Task::none();
                }
                let request = self.panel_request();
                let key = request.key;
                self.extra.suite.staged_request = Some(request);
                self.extra.suite.pro.staged = StagedScan::Runs(key);
                return self.suite_bridge(
                    json!({"op":"staged-secrets"}),
                    |v| {
                        let raw = v.to_string();
                        let v = huddlemux_core::json::parse(raw.as_bytes());
                        Staged::decode(&v.unwrap_or(huddlemux_core::json::Value::Null))
                    },
                    |dir| leaks::staged(&dir),
                    move |seen| Act::SecretStaged(key, seen).into(),
                );
            }
            Act::SecretStaged(key, seen) => {
                let here = self.panel_key(&self.extra.suite.staged_request) == Some(key);
                let pro = &mut self.extra.suite.pro;
                if here && pro.staged == StagedScan::Runs(key) {
                    pro.staged = seen.map_or_else(StagedScan::Failed, StagedScan::Seen)
                }
            }

            // #9 Semantic Symbols & #18 Web Docs
            Act::SymLoaded(key, _) | Act::SymInject(key, ..) | Act::SymExtracted(key, _)
                if self.panel_key(&self.extra.suite.sym_request) != Some(key)
                    || !matches!(
                        self.extra.card,
                        Some(extra::Card::Suite(super::DialogKind::Context))
                    )
                    || self.extra.suite.pro.ctx_tab != 0 =>
            {
                return Task::none();
            }
            Act::CtxTab(t) => {
                self.extra.suite.pro.ctx_tab = t.min(2);
                if t == 0 {
                    return self.pro_act(Act::SymSearch);
                }
            }
            Act::SymQuery(s) => {
                let suite = &mut self.extra.suite;
                suite.sym_request = None;
                suite.pro.sym_query = s;
                suite.pro.sym_hits.clear();
                suite.pro.sym_status = SymbolStatus::Idle;
            }
            Act::SymSearch => {
                let request = self.panel_request();
                let key = request.key;
                self.extra.suite.sym_request = Some(request);
                self.extra.suite.pro.sym_status = SymbolStatus::Searching;
                self.extra.suite.pro.sym_hits.clear();
                let q = self.extra.suite.pro.sym_query.trim().to_owned();
                let q2 = q.clone();
                return self.suite_bridge_v21(
                    json!({"op":"symbols","action":"search","query":q}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::symbols::decode_symbols(&p))
                    },
                    move |dir| Ok(huddlemux_core::symbols::search_symbols(&dir, &q2, 40)),
                    move |res| Act::SymLoaded(key, res).into(),
                );
            }
            Act::SymLoaded(_, Ok(found)) => {
                self.extra.suite.pro.sym_hits = found.hits;
                self.extra.suite.pro.sym_status = match found.cut {
                    true => SymbolStatus::Part,
                    false => SymbolStatus::Complete,
                };
            }
            Act::SymLoaded(_, Err(e)) => self.extra.suite.pro.sym_status = SymbolStatus::Failed(e),
            Act::SymInject(key, path, line) => {
                let p2 = path.clone();
                return self.suite_bridge_v21(
                    json!({"op":"symbols","action":"extract","path":path,"line":line}),
                    |v| Ok(v["body"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::symbols::extract_symbol(&dir, &p2, line),
                    move |res| Act::SymExtracted(key, res).into(),
                );
            }
            Act::SymExtracted(_, Ok(body)) => {
                self.inject_into_draft(body);
                self.extra.card = None;
                return Task::batch([
                    crate::app::focus(),
                    self.toast(Toast::new("Sembol gövdesi mesaja eklendi.")),
                ]);
            }
            Act::SymExtracted(_, Err(e)) => return self.toast(Toast::error(e)),
            Act::WebUrl(s) => self.extra.suite.pro.web_url = s,
            Act::WebFetch => {
                let url = self.extra.suite.pro.web_url.trim().to_owned();
                if url.is_empty() {
                    return self.toast(Toast::error("Önce bir https:// adresi yaz."));
                }
                self.extra.suite.pro.web_busy = true;
                let u2 = url.clone();
                return self.suite_bridge_v21(
                    json!({"op":"web","url":url}),
                    |v| Ok(v["doc"].as_str().unwrap_or_default().to_owned()),
                    move |_| huddlemux_core::symbols::fetch_web_doc(&u2),
                    move |res| here(Act::WebLoaded(res)),
                );
            }
            Act::WebLoaded(Ok(doc)) => {
                self.extra.suite.pro.web_busy = false;
                self.extra.suite.pro.web_preview = doc;
            }
            Act::WebLoaded(Err(e)) => {
                self.extra.suite.pro.web_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::WebInject => {
                let doc = self.extra.suite.pro.web_preview.trim().to_owned();
                if doc.is_empty() {
                    return Task::none();
                }
                self.inject_into_draft(doc);
                self.extra.card = None;
                return crate::app::focus();
            }

            // #10 SSH / Local File Browser
            Act::FsReadDone(key, ..) | Act::FsListed(key, _) | Act::FsInject(key)
                if self.panel_key(&self.extra.suite.fs_request) != Some(key)
                    || !matches!(
                        self.extra.card,
                        Some(extra::Card::Suite(super::DialogKind::Files))
                    ) =>
            {
                return Task::none();
            }
            Act::FsList(sub) => {
                self.extra.suite.pro.fs_entries.clear();
                let request = self.panel_request();
                let key = request.key;
                self.extra.suite.fs_request = Some(request);
                self.extra.suite.pro.fs_open_path.clear();
                self.extra.suite.pro.fs_content.clear();
                self.extra.suite.pro.fs_subdir = sub.clone();
                self.extra.suite.pro.fs_busy = true;
                let s2 = sub.clone();
                return self.suite_bridge_v21(
                    json!({"op":"fs","action":"list","subdir":sub}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_fs(&p))
                    },
                    move |dir| huddlemux_core::ops::fs_list(&dir, &s2),
                    move |res| Act::FsListed(key, res).into(),
                );
            }
            Act::FsMore => self.extra.suite.pro.fs_shown += FS_PAGE,
            Act::FsListed(_, Ok(list)) => {
                self.extra.suite.pro.fs_busy = false;
                self.extra.suite.pro.fs_shown = FS_PAGE;
                self.extra.suite.pro.fs_entries = list;
            }
            Act::FsListed(_, Err(e)) => {
                self.extra.suite.pro.fs_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::FsRead(path) => {
                let request = self.panel_request();
                let key = request.key;
                self.extra.suite.fs_request = Some(request);
                self.extra.suite.pro.fs_open_path.clear();
                self.extra.suite.pro.fs_content.clear();
                self.extra.suite.pro.fs_busy = true;
                let p2 = path.clone();
                return self.suite_bridge_v21(
                    json!({"op":"fs","action":"read","path":path}),
                    |v| Ok(v["content"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::fs_read(&dir, &p2),
                    move |res| Act::FsReadDone(key, path.clone(), res).into(),
                );
            }
            Act::FsReadDone(_, path, Ok(text)) => {
                self.extra.suite.pro.fs_open_path = path;
                self.extra.suite.pro.fs_busy = false;
                self.extra.suite.pro.fs_content = text;
            }
            Act::FsReadDone(_, _, Err(e)) => {
                self.extra.suite.pro.fs_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::FsWritePath(s) => {
                self.extra.suite.pro.fs_over = None;
                self.extra.suite.pro.fs_write_path = s
            }
            Act::FsWriteBody(s) => self.extra.suite.pro.fs_write_body = s,
            Act::FsWrite => {
                let path = self.extra.suite.pro.fs_write_path.trim().to_owned();
                let body = self.extra.suite.pro.fs_write_body.clone();
                if path.is_empty() {
                    return self.toast(Toast::error("Hedef dosya yolu yaz."));
                }
                let place = match self.write_place() {
                    Ok(place) => place,
                    Err(why) => return self.toast(Toast::error(why)),
                };
                let over = self.extra.suite.pro.fs_over.take();
                let seen = over.filter(|(at, _)| *at == path).map(|(_, old)| old);
                let at = path.clone();
                return crate::app::blocking(
                    move || place.write(&path, seen.as_deref(), &body),
                    move |res| Act::FsWritten(at.clone(), res).into(),
                );
            }
            Act::FsWritten(at, Ok(Wrote::Asks(old))) => {
                if self.extra.suite.pro.fs_write_path.trim() == at {
                    self.extra.suite.pro.fs_over = Some((at, old))
                }
            }
            Act::FsWritten(_, Ok(Wrote::Done)) => {
                let sub = self.extra.suite.pro.fs_subdir.clone();
                self.extra.suite.pro.fs_write_path.clear();
                self.extra.suite.pro.fs_write_body.clear();
                return Task::batch([
                    self.toast(Toast::new("Dosya kaydedildi.")),
                    self.pro_act(Act::FsList(sub)),
                ]);
            }
            Act::FsWritten(_, Err(e)) => return self.toast(Toast::error(e)),
            Act::FsInject(_) => {
                let p = self.extra.suite.pro.fs_open_path.clone();
                let body = self.extra.suite.pro.fs_content.clone();
                if p.is_empty() || body.is_empty() {
                    return Task::none();
                }
                const MOST: usize = 6000;
                let clipped: String = body.chars().take(MOST).collect();
                let cut = clipped.len() < body.len();
                let end = if cut {
                    "… (dosyanın devamı eklenmedi)"
                } else {
                    ""
                };
                self.inject_into_draft(format!("`{p}`\n```\n{clipped}\n```{end}"));
                self.extra.card = None;
                let told = match cut {
                    true => self.toast(Toast::new("Dosyanın yalnızca ilk 6000 karakteri eklendi.")),
                    false => Task::none(),
                };
                return Task::batch([crate::app::focus(), told]);
            }

            // #11 Fleet Broadcast
            Act::FleetCmd(s) => self.extra.suite.pro.fleet_cmd = s,
            Act::FleetRun => {
                let cmd = self.extra.suite.pro.fleet_cmd.trim().to_owned();
                if cmd.is_empty() {
                    return self.toast(Toast::error("Çalıştırılacak bakım komutunu yaz."));
                }
                self.extra.suite.pro.fleet_busy = true;
                let cmd_local = cmd.clone();
                return self.suite_bridge(
                    json!({"op":"verify","command":cmd}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir| {
                        let plan = huddlemux_core::jobs::Plan::new(&dir, &format!("!{cmd_local}"))?;
                        let mut c = plan.command();
                        let o = c.output().map_err(|e| e.to_string())?;
                        let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
                        s.push_str(&String::from_utf8_lossy(&o.stderr));
                        Ok(s)
                    },
                    move |res| here(Act::FleetDone(res)),
                );
            }
            Act::FleetDone(Ok(out)) => {
                self.extra.suite.pro.fleet_busy = false;
                self.extra.suite.pro.fleet_out = out;
            }
            Act::FleetDone(Err(e)) => {
                self.extra.suite.pro.fleet_busy = false;
                return self.toast(Toast::error(e));
            }

            // #12 Docker / Services
            Act::ServicesRefresh => {
                self.extra.suite.pro.services = Services::default();
                self.extra.suite.pro.service_log.clear();
                self.extra.suite.pro.services_busy = true;
                return self.suite_bridge_v21(
                    json!({"op":"services","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_services(&p))
                    },
                    |dir| Ok(huddlemux_core::ops::list_services(&dir)),
                    move |res| here(Act::ServicesLoaded(res)),
                );
            }
            Act::ServicesLoaded(Ok(list)) => {
                let of = self.automation_project(self.current());
                self.extra.suite.pro.services_of = Some(of);
                self.extra.suite.pro.services_busy = false;
                self.extra.suite.pro.services = list;
            }
            Act::ServicesLoaded(Err(e)) => {
                self.extra.suite.pro.services_busy = false;
                return self.toast(Toast::error(e));
            }
            // The row belongs to another computer than the one that is open now.
            Act::ServiceOp(..) | Act::ServiceLogs(_)
                if self.extra.suite.pro.services_of.as_ref()
                    != Some(&self.automation_project(self.current())) =>
            {
                return self.pro_act(Act::ServicesRefresh);
            }
            Act::ServiceOp(name, op) => {
                let (n2, o2) = (name.clone(), op.clone());
                return self.suite_bridge_v21(
                    json!({"op":"services","action":op,"name":name}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_services(&p))
                    },
                    move |dir| {
                        huddlemux_core::ops::docker_action(&dir, &n2, &o2)?;
                        Ok(huddlemux_core::ops::list_services(&dir))
                    },
                    move |res| here(Act::ServicesLoaded(res)),
                );
            }
            Act::ServiceLogs(name) => {
                let n2 = name.clone();
                return self.suite_bridge_v21(
                    json!({"op":"services","action":"logs","name":name}),
                    |v| Ok(v["log"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::docker_logs(&dir, &n2),
                    move |res| here(Act::ServiceLogLoaded(res)),
                );
            }
            Act::ServiceLogLoaded(Ok(log)) => self.extra.suite.pro.service_log = log,
            Act::ServiceLogLoaded(Err(e)) => return self.toast(Toast::error(e)),
            Act::ServiceLogSend => {
                let log = self.extra.suite.pro.service_log.trim().to_owned();
                if !log.is_empty() {
                    self.inject_into_draft(format!(
                        "Şu servis logunu inceleyip hatayı bul:\n```\n{log}\n```"
                    ));
                    self.extra.card = None;
                    return crate::app::focus();
                }
            }

            // #16 Read-Only DB Inspector
            Act::DbTarget(s) => self.extra.suite.pro.db_target = s,
            Act::DbSql(s) => self.extra.suite.pro.db_sql = s,
            Act::DbSchema => {
                let t = self.extra.suite.pro.db_target.clone();
                let t2 = t.clone();
                self.extra.suite.pro.db_busy = true;
                return self.suite_bridge_v21(
                    json!({"op":"db","action":"schema","target":t}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::db_schema(&dir, &t2),
                    move |res| here(Act::DbDone(res)),
                );
            }
            Act::DbRun => {
                let t = self.extra.suite.pro.db_target.clone();
                let sql = self.extra.suite.pro.db_sql.clone();
                let (t2, s2) = (t.clone(), sql.clone());
                self.extra.suite.pro.db_busy = true;
                return self.suite_bridge_v21(
                    json!({"op":"db","action":"query","target":t,"sql":sql}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::db_query(&dir, &t2, &s2),
                    move |res| here(Act::DbDone(res)),
                );
            }
            Act::DbDone(Ok(out)) => {
                self.extra.suite.pro.db_busy = false;
                self.extra.suite.pro.db_output = out;
            }
            Act::DbDone(Err(e)) => {
                self.extra.suite.pro.db_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::DbInject => {
                let out = self.extra.suite.pro.db_output.trim().to_owned();
                if !out.is_empty() {
                    self.inject_into_draft(format!(
                        "Veritabanı şeması / sonucu:\n```sql\n{out}\n```"
                    ));
                    self.extra.card = None;
                    return crate::app::focus();
                }
            }

            // #17 Surgical Context Pruning
            Act::PruneToggle(tab, key) if tab == self.current().id => {
                let drop = &mut self.extra.suite.pro.prune_drop;
                if !drop.remove(&(tab, key)) {
                    drop.insert((tab, key));
                }
            }
            Act::PruneFork => {
                let mut kept = Vec::new();
                for d in &self.current().docs {
                    if self
                        .extra
                        .suite
                        .pro
                        .prune_drop
                        .contains(&(self.current().id, d.key))
                    {
                        continue;
                    }
                    let who = if d.user { "Kullanıcı" } else { "Asistan" };
                    let text = d.handed();
                    if !text.trim().is_empty() {
                        kept.push(format!("{who}: {text}"));
                    }
                }
                if kept.is_empty() {
                    return self.toast(Toast::error("En az 1 mesaj bırakmalısın."));
                }
                let body = format!(
                    "Budanmış sohbet bağlamı ({} mesaj seçildi). Kaldığımız yerden devam edelim:\n\n{}",
                    kept.len(),
                    kept.join("\n\n")
                );
                if body.len() > crate::composer::MOST {
                    return self.toast(Toast::error(
                        "Seçim 96 KiB sınırını aşıyor. Daha az mesaj seç.",
                    ));
                }
                let t = self.current();
                let conn = t.chat.connection;
                let target = self.automation_project(t);
                let cwd = t.chat.cwd.clone();
                self.extra.suite.pro.prune_drop.clear();
                self.extra.card = None;
                let opened = if let Some(space) = target.space {
                    let tab = self.far_chat(&space, conn);
                    self.update(Msg::Focus(tab))
                } else {
                    let chat = self.fresh_chat(conn, cwd);
                    self.new_tab(chat, "Yeni sohbet".into())
                };
                self.tab().draft = iced::widget::text_editor::Content::with_text(&body);
                return Task::batch([
                    opened,
                    self.toast(Toast::new("Taslak hazır. Göndermeden önce gözden geçir.")),
                ]);
            }

            // #19 Tags & Workspaces
            Act::TagInput(s) => self.extra.suite.pro.tag_input = s,
            Act::TagFilter(s) => self.extra.suite.pro.tag_filter = s,
            Act::TagToggle(tag) => {
                if self.chat_key(self.current()).is_none() {
                    let why = "Bu sohbet henüz etiketlenemez. Önce bir mesaj gönder.";
                    return self.toast(Toast::error(why));
                }
                self.ensure_tags_loaded();
                let key = self.current_tag_key();
                self.extra.suite.pro.tags.toggle_tag(&key, &tag);
                let _ = self.extra.suite.pro.tags.save();
            }
            Act::TagAddCustom => {
                let tag = self.extra.suite.pro.tag_input.trim().to_owned();
                if tag.is_empty() {
                    return Task::none();
                }
                self.extra.suite.pro.tag_input.clear();
                return self.pro_act(Act::TagToggle(tag));
            }

            // #23 TTS
            Act::SpeakMessage(idx) => {
                let text = self
                    .current()
                    .docs
                    .get(idx)
                    .map(|d| d.handed())
                    .unwrap_or_default();
                match workspace_meta::speak(&text) {
                    Ok(()) => {
                        self.extra.suite.pro.speaking = true;
                        return self.toast(Toast::new("Sesli okuma başladı."));
                    }
                    Err(e) => return self.toast(Toast::error(e)),
                }
            }
            Act::SpeakStop => {
                workspace_meta::stop_speaking();
                self.extra.suite.pro.speaking = false;
                return self.toast(Toast::new("Sesli okuma durduruldu."));
            }

            // #25 Encrypted Backup & Restore
            Act::BackupPass(s) | Act::BackupPath(s) => {
                let p = &mut self.extra.suite.pro;
                p.backup_preview = None;
                p.backup_revision = p.backup_revision.wrapping_add(1);
                if is_password {
                    p.backup_pass = s
                } else {
                    p.backup_path = s
                }
            }
            Act::BackupExport | Act::BackupImport if self.extra.suite.pro.backup_busy => {}
            Act::BackupExport | Act::BackupImport => {
                let path = self.backup_target_path();
                let p = &mut self.extra.suite.pro;
                let pass = p.backup_pass.clone();
                let rev = p.backup_revision;
                p.backup_busy = true;
                p.backup_missing.clear();
                if matches!(act, Act::BackupExport) {
                    p.backup_preview = None;
                    return blocking(
                        move || workspace_meta::export_bundle_report(&pass, &path),
                        |r| Act::BackupReport(r).into(),
                    );
                }
                if let Some(plan) = p.backup_preview.take() {
                    return blocking(move || plan.apply(), |r| Act::BackupDone(false, r).into());
                }
                return blocking(
                    move || workspace_meta::preview_bundle(&pass, &path),
                    move |r| Act::BackupPreview(rev, r).into(),
                );
            }
            Act::BackupPreview(rev, result) => {
                let p = &mut self.extra.suite.pro;
                p.backup_busy = false;
                if p.backup_revision == rev
                    && matches!(
                        self.extra.card,
                        Some(extra::Card::Suite(super::DialogKind::Backup))
                    )
                {
                    match result {
                        Ok(plan) => p.backup_preview = Some(plan),
                        Err(e) => return self.toast(Toast::error(e)),
                    }
                }
            }
            Act::BackupReport(result) => {
                let count = result.map(|(n, missing)| {
                    self.extra.suite.pro.backup_missing = missing;
                    n
                });
                return self.pro_act(Act::BackupDone(true, count));
            }
            Act::BackupDone(export, Ok(n)) => {
                self.extra.suite.pro.backup_pass.clear();
                self.extra.suite.pro.backup_busy = false;
                let msg = if export {
                    format!("{n} ayar dosyası şifreli yedeklendi.")
                } else {
                    format!("{n} ayar dosyası geri yüklendi. Uygulamayı yeniden aç.")
                };
                return self.toast(Toast::new(msg));
            }
            Act::BackupDone(_, Err(e)) => {
                self.extra.suite.pro.backup_busy = false;
                return self.toast(Toast::error(e));
            }
            _ => {}
        }
        Task::none()
    }

    pub(crate) fn inject_into_draft(&mut self, text: String) {
        let cur = self.current().draft.text();
        let next = if cur.trim().is_empty() {
            text
        } else {
            format!("{}\n\n{text}", cur.trim_end())
        };
        self.tab().draft = iced::widget::text_editor::Content::with_text(&next);
    }

    pub(crate) fn current_tag_key(&self) -> String {
        self.chat_key(self.current())
            .unwrap_or_else(|| format!("tab:{}", self.current().id))
    }

    pub(crate) fn ensure_tags_loaded(&mut self) {
        if !self.extra.suite.pro.tags_loaded {
            self.extra.suite.pro.tags = TagStore::load();
            self.extra.suite.pro.tags_loaded = true;
        }
    }

    pub(crate) fn current_chat_tags(&self) -> Vec<String> {
        let key = self.current_tag_key();
        self.extra
            .suite
            .pro
            .tags
            .chat_tags
            .get(&key)
            .cloned()
            .unwrap_or_default()
    }

    fn backup_target_path(&self) -> std::path::PathBuf {
        let p = self.extra.suite.pro.backup_path.trim();
        if p.is_empty() {
            workspace_meta::default_backup_path()
        } else {
            std::path::PathBuf::from(p)
        }
    }

    // --- Dialog views ---

    pub(super) fn logs_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let out: El<'_> = if p.log_clean {
            small(
                "Hata bulunamadı. Yalnızca logun son bölümü taranır.",
                c.success,
            )
        } else if p.log_output.is_empty() {
            small(
                "Henüz hata yakalanmadı. Log dosya yolu (ör. logs/app.log) veya docker:<ad> girip tara.",
                c.muted,
            )
        } else {
            container(
                crate::lang::own(p.log_output.clone())
                    .size(12.)
                    .font(mono())
                    .color(c.fg)
                    .width(Fill),
            )
            .padding(10)
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        };
        self.dialog(
            Dialog {
                sign: glyph("bug", c.fg, 18.),
                title: super::DialogKind::Logs.title().into(),
                body: column![
                    small(
                        "Yerel veya SSH proje loglarındaki / Docker loglarındaki son ERROR/PANIC bloklarını sıfır tokenla yakalar.",
                        c.muted
                    ),
                    row![
                        field("Log yolu veya docker:<konteyner>", &p.log_source)
                            .on_input(|s| Act::LogSource(s).into())
                            .on_submit(Act::LogScan.into()),
                        press("Tara", Look::Primary, (!p.log_busy).then(|| Act::LogScan.into()))
                    ]
                    .spacing(8)
                    .align_y(Center),
                    out
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Hatayı sohbete aktar",
                        Look::Primary,
                        (!p.log_output.is_empty()).then(|| Act::LogSendToChat.into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn hunks_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let current = p.hunk_project == self.hunk_project() && !p.hunks_busy;
        let rows = p
            .hunks
            .iter()
            .filter(move |_| current)
            .enumerate()
            .map(|(i, h)| {
                container(
                    column![
                        row![
                            crate::lang::own(format!("{} · {}", h.file, h.header))
                                .size(12.5)
                                .color(c.fg)
                                .font(weight(Weight::Medium))
                                .width(Fill),
                            press_small(
                                "Bu bloğu geri al",
                                Look::Danger,
                                (current && self.may_work())
                                    .then(|| Act::HunkRevert(p.hunk_id, i).into())
                            )
                        ]
                        .spacing(8)
                        .align_y(Center),
                        crate::lang::own(h.preview.clone())
                            .size(11.5)
                            .font(mono())
                            .color(c.muted)
                            .width(Fill)
                    ]
                    .spacing(6),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
        let empty = (!p.hunks_busy && p.hunks.is_empty())
            .then(|| small("Geri alınacak değişiklik bloğu yok.", c.muted));
        self.dialog(
            Dialog {
                sign: glyph("diff", c.fg, 18.),
                title: super::DialogKind::Hunks.title().into(),
                body: column![
                    small(
                        "Tüm dosyayı bozmadan yalnızca istediğin tek bir diff bloğunu geri sar (yerel ve SSH).",
                        c.muted
                    ),
                    empty,
                    Column::with_children(rows).spacing(8)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::HunksRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 740.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    /// What the scan of the next commit has read, and what it has found.
    fn staged_scan(&self, c: Ink) -> El<'_> {
        let here = self.panel_key(&self.extra.suite.staged_request).is_some();
        let seen = match &self.extra.suite.pro.staged {
            StagedScan::Failed(why) => {
                return notice("warn", c.gold, format!("Taranamadı. {why}"), c);
            }
            StagedScan::Seen(seen) if here => seen,
            StagedScan::Runs(_) if here => return small("Taranıyor…", c.muted),
            _ => {
                return small(
                    "Commit’e hazırlanan değişiklikler henüz taranmadı.",
                    c.muted,
                );
            }
        };
        let words = match (seen.leaks.len(), seen.files) {
            (0, 0) if seen.skipped == 0 => ("Commit’e hazırlanan değişiklik yok.".into(), c.muted),
            (0, files) if seen.cut || seen.skipped > 0 => (
                format!("Okunan {files} dosyada gizli bilgi bulunmadı."),
                c.muted,
            ),
            (0, files) => {
                let words = format!("{files} dosyanın eklenen satırlarında gizli bilgi bulunmadı.");
                (words, c.success)
            }
            (n, _) => (format!("{n} olası gizli bilgi bulundu."), c.red),
        };
        let skipped = (seen.skipped > 0).then(|| {
            let words = format!("{} ikili dosyanın içine bakılmadı.", seen.skipped);
            small(words, c.gold)
        });
        let cut = seen.cut.then(|| {
            let words = "Değişiklik çok büyük olduğu için tamamı taranmadı.";
            small(words, c.gold)
        });
        let rows = seen.leaks.iter().map(|l| {
            let place = crate::lang::own(format!("{}:{}", l.file, l.line)).size(12.5);
            let hint = (!l.hint.is_empty()).then(|| small(l.hint.clone(), c.muted));
            let row = row![
                lamp(c.red),
                place.color(c.fg),
                small(l.kind.clone(), c.muted),
                hint
            ];
            container(row.spacing(8).align_y(Center).wrap())
                .padding([7, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
        });
        let rows = Column::with_children(rows).spacing(6);
        column![small(words.0, words.1), skipped, cut, rows]
            .spacing(6)
            .into()
    }

    pub(super) fn secrets_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let rows = p.secret_findings.iter().map(|f| {
            container(
                row![
                    lamp(c.red),
                    small(
                        format!("Satır {} · {} ({})", f.line, f.kind, f.snippet),
                        c.fg
                    )
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([7, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let has_pending = p.pending_send.is_some();
        let redact = p.pending_send.as_ref().is_some_and(|send| {
            !matches!(
                send.route,
                super::SendRoute::Into(_) | super::SendRoute::Interrupt(Some(_))
            )
        });
        let staged = (!has_pending).then(|| self.staged_scan(c));
        self.dialog(
            Dialog {
                sign: glyph("shield", c.gold, 18.),
                title: super::DialogKind::Secrets.title().into(),
                body: column![
                    notice(
                        "warn",
                        c.gold,
                        "Gönderim veya commit öncesi API anahtarı, özel anahtar ve kişisel adres sızıntısını yerel olarak tarar (0 token).",
                        c
                    ),
                    staged,
                    Column::with_children(rows).spacing(6),
                    row![
                        super::back_to_hub(),
                        press(
                            "Commit’e hazırlananları tara",
                            Look::Outline,
                            Some(Act::SecretScanStaged.into())
                        ),
                        has_pending.then(|| press(
                            "Yine de gönder",
                            Look::Outline,
                            Some(Act::SecretSendAnyway.into())
                        )),
                    ]
                    .spacing(8)
                    .wrap()
                    .vertical_spacing(8)
                ],
                bar: row![
                    redact.then(|| press(
                        "Maskele ve gönder",
                        Look::Primary,
                        Some(Act::SecretRedactAndSend.into())
                    )),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 660.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn context_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let tabs = [
            (
                crate::lang::pick("Seçim", "Selection"),
                p.ctx_tab == 2,
                Act::CtxTab(2).into(),
            ),
            (
                crate::lang::pick("Sembol", "Symbol"),
                p.ctx_tab == 0,
                Act::CtxTab(0).into(),
            ),
            ("Web", p.ctx_tab == 1, Act::CtxTab(1).into()),
        ];
        let body: El<'_> = if p.ctx_tab == 2 {
            self.context_selection(c)
        } else if p.ctx_tab == 0 {
            let key = self
                .panel_key(&self.extra.suite.sym_request)
                .unwrap_or_default();
            let rows = p
                .sym_hits
                .iter()
                .take(if key == 0 { 0 } else { 25 })
                .map(|h| {
                    container(
                        row![
                            column![
                                crate::lang::own(format!(
                                    "{} {} ({}:{})",
                                    h.kind, h.name, h.path, h.line
                                ))
                                .size(12.5)
                                .color(c.fg)
                                .font(weight(Weight::Medium)),
                                small(cut(&h.signature, 72), c.muted)
                            ]
                            .spacing(2)
                            .width(Fill),
                            press_small(
                                "Mesaja ekle",
                                Look::Primary,
                                Some(Act::SymInject(key, h.path.clone(), h.line).into())
                            )
                        ]
                        .spacing(8)
                        .align_y(Center),
                    )
                    .padding([7, 10])
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.))
                    .into()
                });
            column![
                small(
                    "Bütün dosya yerine yalnızca ilgili fonksiyon/sınıf gövdesini ekler (daha az token harcar, yerel ve SSH).",
                    c.muted
                ),
                row![
                    field("Sembol adı ara (ör. suite_bridge, App)…", &p.sym_query)
                        .on_input(|s| Act::SymQuery(s).into())
                        .on_submit(Act::SymSearch.into()),
                    press("Ara", Look::Primary, Some(Act::SymSearch.into()))
                ]
                .spacing(8)
                .align_y(Center),
                match &p.sym_status {
                    SymbolStatus::Idle => Some(small("Aramak için Enter’a bas.", c.muted)),
                    SymbolStatus::Searching => Some(small("Semboller aranıyor…", c.muted)),
                    SymbolStatus::Part => Some(small("Proje çok büyük, bir kısmı aranamadı. Sembol adını daha tam yaz.", c.gold)),
                    SymbolStatus::Complete if p.sym_hits.is_empty() => Some(small("Eşleşen sembol bulunamadı.", c.muted)),
                    SymbolStatus::Failed(e) => Some(small(e, c.red)),
                    _ => None,
                },
                Column::with_children(rows).spacing(5)
            ]
            .spacing(10)
            .into()
        } else {
            column![
                small(
                    "HTTPS doküman sayfasını HTML/JS’ten arındırıp önbellekli temiz metin olarak mesaja ekler.",
                    c.muted
                ),
                row![
                    field("https:// doküman adresi…", &p.web_url)
                        .on_input(|s| Act::WebUrl(s).into())
                        .on_submit(Act::WebFetch.into()),
                    press("Getir", Look::Primary, (!p.web_busy).then(|| Act::WebFetch.into()))
                ]
                .spacing(8)
                .align_y(Center),
                (!p.web_preview.is_empty()).then(|| container(
                    crate::lang::own(cut(&p.web_preview, 1200))
                        .size(12.)
                        .color(c.fg)
                        .width(Fill)
                )
                .padding(10)
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))),
                (!p.web_preview.is_empty()).then(|| press(
                    "Temiz metni mesaja ekle",
                    Look::Primary,
                    Some(Act::WebInject.into())
                ))
            ]
            .spacing(10)
            .into()
        };
        self.dialog(
            Dialog {
                sign: glyph("search", c.fg, 18.),
                title: super::DialogKind::Context.title().into(),
                body: column![segmented(tabs, c), body],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn fs_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let up = (!p.fs_subdir.is_empty()).then(|| {
            let parent = p
                .fs_subdir
                .rsplit_once('/')
                .map_or("", |(a, _)| a)
                .to_owned();
            press_small(
                "← Üst klasör",
                Look::Outline,
                Some(Act::FsList(parent).into()),
            )
        });
        let key = self
            .panel_key(&self.extra.suite.fs_request)
            .unwrap_or_default();
        let rows = p
            .fs_entries
            .iter()
            .take(if key == 0 { 0 } else { p.fs_shown })
            .map(|e| {
                let icon = if e.is_dir { "folder" } else { "file" };
                let msg = if e.is_dir {
                    Act::FsList(e.path.clone()).into()
                } else {
                    Act::FsRead(e.path.clone()).into()
                };
                container(
                    row![
                        glyph(icon, c.muted, 14.),
                        container(small(e.path.clone(), c.fg)).width(Fill),
                        (!e.is_dir).then(|| small(format!("{} B", e.size), c.muted)),
                        press_small(
                            if e.is_dir { "Gir" } else { "Oku" },
                            Look::Outline,
                            Some(msg)
                        )
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([6, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
        let preview = (key != 0 && !p.fs_open_path.is_empty()).then(|| {
            container(
                column![
                    row![
                        crate::lang::own(p.fs_open_path.clone())
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium))
                            .width(Fill),
                        press_small(
                            "Mesaja ekle",
                            Look::Primary,
                            (!p.fs_content.is_empty()).then(|| Act::FsInject(key).into())
                        )
                    ]
                    .align_y(Center),
                    crate::lang::own(cut(&p.fs_content, 1600))
                        .size(11.5)
                        .font(mono())
                        .color(c.muted)
                        .width(Fill)
                ]
                .spacing(6),
            )
            .padding(10)
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
        });
        let over = p.fs_over.as_ref();
        let upload = row![
            field("Yazılacak yol (ör. notes/not.txt)", &p.fs_write_path)
                .width(200)
                .on_input(|s| Act::FsWritePath(s).into()),
            field("Dosya içeriği…", &p.fs_write_body)
                .on_input(|s| Act::FsWriteBody(s).into())
                .on_submit(Act::FsWrite.into()),
            match over {
                Some(_) => press("Üzerine yaz", Look::Danger, Some(Act::FsWrite.into())),
                None => press("Kaydet", Look::Outline, Some(Act::FsWrite.into())),
            }
        ]
        .spacing(8)
        .align_y(Center);
        let upload = column![
            upload,
            over.map(|(at, old)| {
                let lines = old.lines().count();
                small(
                    format!(
                        "{at} zaten var ({lines} satır). Üzerine yazarsan eski içeriği kaybolur."
                    ),
                    c.gold,
                )
            })
        ]
        .spacing(6);
        self.dialog(
            Dialog {
                sign: glyph("folder", c.fg, 18.),
                title: super::DialogKind::Files.title().into(),
                body: column![
                    row![
                        small(
                            if p.fs_subdir.is_empty() {
                                "Klasör: /".to_owned()
                            } else {
                                format!("Klasör: /{}", p.fs_subdir)
                            },
                            c.muted
                        ),
                        space().width(Fill),
                        up
                    ]
                    .align_y(Center),
                    preview,
                    Column::with_children(rows).spacing(5),
                    (key != 0 && p.fs_entries.len() > p.fs_shown).then(|| {
                        let left = p.fs_entries.len() - p.fs_shown;
                        let words = format!("{left} öğe daha göster");
                        press(words, Look::Outline, Some(Act::FsMore.into()))
                    }),
                    upload
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Yenile",
                        Look::Outline,
                        Some(Act::FsList(p.fs_subdir.clone()).into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 760.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn fleet_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let hosts: Vec<El<'_>> = self
            .ssh_profiles()
            .into_iter()
            .map(|prof| {
                let connected = self
                    .ssh_link()
                    .is_some_and(|l| l.profile.id() == prof.id() && !l.pipe.closed());
                let health = self
                    .extra
                    .suite
                    .health
                    .iter()
                    .find(|(space, (_, at))| {
                        // What was measured long ago says nothing about now.
                        let of = space.split_once('#').map_or("", |(id, _)| id);
                        of == prof.id() && at.elapsed() < std::time::Duration::from_secs(300)
                    })
                    .map(|(_, (h, _))| h.summary())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if connected {
                            "Bağlı".into()
                        } else {
                            "Beklemede".into()
                        }
                    });
                container(
                    row![
                        lamp(if connected { c.success } else { c.muted }),
                        column![
                            crate::lang::own(prof.name.clone())
                                .size(13.)
                                .color(c.fg)
                                .font(weight(Weight::Medium)),
                            small(format!("{}@{} · {health}", prof.user, prof.host), c.muted)
                        ]
                        .spacing(2)
                        .width(Fill),
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            })
            .collect();
        self.dialog(
            Dialog {
                sign: glyph("server", c.fg, 18.),
                title: super::DialogKind::Fleet.title().into(),
                body: column![
                    small(
                        "Kayıtlı SSH sunucularının durumunu izle ve aktif makinede bakım komutu çalıştır.",
                        c.muted
                    ),
                    hosts
                        .is_empty()
                        .then(|| small("Henüz kayıtlı SSH sunucusu yok.", c.muted)),
                    Column::with_children(hosts).spacing(6),
                    row![
                        field("Bakım komutu (ör. git status, uname -a)…", &p.fleet_cmd)
                            .on_input(|s| Act::FleetCmd(s).into())
                            .on_submit(Act::FleetRun.into()),
                        press(
                            "Çalıştır",
                            Look::Primary,
                            (!p.fleet_busy).then(|| Act::FleetRun.into())
                        )
                    ]
                    .spacing(8)
                    .align_y(Center),
                    (!p.fleet_out.is_empty()).then(|| container(
                        crate::lang::own(cut(&p.fleet_out, 2000))
                            .size(12.)
                            .font(mono())
                            .color(c.fg)
                            .width(Fill)
                    )
                    .padding(10)
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.)))
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 700.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn services_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let place = match self.ssh_link() {
            Some(link) => link.profile.name.clone(),
            None => crate::lang::say("Bu bilgisayar").into_owned(),
        };
        let here = p.services_of.as_ref() == Some(&self.automation_project(self.current()));
        let rows = p.services.items.iter().filter(move |_| here).map(|s| {
            let running = s.state == "running" || s.state == "listening";
            let is_docker = s.kind == "docker";
            container(
                row![
                    lamp(if running { c.success } else { c.muted }),
                    column![
                        crate::lang::own(format!("{} ({})", s.name, s.kind))
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium)),
                        small(format!("{} · {}", s.state, cut(&s.detail, 50)), c.muted)
                    ]
                    .spacing(2)
                    .width(Fill),
                    is_docker.then(|| press_small(
                        if running { "Durdur" } else { "Başlat" },
                        Look::Outline,
                        Some(
                            Act::ServiceOp(
                                s.name.clone(),
                                if running { "stop" } else { "start" }.into()
                            )
                            .into()
                        )
                    )),
                    is_docker.then(|| press_small(
                        "Log",
                        Look::Outline,
                        Some(Act::ServiceLogs(s.name.clone()).into())
                    ))
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([7, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        self.dialog(
            Dialog {
                sign: glyph("server", c.fg, 18.),
                title: super::DialogKind::Services.title().into(),
                body: column![
                    small(
                        "Yerel veya SSH sunucudaki konteynerleri ve dinleyen portları yönet, logları incele.",
                        c.muted
                    ),
                    crate::lang::own(place).size(12.5).color(c.fg).font(weight(Weight::Medium)),
                    (here && p.services.docker_silent).then(|| small(
                        "Docker yanıt vermedi. Burada yalnızca dinleyen portlar görünür.",
                        c.gold
                    )),
                    (!p.services_busy && here && p.services == Services::default())
                        .then(|| small("Çalışan konteyner veya dinleyen port bulunamadı.", c.muted)),
                    Column::with_children(rows).spacing(6),
                    (!p.service_log.is_empty()).then(|| container(
                        column![
                            row![
                                small("Son servis logları", c.muted),
                                space().width(Fill),
                                press_small(
                                    "Logu sohbete aktar",
                                    Look::Primary,
                                    Some(Act::ServiceLogSend.into())
                                )
                            ]
                            .align_y(Center),
                            crate::lang::own(cut(&p.service_log, 1600))
                                .size(11.5)
                                .font(mono())
                                .color(c.fg)
                                .width(Fill)
                        ]
                        .spacing(6)
                    )
                    .padding(10)
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.)))
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::ServicesRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn db_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        self.dialog(
            Dialog {
                sign: glyph("table", c.fg, 18.),
                title: super::DialogKind::Db.title().into(),
                body: column![
                    small(
                        "SQLite dosyası veya postgres:// bağlantısı (yalnızca güvenli salt-okunur SELECT/PRAGMA/SHOW).",
                        c.muted
                    ),
                    row![
                        field("Veritabanı (boş bırak: proje .sqlite bulur)", &p.db_target)
                            .on_input(|s| Act::DbTarget(s).into()),
                        press(
                            "Şema",
                            Look::Outline,
                            (!p.db_busy).then(|| Act::DbSchema.into())
                        )
                    ]
                    .spacing(8)
                    .align_y(Center),
                    row![
                        field("SELECT * FROM … LIMIT 10", &p.db_sql)
                            .on_input(|s| Act::DbSql(s).into())
                            .on_submit(Act::DbRun.into()),
                        press(
                            "Sorgula",
                            Look::Primary,
                            (!p.db_busy && !p.db_sql.trim().is_empty()).then(|| Act::DbRun.into())
                        )
                    ]
                    .spacing(8)
                    .align_y(Center),
                    (!p.db_output.is_empty()).then(|| container(
                        crate::lang::own(cut(&p.db_output, 2200))
                            .size(11.5)
                            .font(mono())
                            .color(c.fg)
                            .width(Fill)
                    )
                    .padding(10)
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.)))
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Şemayı mesaja ekle",
                        Look::Outline,
                        (!p.db_output.is_empty()).then(|| Act::DbInject.into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn prune_card(&self, c: Ink) -> El<'_> {
        let drop_set = &self.extra.suite.pro.prune_drop;
        let tab = self.current().id;
        let docs = &self.current().docs;
        let kept = |d: &crate::app::Doc| !drop_set.contains(&(tab, d.key));
        let rows = docs.iter().enumerate().map(|(i, d)| {
            let keep = kept(d);
            let who = if d.user { "Sen" } else { "Asistan" };
            let text = d.handed();
            let chars = text.chars().count();
            container(
                row![
                    switch(keep, Act::PruneToggle(tab, d.key).into(), c),
                    column![
                        small(format!("#{} · {who} · {chars}", i + 1), c.muted),
                        small(cut(&text, 86), if keep { c.fg } else { c.muted })
                    ]
                    .spacing(2)
                    .width(Fill)
                ]
                .spacing(10)
                .align_y(Center),
            )
            .padding([7, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let kept_count = docs.iter().filter(|d| kept(d)).count();
        self.dialog(
            Dialog {
                sign: glyph("bars", c.fg, 18.),
                title: super::DialogKind::Prune.title().into(),
                body: column![
                    small(
                        "Yalnızca yüklenen metinler ve karakter sayıları gösterilir. Seçim yeni sohbette taslak olarak açılır.",
                        c.muted
                    ),
                    docs.is_empty()
                        .then(|| small("Bu sohbette henüz mesaj yok.", c.muted)),
                    Column::with_children(rows).spacing(5)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                    press(
                        format!("Taslak oluştur ({kept_count})"),
                        Look::Primary,
                        (kept_count > 0 && !docs.is_empty()).then(|| Act::PruneFork.into())
                    )
                ],
                width: 680.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn tags_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let cur_tags = self.current_chat_tags();
        let all = p.tags.all_tags();
        let chips = all.into_iter().map(|tag| {
            let active = cur_tags.iter().any(|t| t.eq_ignore_ascii_case(&tag));
            press_small(
                tag.clone(),
                if active { Look::Primary } else { Look::Outline },
                Some(Act::TagToggle(tag).into()),
            )
        });
        let tagged_tabs: Vec<El<'_>> = self
            .tabs
            .iter()
            .filter_map(|t| {
                let k = self.chat_key(t).unwrap_or_else(|| format!("tab:{}", t.id));
                let tgs = p.tags.chat_tags.get(&k)?;
                if !p.tag_filter.is_empty()
                    && !tgs.iter().any(|x| x.eq_ignore_ascii_case(&p.tag_filter))
                {
                    return None;
                }
                Some(
                    container(
                        row![
                            container(small(cut(&t.title, 44), c.fg)).width(Fill),
                            small(tgs.join(", "), c.copper),
                            press_small("Aç", Look::Outline, Some(Msg::Focus(t.id)))
                        ]
                        .spacing(8)
                        .align_y(Center),
                    )
                    .padding([6, 10])
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.))
                    .into(),
                )
            })
            .collect();
        self.dialog(
            Dialog {
                sign: glyph("list", c.fg, 18.),
                title: super::DialogKind::Tags.title().into(),
                body: column![
                    small(
                        "Açık sohbete etiket ekle veya etiketli sohbetlere hızlıca geç.",
                        c.muted
                    ),
                    iced::widget::Row::with_children(chips)
                        .spacing(6)
                        .wrap()
                        .vertical_spacing(6),
                    row![
                        field("Yeni etiket adı…", &p.tag_input)
                            .on_input(|s| Act::TagInput(s).into())
                            .on_submit(Act::TagAddCustom.into()),
                        press("Ekle", Look::Primary, Some(Act::TagAddCustom.into()))
                    ]
                    .spacing(8)
                    .align_y(Center),
                    (!tagged_tabs.is_empty()).then(|| small("Etiketli açık sohbetler", c.muted)),
                    Column::with_children(tagged_tabs).spacing(5)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 620.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    pub(super) fn backup_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        let def_path = workspace_meta::default_backup_path().display().to_string();
        self.dialog(
            Dialog {
                sign: glyph("shield", c.fg, 18.),
                title: super::DialogKind::Backup.title().into(),
                body: column![
                    small(
                        "Tema, kısayollar, kayıtlı istemler, komut kuralları, zincirler, etiketler ve kişiselleştirmeyi parolayla şifreleyip yedekler. Kaydettiğin metinlerdeki özel bilgiler de yedeğe girer. Önce istemleri ve talimatları kontrol et.",
                        c.muted
                    ),
                    field("Parola (en az 6 karakter)", &p.backup_pass)
                        .secure(true)
                        .on_input(|s| Act::BackupPass(s).into()),
                    field(&def_path, &p.backup_path).on_input(|s| Act::BackupPath(s).into()),
                    (!p.backup_missing.is_empty()).then(||small(format!("Bulunmayan ayarlar · {}",p.backup_missing.join(", ")),c.gold)),
                    p.backup_preview.as_ref().map(|plan|column![
                        small("↻ Güncelle   + Ekle   — Yedekte yok", c.fg),
                        small(plan.summary(), c.muted),
                        small("Komut izinleri değişebilir. Yalnızca kendi güvendiğin yedeği uygula. Taslaklar korunur.", c.gold)
                    ].spacing(6)),
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        if p.backup_preview.is_some() { "Geri yüklemeyi onayla" } else { "Yedeği incele" },
                        Look::Outline,
                        (!p.backup_busy && p.backup_pass.len() >= 6)
                            .then(|| Act::BackupImport.into())
                    ),
                    press(
                        "Şifreli yedekle",
                        Look::Primary,
                        (!p.backup_busy && p.backup_pass.chars().count() >= 6)
                            .then(|| Act::BackupExport.into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    /// Runs a v21 SSH bridge op (with `"project"` and `"v21"` version check) or local fallback.
    pub(crate) fn suite_bridge_v21<T: Send + 'static>(
        &self,
        mut req: serde_json::Value,
        decode_ssh: impl FnOnce(serde_json::Value) -> Result<T, String> + Send + 'static,
        local_fn: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
        done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        if self.current().ssh.is_some() {
            let Some(link) = self.ssh_link().filter(|l| !l.pipe.closed()) else {
                return Task::done(done(Err(
                    "SSH bağlantısı kapalı. Önce yeniden bağlan.".into()
                )));
            };
            if !link.knows("v21") {
                return Task::done(done(Err(
                    "Uzak bilgisayardaki Huddlemux bu özelliği desteklemiyor. Önce orayı güncelle."
                        .into(),
                )));
            }
            req["project"] = json!(link.root);
            let pipe = link.pipe.clone();
            return blocking(
                move || {
                    use crate::remote::Channel;
                    let (_, v) = pipe.exchange(req)?;
                    decode_ssh(v)
                },
                done,
            );
        }
        let dir = self.current().chat.cwd.clone();
        blocking(move || local_fn(dir), done)
    }
}
