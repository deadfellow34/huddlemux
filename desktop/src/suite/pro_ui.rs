//! Pro suite modals (all zero-hidden-token, local + SSH parity, clean Dialog layouts):
//! #1 Council, #3 Smart Quota Failover, #4 Live Log Watcher, #5 Single-Hunk Revert,
//! #6 Secret/PII Guard, #9 Symbol Picker & #18 Web Docs Cache, #10 SSH File Browser,
//! #11 Multi-SSH Fleet, #12 Docker/Services, #16 Read-Only DB Inspector,
//! #17 Surgical Context Pruning, #19 Tags & Workspaces, #23 TTS, #25 Encrypted Backup.
use super::Act;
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
    ops::{DiffHunk, FsEntry, ServiceItem},
    secrets::{self, Finding},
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

#[derive(Default)]
pub struct ProState {
    // #1 Council (3-agent + referee)
    pub council_prompt: String,
    pub(super) council_tabs: Vec<super::automation::Run>,
    pub council_goal: String,
    pub council_referee: Option<Connection>,
    pub council_running: bool,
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
    // #5 Single-Hunk Revert
    pub hunks: Vec<DiffHunk>,
    pub hunks_busy: bool,
    // #6 Secret Guard
    pub secret_findings: Vec<Finding>,
    pub secret_pending_text: String,
    pub secret_bypass_once: bool,
    // #9 Symbols & #18 Web Docs
    pub ctx_tab: u8, // 0 = symbols, 1 = web url
    pub sym_query: String,
    pub sym_hits: Vec<SymbolHit>,
    pub web_url: String,
    pub web_preview: String,
    pub web_busy: bool,
    // #10 SSH / Local File Browser
    pub fs_subdir: String,
    pub fs_entries: Vec<FsEntry>,
    pub fs_open_path: String,
    pub fs_content: String,
    pub fs_write_path: String,
    pub fs_write_body: String,
    pub fs_busy: bool,
    // #11 Fleet
    pub fleet_cmd: String,
    pub fleet_out: String,
    pub fleet_busy: bool,
    // #12 Services / Docker
    pub services: Vec<ServiceItem>,
    pub service_log: String,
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

impl App {
    pub(super) fn pro_act(&mut self, act: Act) -> Task<Msg> {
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
            Act::CustomSave => {
                let name = self.extra.suite.pro.new_pipe_name.trim().to_owned();
                if name.is_empty() || self.extra.suite.pro.draft_steps.is_empty() {
                    return self.toast(Toast::error("Zincir adı ve en az 1 adım ekle."));
                }
                let steps = std::mem::take(&mut self.extra.suite.pro.draft_steps);
                self.extra.suite.pro.new_pipe_name.clear();
                self.extra
                    .suite
                    .pro
                    .custom_pipes
                    .retain(|p| !p.name.eq_ignore_ascii_case(&name));
                self.extra
                    .suite
                    .pro
                    .custom_pipes
                    .push(CustomPipeline { name, steps });
                let _ = workspace_meta::save_pipelines(&self.extra.suite.pro.custom_pipes);
                return self.toast(Toast::new("Özel zincir kaydedildi."));
            }
            Act::CustomDelete(idx) => {
                if idx < self.extra.suite.pro.custom_pipes.len() {
                    self.extra.suite.pro.custom_pipes.remove(idx);
                    let _ = workspace_meta::save_pipelines(&self.extra.suite.pro.custom_pipes);
                }
            }
            Act::CustomRun(idx) if !self.extra.suite.pipeline.running => {
                let Some(pipe) = self.extra.suite.pro.custom_pipes.get(idx).cloned() else {
                    return Task::none();
                };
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
            Act::CouncilStart => {
                let goal = self.extra.suite.pro.council_prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Konsey için bir soru veya görev yaz."));
                }
                let target = self.automation_project(self.current());
                self.extra.suite.pro.council_goal = goal.clone();
                let agy = Connection::LocalAcp(Profile::Antigravity);
                let members = [Connection::Claude, Connection::Codex, agy];
                self.extra.suite.pro.council_tabs.clear();
                self.extra.suite.pro.council_running = true;
                let mut tasks = Vec::new();
                for conn in members {
                    if let Ok((run, task)) = self.start_run(target.clone(), conn, goal.clone()) {
                        self.extra.suite.pro.council_tabs.push(run);
                        tasks.push(task);
                    }
                }
                if tasks.is_empty() {
                    self.extra.suite.pro.council_running = false;
                    return self.toast(Toast::error("Konsey başlatılamadı."));
                }
                tasks.push(self.toast(Toast::new("Ajan Konseyi başladı.")));
                return Task::batch(tasks);
            }
            Act::CouncilSynthesize => {
                let mut report = format!(
                    "Aşağıdaki görev için asistanların bağımsız yanıtlarını incele, çelişkileri ayıkla ve en güvenli nihai çözümü tek raporda birleştir:\n\nGörev: {}\n",
                    self.extra.suite.pro.council_goal
                );
                let Some(target) = self
                    .extra
                    .suite
                    .pro
                    .council_tabs
                    .first()
                    .map(|run| run.project.clone())
                else {
                    return self.toast(Toast::error("Henüz tamamlanmış konsey yanıtı yok."));
                };
                for run in &self.extra.suite.pro.council_tabs {
                    match self.run_result(run) {
                        Some(Ok(ans)) if !ans.trim().is_empty() => {
                            report.push_str(&format!(
                                "\n### {}\n{}\n",
                                short_name(run.agent),
                                cut(&ans, 3000)
                            ));
                        }
                        _ => {
                            return self
                                .toast(Toast::error("Konsey yanıtları henüz tamamlanmadı."));
                        }
                    }
                }
                let referee = self
                    .extra
                    .suite
                    .pro
                    .council_referee
                    .unwrap_or(Connection::Claude);
                self.extra.suite.pro.council_running = false;
                self.extra.card = None;
                match self.start_run(target, referee, report) {
                    Ok((run, task)) => {
                        return Task::batch([task, self.update(Msg::Focus(run.tab))]);
                    }
                    Err(e) => return self.toast(Toast::error(e)),
                }
            }

            // #3 Smart Quota Failover (1-click opt-in handoff, 0 hidden tokens)
            Act::FailoverNow => {
                let cur = self.current().chat.connection;
                let agy = Connection::LocalAcp(Profile::Antigravity);
                let candidates = [Connection::Claude, Connection::Codex, agy];
                let next = candidates
                    .into_iter()
                    .find(|&c| c != cur && (c == agy || self.diagnostics.installed(c)))
                    .or_else(|| candidates.into_iter().find(|&c| c != cur))
                    .unwrap_or(Connection::Codex);
                let summary = self.build_compact_handoff(8);
                let (dir, far) = self.suite_target();
                match self.begins((&dir, far.as_deref()), next, summary) {
                    Ok((tab, task)) => {
                        return Task::batch([
                            task,
                            self.update(Msg::Focus(tab)),
                            self.toast(Toast::new(format!(
                                "Sohbet {} ile devralındı.",
                                short_name(next)
                            ))),
                        ]);
                    }
                    Err(e) => return self.toast(Toast::error(e)),
                }
            }

            // #4 Live Log / Crash Watcher
            Act::LogSource(s) => self.extra.suite.pro.log_source = s,
            Act::LogScan => {
                let src = self.extra.suite.pro.log_source.trim().to_owned();
                if src.is_empty() {
                    return self.toast(Toast::error(
                        "Log dosyası yolu veya `docker:<konteyner>` yaz.",
                    ));
                }
                self.extra.suite.pro.log_busy = true;
                let s2 = src.clone();
                return self.suite_bridge_v21(
                    json!({"op":"logwatch","source":src}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::scan_log_errors(&dir, &s2),
                    |res| Act::LogLoaded(res).into(),
                );
            }
            Act::LogLoaded(Ok(out)) => {
                self.extra.suite.pro.log_busy = false;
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
            Act::HunksRefresh => {
                self.extra.suite.pro.hunks_busy = true;
                return self.suite_bridge_v21(
                    json!({"op":"hunk","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_hunks(&p))
                    },
                    |dir| huddlemux_core::ops::list_hunks(&dir),
                    |res| Act::HunksLoaded(res).into(),
                );
            }
            Act::HunkRevert(idx) => {
                let Some(h) = self.extra.suite.pro.hunks.get(idx).cloned() else {
                    return Task::none();
                };
                self.extra.suite.pro.hunks_busy = true;
                let patch = h.patch.clone();
                return self.suite_bridge_v21(
                    json!({"op":"hunk","action":"revert","patch":h.patch}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_hunks(&p))
                    },
                    move |dir| {
                        huddlemux_core::ops::revert_hunk(&dir, &patch)?;
                        huddlemux_core::ops::list_hunks(&dir)
                    },
                    |res| Act::HunkReverted(res).into(),
                );
            }
            Act::HunksLoaded(Ok(list)) => {
                self.extra.suite.pro.hunks_busy = false;
                self.extra.suite.pro.hunks = list;
            }
            Act::HunkReverted(Ok(list)) => {
                self.extra.suite.pro.hunks_busy = false;
                self.extra.suite.pro.hunks = list;
                return self.toast(Toast::new("Seçili değişiklik bloğu geri alındı."));
            }
            Act::HunksLoaded(Err(e)) | Act::HunkReverted(Err(e)) => {
                self.extra.suite.pro.hunks_busy = false;
                return self.toast(Toast::error(e));
            }

            // #6 Secret / PII Guard
            Act::SecretRedactAndSend => {
                let safe = secrets::redact(&self.extra.suite.pro.secret_pending_text);
                self.extra.suite.pro.secret_findings.clear();
                self.extra.suite.pro.secret_pending_text.clear();
                self.extra.suite.pro.secret_bypass_once = true;
                self.extra.card = None;
                self.tab().draft = iced::widget::text_editor::Content::with_text(&safe);
                return self.update(Msg::Send);
            }
            Act::SecretSendAnyway => {
                self.extra.suite.pro.secret_findings.clear();
                self.extra.suite.pro.secret_pending_text.clear();
                self.extra.suite.pro.secret_bypass_once = true;
                self.extra.card = None;
                return self.update(Msg::Send);
            }
            Act::SecretScanStaged => {
                let dir = self.current().chat.cwd.clone();
                if self.current().ssh.is_some() {
                    return self.toast(Toast::new(
                        "Mesaj sızıntı taraması SSH’ta da otomatik çalışır.",
                    ));
                }
                let found = secrets::scan_staged(&dir);
                let count = found.len();
                self.extra.suite.pro.secret_findings = found;
                if count == 0 {
                    return self.toast(Toast::new("Staged Git diff temiz: sır bulunamadı."));
                }
            }

            // #9 Semantic Symbols & #18 Web Docs
            Act::CtxTab(t) => self.extra.suite.pro.ctx_tab = t.min(1),
            Act::SymQuery(s) => self.extra.suite.pro.sym_query = s,
            Act::SymSearch => {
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
                    |res| Act::SymLoaded(res).into(),
                );
            }
            Act::SymLoaded(Ok(hits)) => self.extra.suite.pro.sym_hits = hits,
            Act::SymLoaded(Err(e)) => return self.toast(Toast::error(e)),
            Act::SymInject(path, line) => {
                let p2 = path.clone();
                return self.suite_bridge_v21(
                    json!({"op":"symbols","action":"extract","path":path,"line":line}),
                    |v| Ok(v["body"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::symbols::extract_symbol(&dir, &p2, line),
                    |res| Act::SymExtracted(res).into(),
                );
            }
            Act::SymExtracted(Ok(body)) => {
                self.inject_into_draft(body);
                self.extra.card = None;
                return Task::batch([
                    crate::app::focus(),
                    self.toast(Toast::new("Sembol gövdesi mesaja eklendi.")),
                ]);
            }
            Act::SymExtracted(Err(e)) => return self.toast(Toast::error(e)),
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
                    |res| Act::WebLoaded(res).into(),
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
            Act::FsList(sub) => {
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
                    |res| Act::FsListed(res).into(),
                );
            }
            Act::FsListed(Ok(list)) => {
                self.extra.suite.pro.fs_busy = false;
                self.extra.suite.pro.fs_entries = list;
            }
            Act::FsListed(Err(e)) => {
                self.extra.suite.pro.fs_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::FsRead(path) => {
                self.extra.suite.pro.fs_open_path = path.clone();
                self.extra.suite.pro.fs_busy = true;
                let p2 = path.clone();
                return self.suite_bridge_v21(
                    json!({"op":"fs","action":"read","path":path}),
                    |v| Ok(v["content"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::fs_read(&dir, &p2),
                    |res| Act::FsReadDone(res).into(),
                );
            }
            Act::FsReadDone(Ok(text)) => {
                self.extra.suite.pro.fs_busy = false;
                self.extra.suite.pro.fs_content = text;
            }
            Act::FsReadDone(Err(e)) => {
                self.extra.suite.pro.fs_busy = false;
                return self.toast(Toast::error(e));
            }
            Act::FsWritePath(s) => self.extra.suite.pro.fs_write_path = s,
            Act::FsWriteBody(s) => self.extra.suite.pro.fs_write_body = s,
            Act::FsWrite => {
                let path = self.extra.suite.pro.fs_write_path.trim().to_owned();
                let body = self.extra.suite.pro.fs_write_body.clone();
                if path.is_empty() {
                    return self.toast(Toast::error("Hedef dosya yolu yaz."));
                }
                let (p2, b2) = (path.clone(), body.clone());
                return self.suite_bridge_v21(
                    json!({"op":"fs","action":"write","path":path,"content":body}),
                    |_| Ok(()),
                    move |dir| huddlemux_core::ops::fs_write(&dir, &p2, &b2),
                    |res| Act::FsWritten(res).into(),
                );
            }
            Act::FsWritten(Ok(())) => {
                let sub = self.extra.suite.pro.fs_subdir.clone();
                self.extra.suite.pro.fs_write_path.clear();
                self.extra.suite.pro.fs_write_body.clear();
                return Task::batch([
                    self.toast(Toast::new("Dosya kaydedildi.")),
                    self.pro_act(Act::FsList(sub)),
                ]);
            }
            Act::FsWritten(Err(e)) => return self.toast(Toast::error(e)),
            Act::FsInject => {
                let p = self.extra.suite.pro.fs_open_path.clone();
                let body = self.extra.suite.pro.fs_content.clone();
                if p.is_empty() || body.is_empty() {
                    return Task::none();
                }
                let clipped: String = body.chars().take(6000).collect();
                self.inject_into_draft(format!("`{p}`\n```\n{clipped}\n```"));
                self.extra.card = None;
                return crate::app::focus();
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
                    |res| Act::FleetDone(res).into(),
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
                    |res| Act::ServicesLoaded(res).into(),
                );
            }
            Act::ServicesLoaded(Ok(list)) => {
                self.extra.suite.pro.services_busy = false;
                self.extra.suite.pro.services = list;
            }
            Act::ServicesLoaded(Err(e)) => {
                self.extra.suite.pro.services_busy = false;
                return self.toast(Toast::error(e));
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
                    |res| Act::ServicesLoaded(res).into(),
                );
            }
            Act::ServiceLogs(name) => {
                let n2 = name.clone();
                return self.suite_bridge_v21(
                    json!({"op":"services","action":"logs","name":name}),
                    |v| Ok(v["log"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::docker_logs(&dir, &n2),
                    |res| Act::ServiceLogLoaded(res).into(),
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
                    |res| Act::DbDone(res).into(),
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
                    |res| Act::DbDone(res).into(),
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
            Act::BackupPass(s) => self.extra.suite.pro.backup_pass = s,
            Act::BackupPath(s) => self.extra.suite.pro.backup_path = s,
            Act::BackupExport => {
                let pass = self.extra.suite.pro.backup_pass.clone();
                let path = self.backup_target_path();
                self.extra.suite.pro.backup_busy = true;
                return blocking(
                    move || workspace_meta::export_encrypted_bundle(&pass, &path),
                    |res| Act::BackupDone(true, res).into(),
                );
            }
            Act::BackupImport => {
                let pass = self.extra.suite.pro.backup_pass.clone();
                let path = self.backup_target_path();
                self.extra.suite.pro.backup_busy = true;
                return blocking(
                    move || workspace_meta::import_encrypted_bundle(&pass, &path),
                    |res| Act::BackupDone(false, res).into(),
                );
            }
            Act::BackupDone(export, Ok(n)) => {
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

    pub(super) fn inject_into_draft(&mut self, text: String) {
        let cur = self.current().draft.text();
        let next = if cur.trim().is_empty() {
            text
        } else {
            format!("{}\n\n{text}", cur.trim_end())
        };
        self.tab().draft = iced::widget::text_editor::Content::with_text(&next);
    }

    fn build_compact_handoff(&self, max_msgs: usize) -> String {
        let mut lines = vec![
            "Önceki asistan kotası dolduğu için bu sohbeti devralıyorsun. Son mesaj özeti:"
                .to_owned(),
        ];
        for d in self.current().docs.iter().rev().take(max_msgs).rev() {
            let who = if d.user {
                "Kullanıcı"
            } else {
                "Önceki asistan"
            };
            let txt = cut(&d.handed(), 600);
            if !txt.trim().is_empty() {
                lines.push(format!("- {who}: {txt}"));
            }
        }
        lines.push("\nLütfen bu bağlamdan kaldığımız yerden devam et.".into());
        lines.join("\n")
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
        let out: El<'_> = if p.log_output.is_empty() {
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
                title: "Canlı log & hata avcısı".into(),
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
        let rows = p.hunks.iter().enumerate().map(|(i, h)| {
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
                            Some(Act::HunkRevert(i).into())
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
                title: "Blok bazlı değişiklik geri alma (Hunk)".into(),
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
        let has_pending = !p.secret_pending_text.is_empty();
        let empty = p
            .secret_findings
            .is_empty()
            .then(|| small("Gizli anahtar veya sızıntı tespit edilmedi.", c.success));
        self.dialog(
            Dialog {
                sign: glyph("shield", c.gold, 18.),
                title: "Gizli bilgi & sızıntı koruması".into(),
                body: column![
                    notice(
                        "warn",
                        c.gold,
                        "Gönderim veya commit öncesi API anahtarı, özel anahtar ve kişisel adres sızıntısını yerel olarak tarar (0 token).",
                        c
                    ),
                    empty,
                    Column::with_children(rows).spacing(6)
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Staged Git diff tara",
                        Look::Outline,
                        Some(Act::SecretScanStaged.into())
                    ),
                    has_pending.then(|| press(
                        "Yine de gönder",
                        Look::Outline,
                        Some(Act::SecretSendAnyway.into())
                    )),
                    has_pending.then(|| press(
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
            ("Sembol ekle (@fn)", p.ctx_tab == 0, Act::CtxTab(0).into()),
            (
                "Web / Doküman (@url)",
                p.ctx_tab == 1,
                Act::CtxTab(1).into(),
            ),
        ];
        let body: El<'_> = if p.ctx_tab == 0 {
            let rows = p.sym_hits.iter().take(25).map(|h| {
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
                            Some(Act::SymInject(h.path.clone(), h.line).into())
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
                    "Bütün dosya yerine yalnızca ilgili fonksiyon/sınıf gövdesini ekler (%70’e kadar token tasarrufu, yerel ve SSH).",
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
                p.sym_hits
                    .is_empty()
                    .then(|| small("Eşleşen sembol bulunamadı.", c.muted)),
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
                title: "Akıllı bağlam araçları (@fn & @url)".into(),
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
        let rows = p.fs_entries.iter().take(40).map(|e| {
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
        let preview = (!p.fs_open_path.is_empty()).then(|| {
            container(
                column![
                    row![
                        crate::lang::own(p.fs_open_path.clone())
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium))
                            .width(Fill),
                        press_small("Mesaja ekle", Look::Primary, Some(Act::FsInject.into()))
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
        let upload = row![
            field("Yazılacak yol (ör. notes/not.txt)", &p.fs_write_path)
                .width(200)
                .on_input(|s| Act::FsWritePath(s).into()),
            field("Dosya içeriği…", &p.fs_write_body)
                .on_input(|s| Act::FsWriteBody(s).into())
                .on_submit(Act::FsWrite.into()),
            press("Kaydet", Look::Outline, Some(Act::FsWrite.into()))
        ]
        .spacing(8)
        .align_y(Center);
        self.dialog(
            Dialog {
                sign: glyph("folder", c.fg, 18.),
                title: "Dosya gezgini & aktarım (Yerel & SSH)".into(),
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
                    .find(|(k, _)| k.contains(&prof.host))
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
                title: "Çoklu sunucu filosu (Fleet)".into(),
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
        let rows = p.services.iter().map(|s| {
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
                title: "Docker, servisler & açık portlar".into(),
                body: column![
                    small(
                        "Yerel veya SSH sunucudaki konteynerleri ve dinleyen portları yönet, logları incele.",
                        c.muted
                    ),
                    (!p.services_busy && p.services.is_empty())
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
                title: "Veritabanı şema & salt-okunur sorgu".into(),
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
                title: "Cerrahi bağlam budama (Token tasarrufu)".into(),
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
                title: "Sohbet etiketleri & çalışma alanları".into(),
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
                title: "Şifreli ayar yedekleme & geri yükleme".into(),
                body: column![
                    small(
                        "Tema, kısayollar, kayıtlı istemler, komut kuralları, zincirler, etiketler ve kişiselleştirmeyi parolayla şifreleyip yedekler. API anahtarları ve webhook tokenları asla yedeklenmez.",
                        c.muted
                    ),
                    field("Parola (en az 6 karakter)", &p.backup_pass)
                        .secure(true)
                        .on_input(|s| Act::BackupPass(s).into()),
                    field(&def_path, &p.backup_path).on_input(|s| Act::BackupPath(s).into()),
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Geri yükle",
                        Look::Outline,
                        (!p.backup_busy && p.backup_pass.len() >= 6)
                            .then(|| Act::BackupImport.into())
                    ),
                    press(
                        "Şifreli yedekle",
                        Look::Primary,
                        (!p.backup_busy && p.backup_pass.len() >= 6)
                            .then(|| Act::BackupExport.into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 620.,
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
