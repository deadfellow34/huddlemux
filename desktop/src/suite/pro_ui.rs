//! What the larger tools do, here and over SSH: the council, own chains, logs, the search for
//! passwords, pieces of code and of the web, services, databases, tags and the backup. `pages`
//! shows them.
use super::Act;
use crate::{
    app::{App, Msg, blocking},
    extra,
    toast::Toast,
    view::short_name,
};
use huddlemux_core::{
    connection::{Connection, Profile},
    git::leaks::{self, Staged},
    ops::Services,
    secrets::Finding,
    symbols::SymbolHit,
    workspace_meta::{self, CustomPipeline, CustomStep, TagStore},
};
use iced::Task;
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
    /// Why the tool in view has no answer.
    pub(super) wrong: String,
    // Council (3-agent + referee)
    pub council_prompt: String,
    pub(super) council_tabs: Vec<CouncilMember>,
    pub(super) council_id: u64,
    pub(super) council_project: Option<super::automation::Project>,
    pub(super) council_summary: Option<super::automation::Run>,
    pub council_goal: String,
    pub council_referee: Option<Connection>,
    // Custom Pipeline Builder
    pub pipe_tab: u8, // 0 = presets, 1 = custom builder, 2 = council
    pub custom_pipes: Vec<CustomPipeline>,
    pub new_pipe_name: String,
    // Log Watcher
    pub log_source: String,
    /// The source is the name of a container and no file.
    pub log_docker: bool,
    pub log_output: String,
    pub log_busy: bool,
    /// The log was looked through and has no errors.
    pub log_clean: bool,
    // Secret Guard
    pub secret_findings: Vec<Finding>,
    pub(super) staged: StagedScan,
    pub(super) pending_send: Option<super::Submission>,
    pub(super) approved: Option<super::Submission>,
    // Symbols and web Docs
    /// 0 = code, 1 = a page of the web, 2 = the chat, 3 = another project.
    pub ctx_tab: u8,
    pub sym_query: String,
    pub sym_hits: Vec<SymbolHit>,
    pub(super) sym_status: SymbolStatus,
    pub web_url: String,
    pub web_preview: String,
    pub web_busy: bool,
    // Fleet
    pub fleet_cmd: String,
    pub fleet_out: String,
    pub fleet_busy: bool,
    // Services / Docker
    pub services: Services,
    pub service_log: String,
    /// Whose log that is.
    pub service_log_of: String,
    /// The project of the last log, query, command and services.
    pub(super) shown_of: Option<super::automation::Project>,
    /// Where these services run.
    pub(super) services_of: Option<super::automation::Project>,
    pub services_busy: bool,
    // Read-Only DB Inspector
    pub db_target: String,
    pub db_sql: String,
    pub db_output: String,
    pub db_busy: bool,
    // Surgical Context Pruner
    pub prune_drop: HashSet<(u64, u64)>,
    // Tags & Workspaces
    pub tags: TagStore,
    pub tag_input: String,
    pub tag_filter: String,
    // TTS
    pub speaking: bool,
    // Encrypted Backup
    pub backup_pass: String,
    pub backup_path: String,
    pub backup_busy: bool,
    pub backup_missing: Vec<&'static str>,
    pub backup_preview: Option<workspace_meta::RestorePlan>,
    pub backup_revision: u64,
}

fn conn_from_bin(bin: &str) -> Connection {
    match bin {
        "codex" => Connection::Codex,
        "agy" | "antigravity" => Connection::LocalAcp(Profile::Antigravity),
        _ => Connection::Claude,
    }
}

impl ProState {
    /// Keeps the steps under the name in the field, or forgets a chain. `save` puts that into
    /// the file and says which chains stand there then.
    fn commit_custom(
        &mut self,
        change: Result<Vec<CustomStep>, usize>,
        save: impl FnOnce(&dyn Fn(&mut Vec<CustomPipeline>)) -> Result<Vec<CustomPipeline>, String>,
    ) -> Result<(), String> {
        let (name, new) = match change {
            Err(i) => match self.custom_pipes.get(i) {
                Some(old) => (old.name.clone(), None),
                None => return Ok(()),
            },
            Ok(steps) => {
                let name = self.new_pipe_name.trim().to_owned();
                if name.is_empty() || steps.is_empty() {
                    return Err("Zincire bir ad ver.".into());
                }
                let new = CustomPipeline {
                    name: name.clone(),
                    steps,
                };
                (name, Some(new))
            }
        };
        self.custom_pipes = save(&|all| {
            all.retain(|p| !p.name.eq_ignore_ascii_case(&name));
            all.extend(new.clone())
        })?;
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
    let steps = vec![step; 9];
    pro.custom_pipes.push(CustomPipeline {
        name: "test".into(),
        steps: vec![],
    });
    for change in [Ok(steps.clone()), Err(0)] {
        assert!(pro.commit_custom(change, |_| Err("denied".into())).is_err());
        assert_eq!(pro.new_pipe_name, "test");
        assert!(pro.custom_pipes[0].steps.is_empty());
    }
    // Another window has kept one meanwhile. It stays, and is seen here now.
    let mut file = pro.custom_pipes.clone();
    file.push(CustomPipeline {
        name: "other".into(),
        steps: steps.clone(),
    });
    let mut save = |change: &dyn Fn(&mut Vec<CustomPipeline>)| {
        change(&mut file);
        Ok(file.clone())
    };
    let names = |pro: &ProState| pro.custom_pipes.iter().map(|p| p.name.clone()).collect();
    pro.commit_custom(Ok(steps), &mut save).unwrap();
    let all: Vec<_> = names(&pro);
    assert_eq!(all, ["other", "test"]);
    assert_eq!(pro.custom_pipes[1].steps.len(), 9);
    pro.commit_custom(Err(1), &mut save).unwrap();
    let all: Vec<_> = names(&pro);
    assert_eq!(all, ["other"]);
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

    pub(super) fn pro_act(&mut self, act: Act) -> Task<Msg> {
        let is_password = matches!(&act, Act::BackupPass(_));
        let here = self.answers_here();
        match act {
            // Council and custom Pipeline Builder
            Act::PipeTab(t) => {
                self.extra.suite.pro.pipe_tab = t.min(2);
                if t == 1 {
                    match workspace_meta::load_pipelines() {
                        Ok(all) => self.extra.suite.pro.custom_pipes = all,
                        Err(why) => return self.toast(Toast::error(why)),
                    }
                }
            }
            Act::CustomName(s) => self.extra.suite.pro.new_pipe_name = s,
            Act::CustomSave | Act::CustomDelete(_) => {
                let change = match act {
                    Act::CustomDelete(i) => Err(i),
                    _ => Ok(self.chain_steps()),
                };
                let saves = change.is_ok();
                let pro = &mut self.extra.suite.pro;
                return match pro.commit_custom(change, |c| workspace_meta::change_pipelines(c)) {
                    Err(why) => self.toast(Toast::error(why)),
                    Ok(()) if saves => self.toast(Toast::new("Zincir kaydedildi.")),
                    Ok(()) => Task::none(),
                };
            }
            Act::CustomOpen(idx) if !self.extra.suite.pipeline.running => {
                let Some(pipe) = self.extra.suite.pro.custom_pipes.get(idx).cloned() else {
                    return Task::none();
                };
                if pipe.steps.len() > super::automation::MAX_ROWS {
                    return self.toast(Toast::error(STEP_LIMIT));
                }
                let step = |s: CustomStep| super::automation::PipeStep {
                    role: s.role,
                    conn: conn_from_bin(&s.assistant),
                    instruction: s.instruction,
                    tab: None,
                    done: false,
                    failed: false,
                };
                self.extra.suite.pro.new_pipe_name = pipe.name;
                self.extra.suite.pro.pipe_tab = 0;
                let steps = pipe.steps.into_iter().map(step).collect();
                self.extra.suite.pipeline.takes(steps);
            }
            Act::CouncilPrompt(s) => self.extra.suite.pro.council_prompt = s,
            Act::CouncilStart if !self.council_busy() => {
                let goal = self.extra.suite.pro.council_prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Önce bir soru veya görev yaz."));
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
                    return self.toast(Toast::error("Hiçbir asistana sorulamadı."));
                }
                tasks.push(self.toast(Toast::new("Asistanlara soruldu.")));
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
                            return self.toast(Toast::error("Yanıtların hepsi henüz gelmedi."));
                        }
                    }
                }
                if ready == 0 {
                    return self.toast(Toast::error("Henüz tamamlanmış yanıt yok."));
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

            // Live Log / Crash Watcher
            Act::LogDocker(docker) => {
                self.extra.suite.pro.log_docker = docker;
                self.extra.suite.pro.log_clean = false;
            }
            Act::LogSource(s) => {
                self.extra.suite.pro.log_source = s;
                self.extra.suite.pro.log_clean = false;
            }
            Act::LogScan => {
                let src = self.extra.suite.pro.log_source.trim().to_owned();
                if src.is_empty() {
                    return Task::none();
                }
                let pro = &mut self.extra.suite.pro;
                let src = match pro.log_docker {
                    true => format!("docker:{src}"),
                    false => src,
                };
                pro.wrong.clear();
                pro.log_output.clear();
                pro.log_busy = true;
                pro.log_clean = false;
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
                self.extra.suite.pro.wrong = e;
            }
            Act::LogSendToChat => {
                let out = self.extra.suite.pro.log_output.trim().to_owned();
                if out.is_empty() {
                    return Task::none();
                }
                let note =
                    format!("Günlükteki şu hatanın nedenini bul ve düzelt:\n```\n{out}\n```");
                self.inject_into_draft(note);
                self.extra.card = None;
                return crate::app::focus();
            }

            // Secret / PII Guard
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

            // Semantic Symbols and web Docs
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
                self.extra.suite.pro.ctx_tab = t.min(super::pages::CONTEXT_SIZE);
                self.extra.suite.pro.wrong.clear();
                self.extra.suite.intel.wrong.clear();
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
                    self.toast(Toast::new("Kod mesaja eklendi.")),
                ]);
            }
            Act::SymExtracted(_, Err(e)) => return self.toast(Toast::error(e)),
            Act::WebUrl(s) => self.extra.suite.pro.web_url = s,
            Act::WebFetch => {
                let url = self.extra.suite.pro.web_url.trim().to_owned();
                if url.is_empty() {
                    return Task::none();
                }
                self.extra.suite.pro.wrong.clear();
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
                self.extra.suite.pro.wrong = e;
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

            // Fleet Broadcast
            Act::FleetCmd(s) => self.extra.suite.pro.fleet_cmd = s,
            Act::FleetRun => {
                let cmd = self.extra.suite.pro.fleet_cmd.trim().to_owned();
                if cmd.is_empty() {
                    return Task::none();
                }
                self.extra.suite.pro.wrong.clear();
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
                self.extra.suite.pro.wrong = e;
            }

            // Docker / Services
            Act::ServicesRefresh => {
                self.extra.suite.pro.wrong.clear();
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
                self.extra.suite.pro.wrong = e;
            }
            // The row belongs to another computer than the one that is open now.
            Act::ServiceOp(..) | Act::ServiceLogs(_)
                if self.extra.suite.pro.services_of.as_ref()
                    != Some(&self.automation_project(self.current())) =>
            {
                return self.pro_act(Act::ServicesRefresh);
            }
            Act::ServiceOp(name, op) => {
                self.extra.suite.pro.wrong.clear();
                self.extra.suite.pro.services_busy = true;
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
            Act::ServiceLogShut => self.extra.suite.pro.service_log.clear(),
            Act::ServiceLogs(name) => {
                self.extra.suite.pro.wrong.clear();
                self.extra.suite.pro.service_log_of = name.clone();
                let n2 = name.clone();
                return self.suite_bridge_v21(
                    json!({"op":"services","action":"logs","name":name}),
                    |v| Ok(v["log"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::docker_logs(&dir, &n2),
                    move |res| here(Act::ServiceLogLoaded(res)),
                );
            }
            Act::ServiceLogLoaded(Ok(log)) => self.extra.suite.pro.service_log = log,
            Act::ServiceLogLoaded(Err(e)) => self.extra.suite.pro.wrong = e,
            Act::ServiceLogSend => {
                let log = self.extra.suite.pro.service_log.trim().to_owned();
                if !log.is_empty() {
                    self.inject_into_draft(format!(
                        "Şu servisin günlüğünü inceleyip hatayı bul:\n```\n{log}\n```"
                    ));
                    self.extra.card = None;
                    return crate::app::focus();
                }
            }

            // Read-Only DB Inspector
            Act::DbTarget(s) => self.extra.suite.pro.db_target = s,
            Act::DbSql(s) => self.extra.suite.pro.db_sql = s,
            Act::DbSchema => {
                let t = self.extra.suite.pro.db_target.clone();
                let t2 = t.clone();
                self.extra.suite.pro.wrong.clear();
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
                self.extra.suite.pro.wrong.clear();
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
                self.extra.suite.pro.wrong = e;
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

            // Surgical Context Pruning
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
                    "Önceki sohbetten seçilmiş {} mesaj. Kaldığımız yerden devam edelim:\n\n{}",
                    kept.len(),
                    kept.join("\n\n")
                );
                if body.len() > crate::composer::MOST {
                    return self.toast(Toast::error(
                        "Kalan mesajlar bir taslağa sığmıyor. Birkaçını daha çıkar.",
                    ));
                }
                let t = self.current();
                let (conn, account) = (t.chat.connection, t.chat.account);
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
                let t = self.tab();
                t.chat.account = account;
                t.draft = iced::widget::text_editor::Content::with_text(&body);
                return Task::batch([
                    opened,
                    self.toast(Toast::new("Taslak hazır. Göndermeden önce gözden geçir.")),
                ]);
            }

            // Tags & Workspaces
            Act::TagInput(s) => self.extra.suite.pro.tag_input = s,
            Act::TagFilter(s) => self.extra.suite.pro.tag_filter = s,
            Act::TagToggle(tag) => {
                if self.chat_key(self.current()).is_none() {
                    let why = "Bu sohbet henüz etiketlenemez. Önce bir mesaj gönder.";
                    return self.toast(Toast::error(why));
                }
                let key = self.current_tag_key();
                let mine = self.current_chat_tags();
                let on = !mine.iter().any(|one| one.eq_ignore_ascii_case(&tag));
                return self.change_tags(|all| all.set_tag(&key, &tag, on));
            }
            Act::TagAddCustom => {
                let tag = self.extra.suite.pro.tag_input.trim().to_owned();
                if tag.is_empty() {
                    return Task::none();
                }
                self.extra.suite.pro.tag_input.clear();
                return self.pro_act(Act::TagToggle(tag));
            }

            // TTS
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

            // Encrypted Backup & Restore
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

    /// The steps of the chain in view, as they are kept.
    fn chain_steps(&self) -> Vec<CustomStep> {
        let steps = self.extra.suite.pipeline.steps.iter();
        let step = |s: &super::automation::PipeStep| CustomStep {
            role: s.role.clone(),
            assistant: s.conn.provider().bin().to_owned(),
            instruction: s.instruction.clone(),
        };
        steps.map(step).collect()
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

    /// Shows the tags as they are now, also those of another window.
    pub(crate) fn load_tags(&mut self) -> Task<Msg> {
        if !crate::platform::keeps() {
            return Task::none();
        }
        match TagStore::load() {
            Ok(all) => self.extra.suite.pro.tags = all,
            Err(why) => return self.toast(Toast::error(why)),
        }
        Task::none()
    }

    /// Changes the tags in their file, or only those of a run that must not write.
    fn change_tags(&mut self, change: impl FnOnce(&mut TagStore)) -> Task<Msg> {
        let tags = &mut self.extra.suite.pro.tags;
        if !crate::platform::keeps() {
            change(tags);
            return Task::none();
        }
        match TagStore::change(change) {
            Ok(all) => *tags = all,
            Err(why) => return self.toast(Toast::error(why)),
        }
        Task::none()
    }

    /// A chat that goes on with another assistant keeps its tags.
    pub(crate) fn tags_along(&mut self, to: &str, from: &str) -> Task<Msg> {
        self.change_tags(|all| all.along(to, from))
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
