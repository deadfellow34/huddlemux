//! What the small tools of a project do without an assistant, here or over SSH: copies to try
//! things in, rules, notes about solved errors, packages, speed, reports and the clipboard.
//! `pages` shows them.
use super::{Act, DialogKind, automation::Project};
use crate::{
    app::{App, Msg},
    diff,
    toast::Toast,
};
use huddlemux_core::intelligence::bench;
use iced::Task;
use serde_json::{Value, json};

pub(super) enum Change {
    Apply(String),
    Remove(String),
    Rule { target: String, rule: String },
    Orphan(String),
}

/// A change as it would be, before anything is written.
pub(super) struct Review {
    pub(super) project: Project,
    pub(super) change: Change,
    pub(super) response: Value,
    pub(super) files: Vec<diff::File>,
}

#[derive(Default, PartialEq)]
pub(super) struct Draft {
    suggested_rule: String,
    pub(super) rule_text: String,
    pub(super) rule_target: String,
    pub(super) error_query: String,
    pub(super) error_fix_input: String,
}

#[derive(Default)]
pub struct IntelState {
    project: Option<Project>,
    epoch: u64,
    pub(super) draft: Draft,
    parked: Vec<(Project, Draft)>,
    pub busy: bool,
    /// So many answers for the page in view are still on their way.
    pub(super) asked: usize,
    /// Why the page in view has nothing to show.
    pub(super) wrong: String,
    pub(super) revision: u64,
    pub(super) review: Option<Review>,
    pub sandbox_name: String,
    /// Name, path, branch and how many files have changed.
    pub sandboxes: Vec<(String, String, String, usize)>,
    /// Path, bytes and why nobody needs it.
    pub orphans: Vec<(String, u64, String)>,
    pub(super) comparison: Option<(Project, Value)>,
    /// The error, what helped, and the project.
    pub recalled_fixes: Vec<(String, String, String)>,
    /// File, package, how bad, why.
    pub dep_warnings: Vec<(String, String, String, String)>,
    pub build_note: String,
    /// Command, milliseconds, whether it succeeded.
    pub build_samples: Vec<(String, u64, bool)>,
    pub bench_a: String,
    pub bench_b: String,
    pub(super) bench: Value,
    pub graft_path: String,
    pub graft_preview: String,
    pub standup_hours: u32,
    pub standup_md: String,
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

    fn intel_call<F>(&mut self, req: Value, map: F) -> Task<Msg>
    where
        F: Fn(Result<Value, String>) -> IntelAct + Send + 'static,
    {
        self.extra.suite.intel.asked += 1;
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
            files: Vec::new(),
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
                let st = &mut self.extra.suite.intel;
                if epoch != st.epoch {
                    return Task::none();
                }
                st.asked = st.asked.saturating_sub(1);
                self.intel_act(*reply)
            }
            IntelAct::Show(kind) => {
                let st = &mut self.extra.suite.intel;
                st.review = None;
                st.wrong.clear();
                let reads: &[IntelAct] = match kind {
                    DialogKind::Intel => &[IntelAct::SandboxRefresh, IntelAct::OrphansScan],
                    DialogKind::Rules => &[IntelAct::CompareRules],
                    DialogKind::Fixes => &[IntelAct::ErrorRecall],
                    DialogKind::Packages => &[IntelAct::DepsScan],
                    DialogKind::Bench => &[IntelAct::MetricsLoad],
                    DialogKind::Standup => &[IntelAct::StandupBuild],
                    _ => &[],
                };
                Task::batch(reads.iter().map(|read| self.intel_act(read.clone())))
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
                        let changes = v["diff"].as_str().unwrap_or_default();
                        review.files = match review.change {
                            Change::Rule { .. } => new_lines(changes),
                            _ => diff::read(changes).0,
                        };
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
                    Err(why) => {
                        self.extra.suite.intel.wrong = why;
                        Task::none()
                    }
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
            IntelAct::DepsScan => self.intel_call(
                json!({"op": "intel", "action": "deps"}),
                IntelAct::DepsLoaded,
            ),
            IntelAct::DepsLoaded(Ok(v)) => {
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
            // The times of before belong to other commands.
            IntelAct::BenchA(s) => {
                self.extra.suite.intel.bench = Value::Null;
                self.extra.suite.intel.bench_a = s;
                Task::none()
            }
            IntelAct::BenchB(s) => {
                self.extra.suite.intel.bench = Value::Null;
                self.extra.suite.intel.bench_b = s;
                Task::none()
            }
            IntelAct::BenchRun => {
                let a = self.extra.suite.intel.bench_a.clone();
                let b = self.extra.suite.intel.bench_b.clone();
                let st = &mut self.extra.suite.intel;
                st.busy = true;
                st.wrong.clear();
                st.bench = Value::Null;
                self.intel_call(
                    json!({"op": "intel", "action": "bench", "a": a, "b": b, "runs": bench::ROUNDS}),
                    IntelAct::BenchDone,
                )
            }
            IntelAct::BenchDone(Ok(v)) => {
                self.extra.suite.intel.busy = false;
                self.extra.suite.intel.bench = v;
                Task::none()
            }
            IntelAct::BenchDone(Err(e)) => {
                let st = &mut self.extra.suite.intel;
                st.busy = false;
                st.wrong = e;
                Task::none()
            }
            IntelAct::GraftPath(s) => {
                self.extra.suite.intel.graft_path = s;
                Task::none()
            }
            IntelAct::GraftRead => {
                self.extra.suite.intel.wrong.clear();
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
            IntelAct::StandupCopy => {
                let md = self.extra.suite.intel.standup_md.clone();
                if md.is_empty() {
                    return Task::none();
                }
                Task::batch([
                    iced::clipboard::write(md),
                    self.toast(Toast::new("Rapor panoya kopyalandı.")),
                ])
            }
            IntelAct::ClipPull => {
                self.extra.suite.intel.wrong.clear();
                let read = json!({"op": "intel", "action": "clip_get"});
                self.intel_call(read, IntelAct::ClipPulled)
            }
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
                let st = &mut self.extra.suite.intel;
                st.wrong.clear();
                st.clip_preview = text.chars().take(400).collect();
                self.intel_call(
                    json!({"op": "intel", "action": "clip_set", "text": text}),
                    IntelAct::ClipPushed,
                )
            }
            IntelAct::ClipPushed(Ok(_)) => {
                self.toast(Toast::new("Pano uzak bilgisayara kopyalandı."))
            }
            // Whatever a page has asked for. It says so in place of the answer.
            IntelAct::SandboxListed(Err(why))
            | IntelAct::OrphansLoaded(Err(why))
            | IntelAct::ErrorRecalled(Err(why))
            | IntelAct::DepsLoaded(Err(why))
            | IntelAct::MetricsLoaded(Err(why))
            | IntelAct::GraftLoaded(Err(why))
            | IntelAct::StandupLoaded(Err(why))
            | IntelAct::ClipPulled(Err(why))
            | IntelAct::ClipPushed(Err(why)) => {
                self.extra.suite.intel.wrong = why;
                Task::none()
            }
            IntelAct::OpenSuggestedRule => {
                let rule = self.extra.suite.intel.draft.suggested_rule.clone();
                if rule.is_empty() {
                    return Task::none();
                }
                self.extra.suite.intel.draft.rule_text = rule;
                self.extra.suite.intel.draft.rule_target = "all".into();
                self.suite_act(Act::Open(DialogKind::Rules))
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
}

#[derive(Clone, Debug)]
pub enum IntelAct {
    Response(u64, Box<IntelAct>),
    /// A page comes into view and asks for what it shows.
    Show(DialogKind),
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

/// The lines that a rule adds, file by file. The core names each file and then its new lines,
/// without their place.
fn new_lines(changes: &str) -> Vec<diff::File> {
    let mut files: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in changes.lines() {
        match (line.strip_prefix("+++ "), files.last_mut()) {
            (Some(name), _) => files.push((name, Vec::new())),
            (None, Some((_, lines))) => lines.push(line.strip_prefix("+ ").unwrap_or(line)),
            (None, None) => {}
        }
    }
    let file = |(name, lines): (&str, Vec<&str>)| {
        let mut file = diff::File::new(name, diff::Change::Edited);
        file.replace("", lines.join("\n").trim());
        file
    };
    files.into_iter().map(file).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_names_every_file_that_it_goes_into() {
        let files =
            new_lines("+++ AGENTS.md\n+ \n+ ## Kurallar\n+ \n+ - pnpm\n+++ CLAUDE.md\n+ - pnpm\n");
        let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.added)).collect();
        assert_eq!(seen, [("AGENTS.md", 3), ("CLAUDE.md", 1)]);
    }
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
        a.extra.card = Some(extra::Card::Suite(DialogKind::Rules));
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
        act(&mut a, IntelAct::Show(DialogKind::Fixes));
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
        let _ = a.intel_act(IntelAct::Show(DialogKind::Fixes));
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
                .any(|s| s == "Kopyayı kaldır")
        );
        let _ = a.intel_act(IntelAct::CancelReview);
        let _ = a.intel_act(IntelAct::Confirm(id));
        assert!(!a.extra.suite.intel.busy && a.extra.suite.intel.review.is_none());
    }
}
