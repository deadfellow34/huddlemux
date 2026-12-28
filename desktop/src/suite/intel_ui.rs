//! Zero-token Intelligence & Sandbox Suite modal (`DialogKind::Intel`):
//! #3 Error-to-Fix Recall, #4 Mistake-to-Rule (`AGENTS.md`/`CLAUDE.md`/`GEMINI.md`),
//! #5 Sandbox worktree, #6 Dependency Diff Guard, #9 Orphan Detector,
//! #10 Build Speed Regression, #12 A/B Benchmark Arena, #13 Cross-Repo Graft,
//! #15 Zero-Token Standup, and #16 SSH Clipboard Beam (all local & SSH).
use super::{Act, DialogKind, automation::Project};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    kit::{Look, badge, field, press, press_small},
    lang::text,
    theme::{Ink, colors, mono, surface, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::intelligence::bench;
use iced::{
    Alignment::Center,
    Border, Color,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, Row, button, column, container, row, space},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntelTab {
    #[default]
    Sandbox,
    RulesAndErrors,
    GuardAndBench,
    BridgeAndReport,
}

enum Change {
    Apply(String),
    Remove(String),
    Rule { target: String, rule: String },
    Orphan(String),
}

struct Review {
    project: Project,
    change: Change,
    response: Value,
}

#[derive(Default, PartialEq)]
struct Draft {
    suggested_rule: String,
    rule_text: String,
    rule_target: String,
    error_query: String,
    error_fix_input: String,
}

#[derive(Default)]
pub struct IntelState {
    project: Option<Project>,
    epoch: u64,
    draft: Draft,
    parked: Vec<(Project, Draft)>,
    pub tab: IntelTab,
    pub busy: bool,
    revision: u64,
    review: Option<Review>,
    // #5 Sandbox
    pub sandbox_name: String,
    pub sandboxes: Vec<(String, String, String, usize)>,
    // #9 Orphans
    pub orphans: Vec<(String, u64, String)>,
    // #4 Mistake-to-Rule
    comparison: Option<(Project, Value)>,
    // #3 Error-to-Fix Recall
    pub recalled_fixes: Vec<(String, String, String)>,
    // #6 Dependency Guard
    pub dep_warnings: Vec<(String, String, String, String)>,
    /// How the last look at the packages ended.
    dep_seen: Option<Result<(), String>>,
    // #10 Build Speed
    pub build_note: String,
    pub build_samples: Vec<(String, u64, bool)>,
    // #12 A/B Arena
    pub bench_a: String,
    pub bench_b: String,
    pub bench_summary: String,
    // #13 Cross-Repo Graft
    pub graft_path: String,
    pub graft_preview: String,
    // #15 Standup
    pub standup_hours: u32,
    pub standup_md: String,
    // #16 Clipboard Beam
    pub clip_preview: String,
}

impl IntelState {
    // Keep unsaved text with its originating host, project and SSH generation.
    // All other results, pending actions and previews expire on a switch.
    fn bind(&mut self, project: Project) {
        if self.project.as_ref() == Some(&project) {
            return;
        }
        if let Some(old) = self.project.take()
            && self.draft != Draft::default()
        {
            self.parked.push((old, std::mem::take(&mut self.draft)));
        }
        let draft = self
            .parked
            .iter()
            .position(|(p, _)| *p == project)
            .map(|index| self.parked.swap_remove(index).1)
            .unwrap_or_default();
        *self = Self {
            tab: self.tab,
            project: Some(project),
            epoch: self.epoch.wrapping_add(1),
            revision: self.revision,
            draft,
            parked: std::mem::take(&mut self.parked),
            ..Default::default()
        };
    }
}

impl App {
    pub(crate) fn has_suggested_rule(&self) -> bool {
        let st = &self.extra.suite.intel;
        if st.draft.suggested_rule.is_empty() && st.parked.is_empty() {
            return false;
        }
        let project = self.automation_project(self.current());
        if st.project.as_ref() == Some(&project) {
            return !st.draft.suggested_rule.is_empty();
        }
        st.parked
            .iter()
            .any(|(p, draft)| *p == project && !draft.suggested_rule.is_empty())
    }

    fn intel_call<F>(&self, req: Value, map: F) -> Task<Msg>
    where
        F: Fn(Result<Value, String>) -> IntelAct + Send + 'static,
    {
        let raw = req.to_string();
        let epoch = self.extra.suite.intel.epoch;
        self.suite_bridge(
            req,
            Ok,
            move |dir| {
                if !dir.is_dir() {
                    return Err("Önce bir proje klasörü aç.".into());
                }
                let v = huddlemux_core::json::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                let out = huddlemux_core::intelligence::bridge_dispatch(&dir, &v, true)?;
                serde_json::from_str(&out).map_err(|e| e.to_string())
            },
            move |r| Act::Intel(IntelAct::Response(epoch, Box::new(map(r)))).into(),
        )
    }

    fn intel_preview(&mut self, change: Change) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let st = &mut self.extra.suite.intel;
        if st.busy {
            return Task::none();
        }
        st.revision = st.revision.wrapping_add(1);
        let id = st.revision;
        let req = match &change {
            Change::Apply(name) | Change::Remove(name) => {
                json!({"op":"intel","action":"sandbox_diff","name":name})
            }
            Change::Rule { target, rule } => {
                json!({"op":"intel","action":"rule_preview","target":target,"rule":rule})
            }
            Change::Orphan(path) => json!({"op":"intel","action":"orphan_preview","path":path}),
        };
        st.review = Some(Review {
            project,
            change,
            response: Value::Null,
        });
        self.intel_call(req, move |r| IntelAct::Reviewed(id, r))
    }

    fn intel_confirm(&mut self, id: u64) -> Task<Msg> {
        let st = &mut self.extra.suite.intel;
        if st.busy || st.revision != id {
            return Task::none();
        }
        let Some(review) = st.review.take() else {
            return Task::none();
        };
        if review.project != self.automation_project(self.current())
            || !self.project_writable(&review.project)
        {
            return self.toast(Toast::error(
                "Proje veya yazma izni değişti. Yeniden incele.",
            ));
        }
        let Some(revision) = review.response["revision"]
            .as_str()
            .filter(|s| !s.is_empty())
        else {
            return Task::none();
        };
        self.extra.suite.intel.busy = true;
        match review.change {
            Change::Apply(name) => self.intel_call(
                json!({"op":"intel","action":"sandbox_apply_reviewed","name":name,"revision":revision}),
                IntelAct::SandboxDone),
            Change::Remove(name) => self.intel_call(
                json!({"op":"intel","action":"sandbox_remove_reviewed","name":name,"revision":revision}),
                IntelAct::SandboxDone),
            Change::Rule{target,rule} => self.intel_call(
                json!({"op":"intel","action":"rule_apply_reviewed","target":target,"rule":rule,"revision":revision}),
                move |r| IntelAct::RuleSaved(rule.clone(),r)),
            Change::Orphan(path) => self.intel_call(
                json!({"op":"intel","action":"orphan_remove_reviewed","path":path,"revision":revision}),
                IntelAct::OrphanRemoved),
        }
    }

    pub(crate) fn intel_act(&mut self, act: IntelAct) -> Task<Msg> {
        let project = self.automation_project(self.current());
        self.extra.suite.intel.bind(project);
        match act {
            IntelAct::Response(epoch, reply) => {
                if epoch != self.extra.suite.intel.epoch {
                    return Task::none();
                }
                self.intel_act(*reply)
            }
            IntelAct::Tab(t) => {
                self.extra.suite.intel.tab = t;
                self.extra.suite.intel.review = None;
                self.extra.suite.intel.comparison = None;
                self.extra.suite.intel.sandboxes.clear();
                self.extra.suite.intel.orphans.clear();
                match t {
                    IntelTab::Sandbox => Task::batch([
                        self.intel_act(IntelAct::SandboxRefresh),
                        self.intel_act(IntelAct::OrphansScan),
                    ]),
                    IntelTab::RulesAndErrors => self.intel_act(IntelAct::ErrorRecall),
                    IntelTab::GuardAndBench => Task::batch([
                        self.intel_act(IntelAct::DepsScan),
                        self.intel_act(IntelAct::MetricsLoad),
                    ]),
                    IntelTab::BridgeAndReport => Task::none(),
                }
            }
            IntelAct::SandboxName(s) => {
                self.extra.suite.intel.sandbox_name = s;
                Task::none()
            }
            IntelAct::SandboxRefresh => self.intel_call(
                json!({"op": "intel", "action": "sandbox_list"}),
                IntelAct::SandboxListed,
            ),
            IntelAct::SandboxListed(Ok(v)) => {
                self.extra.suite.intel.sandboxes = v["sandboxes"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|s| {
                                (
                                    s["name"].as_str().unwrap_or_default().to_owned(),
                                    s["path"].as_str().unwrap_or_default().to_owned(),
                                    s["branch"].as_str().unwrap_or_default().to_owned(),
                                    s["changed_files"].as_u64().unwrap_or(0) as usize,
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Task::none()
            }
            IntelAct::SandboxListed(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::SandboxCreate => {
                if self.extra.suite.intel.busy {
                    return Task::none();
                }
                let name = self.extra.suite.intel.sandbox_name.clone();
                self.extra.suite.intel.busy = true;
                self.intel_call(
                    json!({"op": "intel", "action": "sandbox_create", "name": name}),
                    IntelAct::SandboxDone,
                )
            }
            IntelAct::SandboxDiff(name) => self.intel_preview(Change::Apply(name)),
            IntelAct::SandboxRemove(name) => self.intel_preview(Change::Remove(name)),
            IntelAct::CancelReview => {
                self.extra.suite.intel.review = None;
                Task::none()
            }
            IntelAct::Confirm(id) => self.intel_confirm(id),
            IntelAct::Reviewed(id, result) => {
                let current = self.automation_project(self.current());
                let st = &mut self.extra.suite.intel;
                if st.revision != id {
                    return Task::none();
                }
                let Some(review) = st.review.as_mut() else {
                    return Task::none();
                };
                if current != review.project {
                    st.review = None;
                    return Task::none();
                }
                let error = match result {
                    Ok(v) if v["revision"].as_str().is_some_and(|s| !s.is_empty()) => {
                        review.response = v;
                        return Task::none();
                    }
                    Ok(_) => "Güvenli önizleme için uzak Huddlemux sürümünü güncelle.".to_owned(),
                    Err(why) => why,
                };
                st.review = None;
                self.toast(Toast::error(error))
            }
            IntelAct::SandboxDone(Ok(v)) => {
                if v["name"].as_str() == Some(self.extra.suite.intel.sandbox_name.trim()) {
                    self.extra.suite.intel.sandbox_name.clear();
                }
                self.extra.suite.intel.busy = false;
                let msg = v["message"]
                    .as_str()
                    .or_else(|| v["name"].as_str())
                    .unwrap_or("Deneme kopyası güncellendi.")
                    .to_owned();
                Task::batch([
                    self.toast(Toast::new(msg)),
                    self.intel_act(IntelAct::SandboxRefresh),
                ])
            }
            IntelAct::SandboxDone(Err(e)) => {
                self.extra.suite.intel.busy = false;
                self.toast(Toast::error(e))
            }
            IntelAct::OrphansScan => self.intel_call(
                json!({"op": "intel", "action": "orphans"}),
                IntelAct::OrphansLoaded,
            ),
            IntelAct::OrphansLoaded(Ok(v)) => {
                self.extra.suite.intel.orphans = v["orphans"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|o| {
                                (
                                    o["path"].as_str().unwrap_or_default().to_owned(),
                                    o["bytes"].as_u64().unwrap_or(0),
                                    o["reason"].as_str().unwrap_or_default().to_owned(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Task::none()
            }
            IntelAct::OrphansLoaded(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::OrphanRemove(path) => self.intel_preview(Change::Orphan(path)),
            IntelAct::OrphanRemoved(Ok(v)) => {
                self.extra.suite.intel.busy = false;
                let msg = v["message"].as_str().unwrap_or("Temizlendi.").to_owned();
                Task::batch([
                    self.toast(Toast::new(msg)),
                    self.intel_act(IntelAct::OrphansScan),
                ])
            }
            IntelAct::OrphanRemoved(Err(e)) => {
                self.extra.suite.intel.busy = false;
                self.toast(Toast::error(e))
            }
            IntelAct::RuleText(s) => {
                self.extra.suite.intel.draft.rule_text = s;
                Task::none()
            }
            IntelAct::RuleTarget(t) => {
                self.extra.suite.intel.draft.rule_target = t;
                Task::none()
            }
            IntelAct::CompareRules => {
                let project = self.automation_project(self.current());
                self.extra.suite.intel.comparison = None;
                self.intel_call(json!({"op":"intel","action":"rule_compare"}), move |r| {
                    IntelAct::RulesCompared(project.clone(), r)
                })
            }
            IntelAct::RulesCompared(project, result) => {
                if project != self.automation_project(self.current()) {
                    return Task::none();
                }
                match result {
                    Ok(v) => {
                        self.extra.suite.intel.comparison = Some((project, v));
                        Task::none()
                    }
                    Err(why) => self.toast(Toast::error(why)),
                }
            }
            IntelAct::RuleSave => {
                let rule = self.extra.suite.intel.draft.rule_text.trim().to_owned();
                let target = if self.extra.suite.intel.draft.rule_target.is_empty() {
                    "all".to_owned()
                } else {
                    self.extra.suite.intel.draft.rule_target.clone()
                };
                if rule.is_empty() {
                    return Task::none();
                }
                self.intel_preview(Change::Rule { target, rule })
            }
            IntelAct::RuleSaved(rule, Ok(v)) => {
                let st = &mut self.extra.suite.intel;
                st.busy = false;
                st.comparison = None;
                if st.draft.rule_text.trim() == rule {
                    st.draft.rule_text.clear();
                }
                if st.draft.suggested_rule.trim() == rule {
                    st.draft.suggested_rule.clear();
                }
                let files: Vec<&str> = v["files"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
                    .unwrap_or_default();
                self.toast(Toast::new(format!("Kural eklendi: {}", files.join(", "))))
            }
            IntelAct::RuleSaved(_, Err(e)) => {
                self.extra.suite.intel.busy = false;
                self.toast(Toast::error(e))
            }
            IntelAct::ErrorQuery(s) => {
                self.extra.suite.intel.draft.error_query = s;
                Task::none()
            }
            IntelAct::ErrorFixInput(s) => {
                self.extra.suite.intel.draft.error_fix_input = s;
                Task::none()
            }
            IntelAct::ErrorRecall => {
                let q = self.extra.suite.intel.draft.error_query.clone();
                self.intel_call(
                    json!({"op": "intel", "action": "error_recall", "query": q}),
                    IntelAct::ErrorRecalled,
                )
            }
            IntelAct::ErrorRecord => {
                let err = self.extra.suite.intel.draft.error_query.clone();
                let fix = std::mem::take(&mut self.extra.suite.intel.draft.error_fix_input);
                self.intel_call(
                    json!({"op": "intel", "action": "error_record", "error": err, "fix": fix, "files": ""}),
                    IntelAct::ErrorRecalled,
                )
            }
            IntelAct::ErrorRecalled(Ok(v)) => {
                self.extra.suite.intel.recalled_fixes = v["items"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|it| {
                                (
                                    it["fingerprint"].as_str().unwrap_or_default().to_owned(),
                                    it["fix_summary"].as_str().unwrap_or_default().to_owned(),
                                    it["repo"].as_str().unwrap_or_default().to_owned(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Task::none()
            }
            IntelAct::ErrorRecalled(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::DepsScan => self.intel_call(
                json!({"op": "intel", "action": "deps"}),
                IntelAct::DepsLoaded,
            ),
            IntelAct::DepsLoaded(Ok(v)) => {
                self.extra.suite.intel.dep_seen = Some(Ok(()));
                self.extra.suite.intel.dep_warnings = v["warnings"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|w| {
                                (
                                    w["file"].as_str().unwrap_or_default().to_owned(),
                                    w["package"].as_str().unwrap_or_default().to_owned(),
                                    w["severity"].as_str().unwrap_or_default().to_owned(),
                                    w["reason"].as_str().unwrap_or_default().to_owned(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Task::none()
            }
            IntelAct::DepsLoaded(Err(e)) => {
                self.extra.suite.intel.dep_warnings.clear();
                self.extra.suite.intel.dep_seen = Some(Err(e));
                Task::none()
            }
            IntelAct::MetricsLoad => self.intel_call(
                json!({"op": "intel", "action": "metrics"}),
                IntelAct::MetricsLoaded,
            ),
            IntelAct::MetricsLoaded(Ok(v)) => {
                self.extra.suite.intel.build_note =
                    v["note"].as_str().unwrap_or_default().to_owned();
                self.extra.suite.intel.build_samples = v["samples"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|s| {
                                (
                                    s["command"].as_str().unwrap_or_default().to_owned(),
                                    s["duration_ms"].as_u64().unwrap_or(0),
                                    s["ok"] == true,
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Task::none()
            }
            IntelAct::MetricsLoaded(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::BenchA(s) => {
                self.extra.suite.intel.bench_a = s;
                Task::none()
            }
            IntelAct::BenchB(s) => {
                self.extra.suite.intel.bench_b = s;
                Task::none()
            }
            IntelAct::BenchRun => {
                let a = self.extra.suite.intel.bench_a.clone();
                let b = self.extra.suite.intel.bench_b.clone();
                self.extra.suite.intel.busy = true;
                self.intel_call(
                    json!({"op": "intel", "action": "bench", "a": a, "b": b, "runs": bench::ROUNDS}),
                    IntelAct::BenchDone,
                )
            }
            IntelAct::BenchDone(Ok(v)) => {
                self.extra.suite.intel.busy = false;
                let win = v["winner"].as_str().unwrap_or_default();
                let a_avg = v["a"]["avg_ms"].as_u64().unwrap_or(0);
                let b_avg = v["b"]["avg_ms"].as_u64().unwrap_or(0);
                let same = if v["same_output"] == true {
                    "Çıktılar aynı"
                } else {
                    "Çıktılar farklı"
                };
                self.extra.suite.intel.bench_summary =
                    format!("{win} · A: {a_avg}ms · B: {b_avg}ms · {same}");
                Task::none()
            }
            IntelAct::BenchDone(Err(e)) => {
                self.extra.suite.intel.busy = false;
                self.toast(Toast::error(e))
            }
            IntelAct::GraftPath(s) => {
                self.extra.suite.intel.graft_path = s;
                Task::none()
            }
            IntelAct::GraftRead => {
                let path = self.extra.suite.intel.graft_path.clone();
                self.intel_call(
                    json!({"op": "intel", "action": "graft", "path": path, "lines": 80}),
                    IntelAct::GraftLoaded,
                )
            }
            IntelAct::GraftLoaded(Ok(v)) => {
                self.extra.suite.intel.graft_preview =
                    v["content"].as_str().unwrap_or_default().to_owned();
                Task::none()
            }
            IntelAct::GraftLoaded(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::GraftInsert => {
                let snippet = self.extra.suite.intel.graft_preview.clone();
                if snippet.is_empty() {
                    return Task::none();
                }
                self.extra.card = None;
                let msg = format!("```\n{snippet}\n```");
                self.add_to_message(&msg)
            }
            IntelAct::StandupHours(h) => {
                self.extra.suite.intel.standup_hours = h;
                self.intel_act(IntelAct::StandupBuild)
            }
            IntelAct::StandupBuild => {
                let h = if self.extra.suite.intel.standup_hours == 0 {
                    24
                } else {
                    self.extra.suite.intel.standup_hours
                };
                self.intel_call(
                    json!({"op": "intel", "action": "standup", "hours": h}),
                    IntelAct::StandupLoaded,
                )
            }
            IntelAct::StandupLoaded(Ok(v)) => {
                self.extra.suite.intel.standup_md =
                    v["markdown"].as_str().unwrap_or_default().to_owned();
                Task::none()
            }
            IntelAct::StandupLoaded(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::StandupCopy => {
                let md = self.extra.suite.intel.standup_md.clone();
                if md.is_empty() {
                    return Task::none();
                }
                Task::batch([
                    iced::clipboard::write(md),
                    self.toast(Toast::new("Günlük rapor panoya kopyalandı.")),
                ])
            }
            IntelAct::ClipPull => self.intel_call(
                json!({"op": "intel", "action": "clip_get"}),
                IntelAct::ClipPulled,
            ),
            IntelAct::ClipPulled(Ok(v)) => {
                let text = v["text"].as_str().unwrap_or_default().to_owned();
                self.extra.suite.intel.clip_preview = text.chars().take(400).collect();
                let told = if v["cut"] == true {
                    let size = text.len() / 1024;
                    Toast::error(format!(
                        "Uzak panonun yalnızca ilk {size} KB’ı çekildi. Devamı burada yok."
                    ))
                } else {
                    Toast::new("Uzak pano bu bilgisayara çekildi.")
                };
                Task::batch([iced::clipboard::write(text), self.toast(told)])
            }
            IntelAct::ClipPulled(Err(e)) => self.toast(Toast::error(e)),
            // Both sides of a local chat have the same clipboard.
            IntelAct::ClipPush if self.is_far() => {
                let epoch = self.extra.suite.intel.epoch;
                iced::clipboard::read().map(move |text| {
                    let read = IntelAct::ClipRead(text.unwrap_or_default());
                    Act::Intel(IntelAct::Response(epoch, Box::new(read))).into()
                })
            }
            IntelAct::ClipPush => Task::none(),
            IntelAct::ClipRead(text) if text.is_empty() => {
                self.toast(Toast::error("Panoda metin yok."))
            }
            IntelAct::ClipRead(text) => {
                self.extra.suite.intel.clip_preview = text.chars().take(400).collect();
                self.intel_call(
                    json!({"op": "intel", "action": "clip_set", "text": text}),
                    IntelAct::ClipPushed,
                )
            }
            IntelAct::ClipPushed(Ok(_)) => {
                self.toast(Toast::new("Pano uzak bilgisayara ışınlandı."))
            }
            IntelAct::ClipPushed(Err(e)) => self.toast(Toast::error(e)),
            IntelAct::OpenSuggestedRule => {
                let rule = self.extra.suite.intel.draft.suggested_rule.clone();
                if rule.is_empty() {
                    return Task::none();
                }
                self.extra.suite.intel.draft.rule_text = rule;
                self.extra.suite.intel.draft.rule_target = "all".into();
                self.extra.suite.intel.tab = IntelTab::RulesAndErrors;
                self.suite_act(Act::Open(DialogKind::Intel))
            }
        }
    }

    /// Detects rule/correction hints when the user sends a prompt (0 LLM tokens).
    pub(crate) fn maybe_suggest_rule(&mut self, prompt: &str) {
        if let Some(hint) = huddlemux_core::intelligence::detect_rule_hint(prompt) {
            let project = self.automation_project(self.current());
            self.extra.suite.intel.bind(project);
            self.extra.suite.intel.draft.suggested_rule = hint;
        }
    }

    fn intel_review<'a>(&'a self, review: &'a Review, c: Ink) -> El<'a> {
        let value = &review.response;
        let mut body = column![small(&review.project.dir, c.muted)];
        let changed = value["changed"].as_bool() == Some(true);
        let (title, action, look, enabled) = match &review.change {
            Change::Apply(name) | Change::Remove(name) => {
                body = body.push(
                    text(format!("sandbox/{name}"))
                        .font(mono())
                        .size(13)
                        .color(c.fg),
                );
                if !value.is_null() {
                    body = body.push(small(
                        format!(
                            "Commit edilen {} · Bekleyen {} · Yeni {}",
                            value["committed"], value["pending"], value["new"]
                        ),
                        c.muted,
                    ));
                }
                if matches!(review.change, Change::Remove(_)) {
                    body = body.push(small("Yalnızca temiz çalışma ağacı kaldırılır. Commit’ler kurtarma için dalda kalır.", c.fg));
                    ("Çalışma ağacını kaldır", "Kaldır", Look::Danger, true)
                } else {
                    (
                        "Değişiklikleri incele",
                        "Ana projeye uygula",
                        Look::Primary,
                        changed,
                    )
                }
            }
            Change::Rule { .. } => {
                if !value.is_null() && !changed {
                    body = body.push(small("Kural seçili dosyalarda zaten var.", c.muted));
                }
                ("Kuralı incele", "Kuralı ekle", Look::Primary, changed)
            }
            Change::Orphan(path) => {
                body = body
                    .push(text(path).font(mono()).size(13).color(c.fg))
                    .push(small(
                        "Takip edilmeyen bu dosya kalıcı olarak silinecek.",
                        c.fg,
                    ));
                ("Dosyayı sil", "Sil", Look::Danger, true)
            }
        };
        if value.is_null() {
            body = body.push(small("Önizleme hazırlanıyor…", c.muted));
        } else if let Some(diff) = value["diff"].as_str().filter(|s| !s.is_empty()) {
            body = body.push(
                iced_selection::text(diff)
                    .size(12.)
                    .font(mono())
                    .style(crate::kit::ink(c.fg)),
            );
        }
        let can_write = self.project_writable(&review.project)
            && self.automation_project(self.current()) == review.project;
        if !can_write {
            body = body.push(small("Proje değişti veya yazma izni kapalı.", c.copper));
        }
        let confirm = enabled && can_write && !value.is_null();
        let leave = Msg::from(Act::Intel(IntelAct::CancelReview));
        self.dialog(
            Dialog {
                sign: glyph("tools", c.copper, 18.),
                title: title.into(),
                body,
                bar: row![
                    press("Vazgeç", Look::Outline, Some(leave.clone())),
                    press(
                        action,
                        look,
                        confirm.then(|| Act::Intel(IntelAct::Confirm(
                            self.extra.suite.intel.revision
                        ))
                        .into())
                    )
                ],
                width: 740.,
                leave,
            },
            c,
        )
    }

    pub(super) fn intel_dialog(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        if let Some(review) = &st.review {
            return self.intel_review(review, c);
        }
        let tabs = [
            (IntelTab::Sandbox, "Deneme kopyaları"),
            (IntelTab::RulesAndErrors, "Kural & Hata Hafızası"),
            (IntelTab::GuardAndBench, "Paket, Hız & A/B"),
            (IntelTab::BridgeAndReport, "Kod Nakli, Rapor & Pano"),
        ];
        let tab_bar = Row::with_children(
            tabs.into_iter()
                .map(|(t, label)| {
                    let on = st.tab == t;
                    El::from(
                        button(
                            text(label)
                                .size(12)
                                .font(weight(if on { Weight::Semibold } else { Weight::Normal }))
                                .color(if on { c.fg } else { c.muted }),
                        )
                        .padding([5, 10])
                        .style(move |theme, status| {
                            let c = colors(theme);
                            let hot =
                                matches!(status, button::Status::Hovered | button::Status::Pressed);
                            button::Style {
                                background: Some(
                                    if on {
                                        c.layer
                                    } else if hot {
                                        c.active
                                    } else {
                                        Color::TRANSPARENT
                                    }
                                    .into(),
                                ),
                                text_color: if on { c.fg } else { c.muted },
                                border: Border::default().rounded(7.).width(1).color(if on {
                                    c.strong
                                } else {
                                    Color::TRANSPARENT
                                }),
                                ..Default::default()
                            }
                        })
                        .on_press(Act::Intel(IntelAct::Tab(t)).into()),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .spacing(4)
        .wrap()
        .vertical_spacing(4);

        let body: El<'_> = match st.tab {
            IntelTab::Sandbox => self.intel_sandbox_view(c),
            IntelTab::RulesAndErrors => self.intel_rules_view(c),
            IntelTab::GuardAndBench => self.intel_guard_view(c),
            IntelTab::BridgeAndReport => self.intel_bridge_view(c),
        };

        let leave = Msg::from(crate::extra::Act::Leave);
        self.dialog(
            Dialog {
                sign: glyph("tools", c.copper, 18.),
                title: super::DialogKind::Intel.title().into(),
                body: column![
                    container(tab_bar)
                        .padding(4)
                        .width(Fill)
                        .style(move |_| surface(c.sunken, c.line(), 9.)),
                    body
                ],
                bar: row![press("Kapat", Look::Outline, Some(leave.clone()))],
                width: 740.,
                leave,
            },
            c,
        )
    }

    fn intel_sandbox_view(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        let name_in = field("Deneme kopyasının adı (ör. deneme-ui)", &st.sandbox_name)
            .on_input(|s| Act::Intel(IntelAct::SandboxName(s)).into())
            .on_submit(Act::Intel(IntelAct::SandboxCreate).into());
        let create_btn = press(
            "Kopya oluştur",
            Look::Primary,
            (!st.busy).then(|| Act::Intel(IntelAct::SandboxCreate).into()),
        );
        let mut sb_col = Column::new().spacing(8);
        sb_col = sb_col
            .push(text("Deneme kopyaları (Git çalışma ağacı)").size(13.5).font(weight(Weight::Semibold)).color(c.fg))
            .push(small("Ayrı bir Git dalında dene. Commit’leri, bekleyen ve yeni dosyaları ana projeye aktarmadan önce incele.", c.muted))
            .push(row![name_in, create_btn].spacing(8).align_y(Center));
        for (name, path, branch, changed) in &st.sandboxes {
            sb_col = sb_col.push(
                container(
                    row![
                        column![
                            row![
                                text(name)
                                    .size(13)
                                    .font(weight(Weight::Semibold))
                                    .color(c.fg),
                                badge(branch.clone(), c.copper),
                                badge(format!("{changed} değişiklik"), c.muted),
                            ]
                            .spacing(6)
                            .align_y(Center),
                            small(path, c.muted),
                        ]
                        .spacing(2)
                        .width(Fill),
                        press_small(
                            "Farkı incele",
                            Look::Outline,
                            (!st.busy)
                                .then(|| Act::Intel(IntelAct::SandboxDiff(name.clone())).into())
                        ),
                        press_small(
                            "Kaldır",
                            Look::Danger,
                            (!st.busy)
                                .then(|| Act::Intel(IntelAct::SandboxRemove(name.clone())).into())
                        ),
                    ]
                    .spacing(6)
                    .align_y(Center),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 8.)),
            );
        }
        // #9 Orphan detector
        let mut orp_col = Column::new().spacing(6);
        orp_col = orp_col.push(
            row![
                text("Artık & geçici dosya avcısı")
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                space().width(Fill),
                press_small(
                    "Tara",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::OrphansScan).into())
                ),
            ]
            .align_y(Center),
        );
        if st.orphans.is_empty() {
            orp_col = orp_col.push(small(
                "Takip edilmeyen artık veya boş geçici dosya bulunamadı.",
                c.muted,
            ));
        } else {
            for (path, bytes, reason) in &st.orphans {
                orp_col = orp_col.push(
                    row![
                        column![
                            text(path).size(12.5).font(mono()).color(c.fg),
                            small(format!("{reason} · {bytes} B"), c.muted),
                        ]
                        .width(Fill),
                        press_small(
                            "Sil",
                            Look::Danger,
                            Some(Act::Intel(IntelAct::OrphanRemove(path.clone())).into())
                        ),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }
        column![
            container(sb_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
            container(orp_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
        ]
        .spacing(12)
        .into()
    }

    fn intel_rules_view(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        let cur_target = if st.draft.rule_target.is_empty() {
            "all"
        } else {
            st.draft.rule_target.as_str()
        };
        let targets = [
            ("all", "Tümü (AGENTS + CLAUDE + GEMINI)"),
            ("agents", "AGENTS.md (Codex/Paylaşılan)"),
            ("claude", "CLAUDE.md"),
            ("gemini", "GEMINI.md"),
        ];
        let target_row = Row::with_children(
            targets
                .into_iter()
                .map(|(k, lbl)| {
                    let on = cur_target == k;
                    El::from(press_small(
                        lbl,
                        if on { Look::Primary } else { Look::Outline },
                        Some(Act::Intel(IntelAct::RuleTarget(k.to_owned())).into()),
                    ))
                })
                .collect::<Vec<_>>(),
        )
        .spacing(6)
        .wrap()
        .vertical_spacing(6);

        let rule_in = field(
            "Örn: Her zaman pnpm kullan, asla unwrap yazma",
            &st.draft.rule_text,
        )
        .on_input(|s| Act::Intel(IntelAct::RuleText(s)).into())
        .on_submit(Act::Intel(IntelAct::RuleSave).into());
        let mut comparison = column![
            row![
                small("Paket yöneticisi, test komutu ve çalışma dizini", c.muted),
                space().width(Fill),
                press_small(
                    "Kuralları karşılaştır",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::CompareRules).into())
                )
            ]
            .spacing(8)
            .align_y(Center)
        ]
        .spacing(6);
        if let Some((project, v)) = &st.comparison
            && *project == self.automation_project(self.current())
            && let Some(findings) = v["findings"].as_array()
        {
            if findings.is_empty() {
                let note = if v["checked"].as_u64().unwrap_or(0) < 2 {
                    "Karşılaştırmak için en az iki talimat dosyası gerekiyor."
                } else {
                    "Açıkça belirtilen ayarlarda fark bulunamadı."
                };
                comparison = comparison.push(small(note, c.muted));
            }
            for item in findings {
                let title = match item["kind"].as_str() {
                    Some("manager") => "Paket yöneticisi farkı",
                    Some("test") => "Test komutu farkı",
                    Some("cwd") => "Çalışma dizini farkı",
                    _ => continue,
                };
                comparison = comparison.push(
                    row![
                        small(title, c.copper),
                        small(item["sources"].as_str().unwrap_or_default(), c.fg)
                    ]
                    .spacing(8)
                    .wrap(),
                );
            }
        }
        let rule_card = container(
            column![
                text("Düzeltmeden Kural Çıkarıcı (CLAUDE.md / AGENTS.md / GEMINI.md)")
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                small(
                    "Seçili dosyalara eklenecek satırları kaydetmeden önce incele.",
                    c.muted
                ),
                target_row,
                row![
                    rule_in,
                    press(
                        "Kuralı incele",
                        Look::Primary,
                        (!st.busy && !st.draft.rule_text.trim().is_empty())
                            .then(|| Act::Intel(IntelAct::RuleSave).into())
                    )
                ]
                .spacing(8)
                .align_y(Center),
                comparison,
            ]
            .spacing(8),
        )
        .padding([12, 14])
        .width(Fill)
        .style(move |_| surface(c.sunken, c.line(), 10.));

        // #3 Error-to-Fix Recall
        let eq = field(
            "Hata metni veya kodu ara (ör. E0308, TypeError)",
            &st.draft.error_query,
        )
        .on_input(|s| Act::Intel(IntelAct::ErrorQuery(s)).into())
        .on_submit(Act::Intel(IntelAct::ErrorRecall).into());
        let ef = field(
            "Çözüm özeti kaydet (isteğe bağlı)",
            &st.draft.error_fix_input,
        )
        .on_input(|s| Act::Intel(IntelAct::ErrorFixInput(s)).into());
        let mut err_col = column![
            text("Yerel Hata Parmak İzi Hafızası")
                .size(13.5)
                .font(weight(Weight::Semibold))
                .color(c.fg),
            small(
                "Daha önce çözdüğün hataları 0 tokenla anında hatırlar.",
                c.muted
            ),
            row![
                eq,
                press_small(
                    "Ara",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::ErrorRecall).into())
                ),
            ]
            .spacing(8)
            .align_y(Center),
            row![
                ef,
                press_small(
                    "Çözümü kaydet",
                    Look::Primary,
                    (!st.draft.error_query.trim().is_empty()
                        && !st.draft.error_fix_input.trim().is_empty())
                    .then(|| Act::Intel(IntelAct::ErrorRecord).into())
                ),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(8);
        for (fp, fix, repo) in &st.recalled_fixes {
            err_col = err_col.push(
                container(
                    column![
                        row![
                            small(fp, c.copper),
                            space().width(Fill),
                            badge(repo.clone(), c.muted)
                        ]
                        .align_y(Center),
                        text(fix).size(12.5).color(c.fg),
                    ]
                    .spacing(3),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 8.)),
            );
        }
        column![
            rule_card,
            container(err_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
        ]
        .spacing(12)
        .into()
    }

    fn intel_guard_view(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        // #6 Dependency Guard
        let mut dep_col = Column::new().spacing(6);
        dep_col = dep_col.push(
            row![
                text("Paket & Tedarik Zinciri Diff Kalkanı")
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                space().width(Fill),
                press_small(
                    "Diff tara",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::DepsScan).into())
                ),
            ]
            .align_y(Center),
        );
        if st.dep_warnings.is_empty() {
            dep_col = dep_col.push(match &st.dep_seen {
                None => small("Taranıyor…", c.muted),
                Some(Err(why)) => small(format!("Taranamadı: {why}"), c.red),
                Some(Ok(())) => small(
                    "Son commit’ten beri Cargo.toml, package.json, pyproject.toml, requirements.txt ve go.mod dosyalarına yeni paket eklenmedi.",
                    c.muted,
                ),
            });
        } else {
            for (file, pkg, sev, reason) in &st.dep_warnings {
                let tone = match sev.as_str() {
                    "high" => c.red,
                    "med" => c.gold,
                    _ => c.mint,
                };
                dep_col = dep_col.push(
                    row![
                        badge(pkg.clone(), tone),
                        small(format!("{file} · {reason}"), c.fg),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }

        // #10 Build speed regression
        let mut met_col = Column::new().spacing(6);
        met_col = met_col.push(
            row![
                text("Derleme & Test Hız Takibi")
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                space().width(Fill),
                press_small(
                    "Yenile",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::MetricsLoad).into())
                ),
            ]
            .align_y(Center),
        );
        if !st.build_note.is_empty() {
            met_col = met_col.push(badge(st.build_note.clone(), c.red));
        }
        if st.build_samples.is_empty() {
            met_col = met_col.push(small(
                "Henüz doğrulama/derleme ölçümü kaydedilmedi.",
                c.muted,
            ));
        } else {
            for (cmd, ms, ok) in st.build_samples.iter().take(6) {
                met_col = met_col.push(
                    row![
                        badge(
                            if *ok { "OK" } else { "HATA" },
                            if *ok { c.mint } else { c.red }
                        ),
                        text(cmd).size(12).font(mono()).color(c.fg),
                        space().width(Fill),
                        small(format!("{:.2}sn", *ms as f64 / 1000.0), c.muted),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }

        // #12 A/B Arena
        let a_in = field("Komut A (ör. cargo test --lib foo)", &st.bench_a)
            .on_input(|s| Act::Intel(IntelAct::BenchA(s)).into());
        let b_in = field("Komut B (ör. cargo test --lib bar)", &st.bench_b)
            .on_input(|s| Act::Intel(IntelAct::BenchB(s)).into());
        let bench_col = column![
            text("Yerel A/B Hız & Çıktı Arenası")
                .size(13.5)
                .font(weight(Weight::Semibold))
                .color(c.fg),
            small(
                "İki komutu aynı ortamda yarıştırır, ortalama süre (ms) ve çıktı farkını ölçer.",
                c.muted
            ),
            row![a_in, b_in].spacing(8),
            row![
                press(
                    "Yarıştır (3 tur)",
                    Look::Primary,
                    (!st.busy && !st.bench_a.trim().is_empty() && !st.bench_b.trim().is_empty())
                        .then(|| Act::Intel(IntelAct::BenchRun).into())
                ),
                (!st.bench_summary.is_empty()).then(|| badge(st.bench_summary.clone(), c.copper)),
            ]
            .spacing(10)
            .align_y(Center),
        ]
        .spacing(8);

        column![
            container(dep_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
            container(met_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
            container(bench_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
        ]
        .spacing(12)
        .into()
    }

    fn intel_bridge_view(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        // #13 Cross-Repo Reference Graft
        let gp = field(
            "Tam dosya veya klasör yolu (yerel ya da SSH)",
            &st.graft_path,
        )
        .on_input(|s| Act::Intel(IntelAct::GraftPath(s)).into())
        .on_submit(Act::Intel(IntelAct::GraftRead).into());
        let mut graft_col = column![
            text("Çapraz Proje Kod Nakli")
                .size(13.5)
                .font(weight(Weight::Semibold))
                .color(c.fg),
            small(
                "Başka bir projedeki dosya/klasör özetini salt-okunur çekip sohbet kutusuna ekler.",
                c.muted
            ),
            row![
                gp,
                press_small(
                    "Oku",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::GraftRead).into())
                ),
                (!st.graft_preview.is_empty()).then(|| press_small(
                    "Sohbete ekle",
                    Look::Primary,
                    Some(Act::Intel(IntelAct::GraftInsert).into())
                )),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(8);
        if !st.graft_preview.is_empty() {
            graft_col = graft_col.push(
                container(
                    iced_selection::text(&st.graft_preview)
                        .size(11.5)
                        .font(mono())
                        .style(crate::kit::ink(c.fg)),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 8.)),
            );
        }

        // #15 Zero-Token Standup
        let mut rep_col = column![
            row![
                text("Günlük Rapor / Changelog")
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                space().width(Fill),
                press_small(
                    "Son 24 sa",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::StandupHours(24)).into())
                ),
                press_small(
                    "Son 7 gün",
                    Look::Outline,
                    Some(Act::Intel(IntelAct::StandupHours(168)).into())
                ),
                (!st.standup_md.is_empty()).then(|| press_small(
                    "Kopyala",
                    Look::Primary,
                    Some(Act::Intel(IntelAct::StandupCopy).into())
                )),
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(8);
        if !st.standup_md.is_empty() {
            rep_col = rep_col.push(
                container(
                    iced_selection::text(&st.standup_md)
                        .size(11.5)
                        .font(mono())
                        .style(crate::kit::ink(c.fg)),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 8.)),
            );
        }

        // #16 SSH Clipboard Beam
        let far = self.is_far();
        let mut clip_col = column![
            text("SSH Pano Işınlayıcı").size(13.5).font(weight(Weight::Semibold)).color(c.fg),
            small("Windows panonu doğrudan uzak Mac/Linux sistem panosuna (pbcopy/xclip) gönder veya tersini çek.", c.muted),
            row![
                press("Uzak panoya gönder", Look::Primary, far.then(|| Act::Intel(IntelAct::ClipPush).into())),
                press("Uzak panodan çek", Look::Outline, far.then(|| Act::Intel(IntelAct::ClipPull).into())),
            ].spacing(8).align_y(Center),
        ].spacing(8);
        if !far {
            clip_col = clip_col.push(small("Önce SSH ile bağlı bir sohbet aç.", c.muted));
        }
        if !st.clip_preview.is_empty() {
            clip_col = clip_col.push(small(format!("Önizleme: {}", st.clip_preview), c.muted));
        }

        column![
            container(graft_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
            container(rep_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
            container(clip_col)
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.)),
        ]
        .spacing(12)
        .into()
    }
}

#[derive(Clone, Debug)]
pub enum IntelAct {
    Response(u64, Box<IntelAct>),
    Tab(IntelTab),
    SandboxName(String),
    SandboxRefresh,
    SandboxListed(Result<Value, String>),
    SandboxCreate,
    SandboxDiff(String),
    Reviewed(u64, Result<Value, String>),
    Confirm(u64),
    CancelReview,
    SandboxRemove(String),
    SandboxDone(Result<Value, String>),
    OrphansScan,
    OrphansLoaded(Result<Value, String>),
    OrphanRemove(String),
    OrphanRemoved(Result<Value, String>),
    RuleText(String),
    RuleTarget(String),
    RuleSave,
    CompareRules,
    RulesCompared(Project, Result<Value, String>),
    RuleSaved(String, Result<Value, String>),
    ErrorQuery(String),
    ErrorFixInput(String),
    ErrorRecall,
    ErrorRecord,
    ErrorRecalled(Result<Value, String>),
    DepsScan,
    DepsLoaded(Result<Value, String>),
    MetricsLoad,
    MetricsLoaded(Result<Value, String>),
    BenchA(String),
    BenchB(String),
    BenchRun,
    BenchDone(Result<Value, String>),
    GraftPath(String),
    GraftRead,
    GraftLoaded(Result<Value, String>),
    GraftInsert,
    StandupHours(u32),
    StandupBuild,
    StandupLoaded(Result<Value, String>),
    StandupCopy,
    ClipPull,
    ClipPulled(Result<Value, String>),
    ClipPush,
    /// What the clipboard of this computer holds.
    ClipRead(String),
    ClipPushed(Result<Value, String>),
    OpenSuggestedRule,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        extra,
        testing::{Window, run},
    };
    use std::fs;

    fn act(a: &mut App, action: IntelAct) {
        let task = a.intel_act(action);
        run(a, task, |m| {
            matches!(m, Msg::Extra(extra::Act::Suite(Act::Intel(_))))
        });
    }

    #[test]
    fn rule_edit_previews_then_rechecks_the_project_and_file_before_saving() {
        let dir = std::env::temp_dir().join(format!("hmx-rule-ui-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("AGENTS.md");
        let (mut a, _) = App::new();
        a.tab().chat.cwd = dir.clone();
        a.extra.card = Some(extra::Card::Suite(DialogKind::Intel));
        a.extra.suite.intel.tab = IntelTab::RulesAndErrors;
        act(&mut a, IntelAct::RuleText("Use pnpm".into()));
        act(&mut a, IntelAct::RuleTarget("agents".into()));
        act(&mut a, IntelAct::RuleSave);
        assert!(!file.exists());
        assert!(Window::new().texts(&a).iter().any(|s| s == "Kuralı ekle"));
        let revision = a.extra.suite.intel.revision;
        a.tab().chat.cwd = dir.join("elsewhere");
        act(&mut a, IntelAct::Confirm(revision));
        assert!(!a.extra.suite.intel.busy && !file.exists());
        a.tab().chat.cwd = dir.clone();
        act(&mut a, IntelAct::RuleSave);
        fs::write(&file, "preserve").unwrap();
        let revision = a.extra.suite.intel.revision;
        act(&mut a, IntelAct::Confirm(revision));
        assert_eq!(a.extra.suite.intel.draft.rule_text, "Use pnpm");
        assert_eq!(fs::read_to_string(&file).unwrap(), "preserve");
        act(&mut a, IntelAct::RuleSave);
        let revision = a.extra.suite.intel.revision;
        act(&mut a, IntelAct::Confirm(revision));
        assert!(a.extra.suite.intel.draft.rule_text.is_empty());
        assert!(fs::read_to_string(&file).unwrap().ends_with("- Use pnpm\n"));
        fs::write(dir.join("CLAUDE.md"), "Use npm").unwrap();
        act(&mut a, IntelAct::CompareRules);
        assert!(
            Window::new()
                .texts(&a)
                .iter()
                .any(|s| s.contains("CLAUDE.md:1 (npm)"))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_error_and_rule_drafts_never_cross_an_ssh_switch() {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = std::env::temp_dir();
        a.maybe_suggest_rule("Always use pnpm for this local project");
        assert!(a.has_suggested_rule());
        let _ = a.intel_act(IntelAct::ErrorQuery("local secret".into()));
        let _ = a.intel_act(IntelAct::ErrorFixInput("private fix".into()));
        let _ = a.intel_act(IntelAct::RuleText("private rule".into()));
        let old = a.extra.suite.intel.epoch;
        let local = a.active;
        a.far("Ofis", std::env::temp_dir());
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        a.ssh
            .links
            .get_mut(&space)
            .unwrap()
            .features
            .push("v20".into());
        let heard = a.far_tells_back(|_| json!({"items":[]}));
        assert!(!a.has_suggested_rule());
        act(&mut a, IntelAct::Tab(IntelTab::RulesAndErrors));
        assert!(
            heard
                .lock()
                .unwrap()
                .iter()
                .any(|v| v["action"] == "error_recall" && v["query"] == "")
        );
        let _ = a.intel_act(IntelAct::OpenSuggestedRule);
        assert!(a.extra.suite.intel.draft == Draft::default());
        for late in [
            IntelAct::SandboxListed(Ok(json!({"sandboxes":[{"name":"private"}]}))),
            IntelAct::OrphansLoaded(Ok(json!({"orphans":[{"path":"private"}]}))),
            IntelAct::ErrorRecalled(Ok(json!({"items":[{"fingerprint":"private"}]}))),
        ] {
            let _ = a.intel_act(IntelAct::Response(old, Box::new(late)));
        }
        let state = &a.extra.suite.intel;
        assert!(
            state.sandboxes.is_empty()
                && state.orphans.is_empty()
                && state.recalled_fixes.is_empty()
        );
        a.active = local;
        assert!(a.has_suggested_rule());
        let _ = a.intel_act(IntelAct::Tab(IntelTab::RulesAndErrors));
        let restored = &a.extra.suite.intel.draft;
        assert_eq!(restored.rule_text, "private rule");
        assert_eq!(restored.error_query, "local secret");
        assert_eq!(restored.error_fix_input, "private fix");
    }

    #[test]
    fn removal_needs_a_matching_preview_and_explicit_confirmation() {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = std::env::temp_dir();
        a.extra.card = Some(extra::Card::Suite(DialogKind::Intel));
        let _ = a.intel_act(IntelAct::SandboxRemove("example".into()));
        assert!(!a.extra.suite.intel.busy);
        let id = a.extra.suite.intel.revision;
        let _ = a.intel_act(IntelAct::Reviewed(
            id,
            Ok(json!({"revision":"test","committed":1,"pending":0,"new":0})),
        ));
        assert!(
            Window::new()
                .texts(&a)
                .iter()
                .any(|s| s == "Çalışma ağacını kaldır")
        );
        let _ = a.intel_act(IntelAct::CancelReview);
        let _ = a.intel_act(IntelAct::Confirm(id));
        assert!(!a.extra.suite.intel.busy && a.extra.suite.intel.review.is_none());
    }
}
