//! #1 Multi-Agent Orchestrator Pipeline, #2 Auto-Verify Loop, and #3 Autonomous Sprint Mode.
use super::{Act, DialogKind};
use crate::{
    app::{App, Msg, Tab},
    dialog::Dialog,
    extra,
    kit::{Look, field, lamp, notice, press, press_small, segmented, switch},
    theme::{Ink, surface, weight},
    toast::Toast,
    turn::Phase,
    view::{El, cut, glyph, short_name, small},
    worker::{Command, Message},
};
use huddlemux_core::connection::{Connection, Profile};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, row, space},
};
use serde_json::json;
use std::collections::{HashMap, VecDeque};

/// Bind an automation to the original host, project and SSH connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub(super) dir: String,
    pub(super) space: Option<String>,
    generation: Option<u64>,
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
    current: Option<Run>,
    pub running: bool,
}

impl Default for PipelineState {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            preset: Some(0),
            steps: preset_steps(0),
            active_step: None,
            current: None,
            running: false,
        }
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
    pub max_retries: u8,
    pub(super) project: Option<Project>,
    /// A retry consumes only the budget of its own tab and next turn.
    attempts: HashMap<u64, (u64, u8)>,
    queue: VecDeque<Run>,
    active: Option<Run>,
    sequence: u64,
    failed: HashMap<u64, u64>,
    pub last_ok: Option<bool>,
    pub last_output: String,
}

#[derive(Default)]
pub struct SprintState {
    pub running: bool,
    pub queue: Vec<(u64, String)>,
    current: Option<(u64, String, Run)>,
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
            generation: link.map(|l| l.generation),
        }
    }

    pub(super) fn project_writable(&self, project: &Project) -> bool {
        match &project.space {
            Some(space) => self.ssh.links.get(space).is_some_and(|l| {
                l.write
                    && !l.pipe.closed()
                    && Some(l.generation) == project.generation
                    && l.place() == project.dir
            }),
            None => !project.dir.is_empty(),
        }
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
        if !self.project_writable(&target) {
            return Err("Hedef proje veya yazma izni kullanılamıyor.".into());
        }
        if prompt.len() > crate::composer::MOST {
            return Err("Mesaj sınırı 96 KiB.".into());
        }
        if !huddlemux_core::secrets::scan(&prompt).is_empty() {
            return Err("Olası gizli bilgi bulundu. Mesajı gözden geçir.".into());
        }
        let (id, task) = self.begins((&target.dir, target.space.as_deref()), agent, prompt)?;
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
        if !self.project_writable(&run.project) {
            return Some(Err("Hedef proje veya yazma izni kullanılamıyor.".into()));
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
    pub(super) fn suite_send(&mut self, id: u64, text: String) -> Result<Task<Msg>, String> {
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
            return Err("Mesaj sınırı 96 KiB.".into());
        }
        if self.judge(text.trim()) != crate::composer::Line::Message {
            return Err("Komutları ana sohbette çalıştır.".into());
        }
        if !huddlemux_core::secrets::scan(&text).is_empty() {
            return Err("Olası gizli bilgi bulundu. Mesajı gözden geçir.".into());
        }
        let turn = t.turn;
        let checkpoint = self.suite_before_send(&text);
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
        Ok(Task::batch([checkpoint, sent]))
    }

    pub(super) fn pipeline_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::PipePrompt(s) if !self.extra.suite.pipeline.running => {
                self.extra.suite.pipeline.prompt = s
            }
            Act::PipePreset(p) => {
                if !self.extra.suite.pipeline.running {
                    self.extra.suite.pipeline.preset = Some(p);
                    self.extra.suite.pipeline.steps = preset_steps(p);
                }
            }
            Act::PipeStop => {
                self.extra.suite.pipeline.running = false;
                self.extra.suite.pipeline.active_step = None;
                self.extra.suite.pipeline.current = None;
                return self.toast(Toast::new("Orkestratör zinciri durduruldu."));
            }
            Act::PipeStart if !self.extra.suite.pipeline.running => {
                let goal = self.extra.suite.pipeline.prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Önce zincir için bir görev yaz."));
                }
                for step in &mut self.extra.suite.pipeline.steps {
                    step.done = false;
                    step.failed = false;
                    step.tab = None;
                }
                return self.launch_pipeline_step(0, goal, self.automation_project(self.current()));
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn launch_pipeline_step(
        &mut self,
        idx: usize,
        input: String,
        project: Project,
    ) -> Task<Msg> {
        let Some(step) = self.extra.suite.pipeline.steps.get(idx).cloned() else {
            self.extra.suite.pipeline.running = false;
            self.extra.suite.pipeline.active_step = None;
            self.extra.suite.pipeline.current = None;
            return self.toast(Toast::new("Orkestratör zinciri tamamlandı."));
        };
        let prompt = format!("{}\n\n{input}", step.instruction);
        match self.start_run(project, step.conn, prompt) {
            Ok((run, task)) => {
                self.extra.suite.pipeline.running = true;
                let tab = run.tab;
                self.extra.suite.pipeline.current = Some(run);
                if let Some(s) = self.extra.suite.pipeline.steps.get_mut(idx) {
                    s.tab = Some(tab);
                }
                self.extra.suite.pipeline.active_step = Some(idx);
                let note = format!(
                    "Zincir {}/{}: {} ({}) başladı.",
                    idx + 1,
                    self.extra.suite.pipeline.steps.len(),
                    step.role,
                    short_name(step.conn)
                );
                Task::batch([task, self.toast(Toast::new(note))])
            }
            Err(why) => {
                if let Some(s) = self.extra.suite.pipeline.steps.get_mut(idx) {
                    s.failed = true;
                }
                self.extra.suite.pipeline.running = false;
                self.extra.suite.pipeline.active_step = None;
                self.extra.suite.pipeline.current = None;
                self.toast(Toast::error(format!("Zincir adımı başlatılamadı: {why}")))
            }
        }
    }

    pub(super) fn pipeline_follows(&mut self) -> Task<Msg> {
        if !self.extra.suite.pipeline.running {
            return Task::none();
        }
        let Some(idx) = self.extra.suite.pipeline.active_step else {
            return Task::none();
        };
        let Some(run) = &self.extra.suite.pipeline.current else {
            return Task::none();
        };
        let Some(result) = self.run_result(run) else {
            return Task::none();
        };
        let project = run.project.clone();
        if let Some(s) = self.extra.suite.pipeline.steps.get_mut(idx) {
            s.done = result.is_ok();
            s.failed = result.is_err();
        }
        let answer = match result {
            Ok(answer) => answer,
            Err(why) => {
                self.extra.suite.pipeline.running = false;
                self.extra.suite.pipeline.active_step = None;
                self.extra.suite.pipeline.current = None;
                return self.toast(Toast::error(why));
            }
        };
        let next_input = format!(
            "Ana hedef:\n{}\n\nÖnceki adımın çıktısı:\n{}",
            self.extra.suite.pipeline.prompt.trim(),
            answer
        );
        self.launch_pipeline_step(idx + 1, next_input, project)
    }

    pub(super) fn pipeline_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pipeline;
        let pro = &self.extra.suite.pro;
        let target = p
            .current
            .as_ref()
            .map(|r| r.project.clone())
            .unwrap_or_else(|| self.automation_project(self.current()));
        let place = match &target.space {
            Some(space) => self
                .ssh
                .links
                .get(space)
                .map(|l| l.profile.place())
                .unwrap_or_else(|| "SSH".into()),
            None => crate::lang::say("Yerel").into_owned(),
        };
        let check = &self.extra.suite.verify;
        let retries = if check.enabled
            && check.project.as_ref() == Some(&target)
            && !check.command.trim().is_empty()
        {
            check.max_retries.clamp(1, 5)
        } else {
            0
        };
        let available = self.project_writable(&target);
        let access = crate::lang::say(if available {
            "Proje erişimi hazır"
        } else {
            "Hedef proje veya yazma izni kullanılamıyor."
        });
        let preview = column![
            small(format!("{place} · {}", target.dir), c.fg),
            small(
                format!(
                    "{access} · {}",
                    crate::lang::say(&format!(
                        "Adım başına en fazla {retries} ek deneme. Ajan çağrıları token kullanır."
                    ))
                ),
                if available { c.muted } else { c.red }
            ),
        ]
        .spacing(4);
        let nav = [
            ("Şablonlar", pro.pipe_tab == 0, Act::PipeTab(0).into()),
            ("Özel zincir", pro.pipe_tab == 1, Act::PipeTab(1).into()),
            ("Ajan Konseyi", pro.pipe_tab == 2, Act::PipeTab(2).into()),
        ];
        if pro.pipe_tab == 1 {
            let conns = [
                ("Claude", pro.new_step_conn == 0, Act::CustomConn(0).into()),
                ("Codex", pro.new_step_conn == 1, Act::CustomConn(1).into()),
                (
                    "Antigravity",
                    pro.new_step_conn == 2,
                    Act::CustomConn(2).into(),
                ),
            ];
            let draft_rows = pro.draft_steps.iter().enumerate().map(|(i, s)| {
                small(
                    format!(
                        "{}. {} ({}) — {}",
                        i + 1,
                        s.role,
                        s.assistant,
                        cut(&s.instruction, 55)
                    ),
                    c.fg,
                )
            });
            let saved_rows = pro.custom_pipes.iter().enumerate().map(|(i, cp)| {
                container(
                    row![
                        container(small(
                            format!(
                                "{} · {}",
                                cp.name,
                                cp.steps
                                    .iter()
                                    .map(|s| s.assistant.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" → ")
                            ),
                            c.fg
                        ))
                        .width(Fill),
                        press_small(
                            "Çalıştır",
                            Look::Primary,
                            (!p.running && available).then(|| Act::CustomRun(i).into())
                        ),
                        press_small("Sil", Look::Danger, Some(Act::CustomDelete(i).into()))
                    ]
                    .spacing(6)
                    .align_y(Center),
                )
                .padding([7, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
            return self.dialog(
                Dialog {
                    sign: glyph("swap", c.fg, 18.),
                    title: "Orkestratör zinciri".into(),
                    body: column![
                        segmented(nav, c),
                        preview,
                        field("Çalıştırma hedefi…", &p.prompt)
                            .on_input(|s| Act::PipePrompt(s).into()),
                        small("Kayıtlı özel zincirler", c.muted),
                        pro.custom_pipes
                            .is_empty()
                            .then(|| small("Henüz özel zincir kaydedilmedi.", c.muted)),
                        Column::with_children(saved_rows).spacing(5),
                        small("Yeni zincir oluştur", c.muted),
                        field("Zincir adı (ör. Güvenlik denetimi)", &pro.new_pipe_name)
                            .on_input(|s| Act::CustomName(s).into()),
                        row![
                            field("Adım rolü", &pro.new_step_role)
                                .width(150)
                                .on_input(|s| Act::CustomRole(s).into()),
                            segmented(conns, c)
                        ]
                        .spacing(8)
                        .align_y(Center),
                        row![
                            field("Adım talimatı…", &pro.new_step_instr)
                                .on_input(|s| Act::CustomInstr(s).into())
                                .on_submit(Act::CustomAddStep.into()),
                            press("Adım ekle", Look::Outline, Some(Act::CustomAddStep.into()))
                        ]
                        .spacing(8)
                        .align_y(Center),
                        Column::with_children(draft_rows).spacing(4),
                    ],
                    bar: row![
                        super::back_to_hub(),
                        press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                        press(
                            "Zinciri kaydet",
                            Look::Primary,
                            (!pro.new_pipe_name.trim().is_empty() && !pro.draft_steps.is_empty())
                                .then(|| Act::CustomSave.into())
                        )
                    ],
                    width: 680.,
                    leave: extra::Act::Leave.into(),
                },
                c,
            );
        }
        if pro.pipe_tab == 2 {
            let member_rows = pro.council_tabs.iter().map(|run| {
                let st = match self.run_result(run) {
                    None => "Çalışıyor…",
                    Some(Err(_)) => "Hata",
                    Some(Ok(_)) => "Hazır",
                };
                let tone = match st {
                    "Hazır" => c.success,
                    "Hata" => c.red,
                    _ => c.copper,
                };
                container(
                    row![
                        lamp(tone),
                        small(format!("{} · {st}", short_name(run.agent)), c.fg),
                        space().width(Fill),
                        press_small("Sohbete git", Look::Outline, Some(Msg::Focus(run.tab)))
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([7, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
            return self.dialog(
                Dialog {
                    sign: glyph("swap", c.fg, 18.),
                    title: "Ajan Konseyi (3’lü hakem)".into(),
                    body: column![
                        segmented(nav, c),
                        small(
                            "Zor bir soruyu aynı anda Claude, Codex ve Antigravity’ye sorar; yanıtlar gelince tek hakem raporuyla birleştirir.",
                            c.muted
                        ),
                        field("Konseye sorulacak soru veya karar…", &pro.council_prompt)
                            .on_input(|s| Act::CouncilPrompt(s).into())
                            .on_submit(Act::CouncilStart.into()),
                        Column::with_children(member_rows).spacing(6),
                    ],
                    bar: row![
                        super::back_to_hub(),
                        press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                        (!pro.council_tabs.is_empty()).then(|| press(
                            "Hakem sentezi oluştur",
                            Look::Outline,
                            Some(Act::CouncilSynthesize.into())
                        )),
                        press(
                            "Konseyi başlat",
                            Look::Primary,
                            (!pro.council_prompt.trim().is_empty())
                                .then(|| Act::CouncilStart.into())
                        )
                    ],
                    width: 680.,
                    leave: extra::Act::Leave.into(),
                },
                c,
            );
        }
        let presets = [
            (
                "Plan → Kod → İncele",
                p.preset == Some(0),
                Act::PipePreset(0).into(),
            ),
            (
                "Kodla → İncele",
                p.preset == Some(1),
                Act::PipePreset(1).into(),
            ),
            (
                "Analiz → Uygula",
                p.preset == Some(2),
                Act::PipePreset(2).into(),
            ),
        ];
        let input = field("Zincire verilecek hedef görev…", &p.prompt)
            .on_input(|s| Act::PipePrompt(s).into())
            .on_submit(Act::PipeStart.into());
        let rows = p.steps.iter().enumerate().map(|(i, s)| {
            let tone = if s.failed {
                c.red
            } else if s.done {
                c.success
            } else if p.active_step == Some(i) && p.running {
                c.copper
            } else {
                c.muted
            };
            let go = s
                .tab
                .map(|id| press_small("Sohbete git", Look::Outline, Some(Msg::Focus(id))));
            let line = row![
                lamp(tone),
                small(
                    format!("{}. {} · {}", i + 1, s.role, short_name(s.conn)),
                    c.fg
                ),
                space().width(Fill),
                go
            ]
            .spacing(8)
            .align_y(Center);
            container(line)
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
        });
        let action = if p.running {
            press("Durdur", Look::Danger, Some(Act::PipeStop.into()))
        } else {
            press(
                "Zinciri başlat",
                Look::Primary,
                (available && !p.prompt.trim().is_empty()).then(|| Act::PipeStart.into()),
            )
        };
        self.dialog(
            Dialog {
                sign: glyph("swap", c.fg, 18.),
                title: "Orkestratör zinciri".into(),
                body: column![
                    segmented(nav, c),
                    small(
                        "Her adımın çıktısı bir sonraki asistana otomatik aktarılır (yerel ve SSH).",
                        c.muted
                    ),
                    segmented(presets, c),
                    preview,
                    input,
                    Column::with_children(rows).spacing(6)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                    action
                ],
                width: 680.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #2 Auto-Verify Loop ---
    pub(crate) fn enable_verify(&mut self, command: &str) {
        let project = self.automation_project(self.current());
        let v = &mut self.extra.suite.verify;
        if v.active.is_some() {
            return;
        }
        v.project = Some(project);
        v.command = command.trim().to_owned();
        v.attempts.clear();
        v.last_ok = None;
        v.last_output.clear();
        v.enabled = true;
    }

    pub(super) fn verify_act(&mut self, act: Act) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let v = &mut self.extra.suite.verify;
        match act {
            Act::VerifyCmd(s) if v.active.is_none() => {
                v.enabled &= v.project.as_ref() == Some(&project);
                v.project = Some(project);
                v.command = s;
                v.attempts.clear();
                v.last_ok = None;
                v.last_output.clear();
            }
            Act::VerifyRetries(n) => v.max_retries = n.min(5),
            Act::VerifyToggle(on) => {
                if on && v.active.is_some() {
                    return Task::none();
                }
                if on {
                    if v.project.as_ref() != Some(&project) {
                        v.command.clear();
                        v.last_ok = None;
                        v.last_output.clear();
                    }
                    v.project = Some(project);
                }
                v.enabled = on;
                v.attempts.clear();
                if !on {
                    for run in v.queue.drain(..) {
                        v.failed.insert(run.tab, run.turn);
                    }
                }
            }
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
                let finished = self.finish_check(check, res);
                return Task::batch([finished, self.start_next_check()]);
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
            return self.toast(Toast::new("Otomatik doğrulama geçti."));
        }
        let max = v.max_retries.clamp(1, 5);
        if !v.enabled || v.project.as_ref() != Some(&run.project) || attempts >= max {
            return self.toast(Toast::error(format!("Doğrulama başarısız (çıkış {code}).")));
        }
        let attempt = attempts + 1;
        let cmd = &v.command;
        let msg = format!(
            "Otomatik doğrulama (`{cmd}`) çıkış kodu {code} ile başarısız oldu (deneme {attempt}/{max}). Lütfen hataları düzelt:\n```\n{out}\n```"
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
            .current
            .iter_mut()
            .chain(suite.sprint.current.iter_mut().map(|(_, _, run)| run))
            .chain(suite.pro.council_tabs.iter_mut());
        for tracked in watched.filter(|tracked| **tracked == run) {
            tracked.turn = next;
        }
        Task::batch([
            sent,
            self.toast(Toast::new(format!(
                "Doğrulama başarısız ({attempt}/{max}), asistana geri gönderildi."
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
        v.sequence += 1;
        let sequence = v.sequence;
        if !allowed {
            return Task::done(
                Act::VerifyDone(
                    sequence,
                    Err("Hedef proje veya yazma izni kullanılamıyor.".into()),
                )
                .into(),
            );
        }
        let cmd_local = cmd_line.clone();
        self.suite_bridge_for(
            tab,
            json!({"op":"verify","command":cmd_line}),
            |v| {
                Ok((
                    v["ok"] == true,
                    v["code"].as_i64().unwrap_or(-1) as i32,
                    v["output"].as_str().unwrap_or_default().to_owned(),
                ))
            },
            move |dir| {
                let plan = huddlemux_core::jobs::Plan::new(&dir, &format!("!{cmd_local}"))?;
                let mut child = plan.command();
                child
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                let out = child
                    .output()
                    .map_err(|e| format!("Doğrulama komutu çalıştırılamadı: {e}"))?;
                let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                let err = String::from_utf8_lossy(&out.stderr);
                if !err.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&err);
                }
                let tail: String = text
                    .chars()
                    .rev()
                    .take(6000)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                Ok((out.status.success(), out.status.code().unwrap_or(-1), tail))
            },
            move |res| Act::VerifyDone(sequence, res).into(),
        )
    }

    pub(super) fn verify_card(&self, c: Ink) -> El<'_> {
        let v = &self.extra.suite.verify;
        let retries = [1u8, 2, 3, 5].map(|n| {
            (
                match n {
                    1 => "1",
                    2 => "2",
                    3 => "3",
                    _ => "5",
                },
                v.max_retries.max(1) == n,
                Act::VerifyRetries(n).into(),
            )
        });
        let running = v.active.is_some();
        let here = v.project.as_ref() == Some(&self.automation_project(self.current()));
        let enabled = v.enabled && here;
        let command = if here { v.command.as_str() } else { "" };
        let status = match (running, v.last_ok.filter(|_| here)) {
            (true, _) => Some(notice("info", c.copper, "Doğrulama çalışıyor…", c)),
            (false, Some(true)) => Some(notice("check", c.success, "Son doğrulama geçti.", c)),
            (false, Some(false)) => Some(notice(
                "warn",
                c.red,
                cut(v.last_output.lines().last().unwrap_or("Hata"), 120),
                c,
            )),
            _ => None,
        };
        self.dialog(
            Dialog {
                sign: glyph("check", c.fg, 18.),
                title: "Otomatik doğrulama döngüsü".into(),
                body: column![
                    small(
                        "Bu projenin her yanıtından sonra doğrula. Otomatik tekrarlar token kullanır.",
                        c.muted
                    ),
                    row![
                        small("Otomatik çalıştır", c.fg),
                        space().width(Fill),
                        switch(enabled, Act::VerifyToggle(!enabled).into(), c)
                    ]
                    .align_y(Center),
                    field("Doğrulama komutu (ör. cargo check veya npm test)", command)
                        .on_input_maybe((!running).then_some(|s| Act::VerifyCmd(s).into())),
                    row![
                        small("En fazla tekrar", c.fg),
                        space().width(Fill),
                        segmented(retries, c)
                    ]
                    .align_y(Center),
                    status
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                    press(
                        "Şimdi dene",
                        Look::Primary,
                        (!command.trim().is_empty() && !running)
                            .then(|| Act::VerifyRunNow.into())
                    )
                ],
                width: 560.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #3 Autonomous Sprint / Night Runner ---
    pub(super) fn sprint_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::SprintStop => {
                self.extra.suite.sprint.running = false;
                self.extra.suite.sprint.queue.clear();
                self.extra.suite.sprint.current = None;
                self.toast(Toast::new("Gece modu (Sprint) durduruldu."))
            }
            Act::SprintStart if !self.extra.suite.sprint.running => {
                let todo = self.board_todo_items();
                if todo.is_empty() {
                    return self.toast(Toast::error(
                        "İş panosunda “Yapılacak” görev yok. Önce İş panosuna görev ekle.",
                    ));
                }
                self.extra.suite.sprint.queue = todo;
                self.extra.suite.sprint.report.clear();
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
                "Gece modu bitti: {ok}/{total} görev tamamlandı."
            )));
        };
        self.extra.suite.sprint.queue.remove(0);
        match self.start_run(project, conn, text.clone()) {
            Ok((run, task)) => {
                self.extra.suite.sprint.current = Some((entry_id, text, run));
                let mark = self.board_act(crate::board::Act::Move(entry_id, 1));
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
        let Some(result) = self.run_result(run) else {
            return Task::none();
        };
        let sp = &mut self.extra.suite.sprint;
        let Some((entry, title, run)) = sp.current.take() else {
            return Task::none();
        };
        match result {
            Ok(answer) => {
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

    pub(super) fn sprint_card(&self, c: Ink) -> El<'_> {
        let sp = &self.extra.suite.sprint;
        let todo_count = self.board_todo_items().len();
        let status = if let Some((_, title, _)) = &sp.current {
            format!("Şu an çalışıyor: {}", cut(title, 60))
        } else if sp.running {
            "Sıradaki görev hazırlanıyor…".into()
        } else {
            format!("İş panosunda bekleyen görev: {todo_count}")
        };
        let report_rows = sp.report.iter().map(|(title, ok, note)| {
            let tone = if *ok { c.success } else { c.red };
            container(
                column![
                    row![
                        lamp(tone),
                        crate::lang::own(cut(title, 70))
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium))
                    ]
                    .spacing(6)
                    .align_y(Center),
                    small(note.clone(), c.muted)
                ]
                .spacing(4),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let btn = if sp.running {
            press("Durdur", Look::Danger, Some(Act::SprintStop.into()))
        } else {
            press(
                "Gece modunu başlat",
                Look::Primary,
                (todo_count > 0).then(|| Act::SprintStart.into()),
            )
        };
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title: "Otonom gece modu (Sprint)".into(),
                body: column![
                    small(
                        "İş panosundaki “Yapılacak” görevleri sırayla yeni sohbetlerde çalıştırıp sabah özet raporu çıkarır (yerel ve SSH).",
                        c.muted
                    ),
                    small(status, c.fg),
                    Column::with_children(report_rows).spacing(6)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("İş panosu", Look::Outline, Some(crate::board::Act::Open.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into())),
                    btn
                ],
                width: 640.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    /// Watches completed turns to trigger #2 Auto-Verify, #14 Outbound Webhooks, and #15 Decision extraction.
    pub(super) fn turn_hooks_follow(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        // Approval waiting webhook (#14)
        let hook_on = self.extra.suite.hook.enabled && self.extra.suite.hook.configured();
        if hook_on && self.extra.suite.hook.on_approval {
            let pending = self
                .current()
                .pending
                .first()
                .filter(|req| req.key != self.extra.suite.seen_approval)
                .map(|req| {
                    (
                        req.key,
                        self.current().title.clone(),
                        req.ask.action.clone(),
                    )
                });
            if let Some((key, tab_title, tool)) = pending {
                self.extra.suite.seen_approval = key;
                let hook = self.extra.suite.hook.clone();
                let title = format!("İzin bekliyor · {tab_title}");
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
                || self.extra.suite.seen_done.get(&t.id).copied() == Some(t.turn)
            {
                continue;
            }
            self.extra.suite.seen_done.insert(t.id, t.turn);
            if t.docs
                .iter()
                .rev()
                .find_map(|d| d.attempt.as_ref())
                .is_none_or(|a| a.id != t.turn)
            {
                continue;
            }
            let ok = turn_complete(t);
            let run = self.watch_run(t);
            let answer = if ok && (hook_on || self.extra.suite.auto_decisions) {
                crate::compare::answer(t).unwrap_or_default()
            } else {
                String::new()
            };
            // #14 Outbound Webhook on done/error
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
                std::thread::spawn(move || {
                    let _ = hook.send(&head, &body);
                });
            }
            // #15 Auto-extract decisions from finished replies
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
                && self.extra.suite.verify.project.as_ref() == Some(&run.project)
            {
                self.extra.suite.verify.queue.push_back(run);
            }
            // #24 Trusted Project Event Hooks (`on_turn_done` / `on_error`) — 0 tokens, opt-in only
            if t.id == self.current().id
                && let Some(cmd) = self.trusted_project_hook(ok)
            {
                tasks.push(self.run_trusted_hook(cmd));
            }
        }
        tasks.push(self.start_next_check());
        Task::batch(tasks)
    }

    fn trusted_project_hook(&self, ok: bool) -> Option<String> {
        let key = self.profile_key();
        if !huddlemux_core::workspace_meta::is_hook_trusted(&key) {
            return None;
        }
        let prof = self.extra.suite.profiles.get(&key)?;
        let cmd = if ok {
            &prof.on_turn_done
        } else {
            &prof.on_error
        };
        let cmd = cmd.trim();
        (!cmd.is_empty()).then(|| cmd.to_owned())
    }

    fn run_trusted_hook(&self, cmd_line: String) -> Task<Msg> {
        if !self.may_work() {
            return Task::none();
        }
        let cmd_local = cmd_line.clone();
        self.suite_bridge(
            json!({"op":"verify","command":cmd_line}),
            |_| Ok(()),
            move |dir| {
                let plan = huddlemux_core::jobs::Plan::new(&dir, &format!("!{cmd_local}"))?;
                let mut child = plan.command();
                child
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let _ = child.status();
                Ok(())
            },
            |_| Msg::Seen,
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
        worker::{Handle, Output},
    };
    use huddlemux_core::profile::DecisionLog;
    use iced::widget::text_editor::Content;

    fn app() -> App {
        let mut app = App::new().0;
        app.tab().chat.cwd = std::env::temp_dir();
        app
    }

    fn finish(t: &mut Tab, result: Result<(), String>) {
        t.apply_output(Output::Delta("Yanıt".into()));
        t.apply_output(Output::Done(Box::new(t.chat.clone()), result));
    }

    fn pipeline(a: &mut App) {
        let _ = a.suite_act(Act::PipePrompt("Sınama".into()));
        let _ = a.suite_act(Act::PipeStart);
        assert!(a.extra.suite.pipeline.running);
        assert!(a.tabs.last().unwrap().busy);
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
        a.extra.suite.sprint.running = true;
        a.extra.suite.sprint.queue = vec![(11, "Başla".into()), (12, "Son".into())];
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
    fn split_send_targets_one_tab_and_preserves_both_drafts_on_rejection() {
        let mut a = app();
        let (worker, inbox) = Handle::idle();
        a.tab().worker = Some(worker);
        a.tab().draft = Content::with_text("Ana taslak");
        let _ = a.suite_act(Act::Open(DialogKind::Split));
        let _ = a.suite_act(Act::SplitDraft(0, "Bölme mesajı".into()));
        let _ = a.suite_act(Act::SplitSend(0));
        let sent = inbox.try_recv().unwrap();
        assert!(
            matches!(sent.cmd, Command::Send(m) if m.text == "Bölme mesajı" && m.pictures.is_empty())
        );
        assert_eq!(a.current().draft.text(), "Ana taslak");
        assert_eq!(a.extra.suite.split.drafts[0], "");
        let _ = a.suite_act(Act::SplitDraft(0, "Sıradaki".into()));
        let _ = a.suite_act(Act::SplitSend(0));
        assert!(inbox.try_recv().is_err());
        assert_eq!(a.current().draft.text(), "Ana taslak");
        assert_eq!(a.extra.suite.split.drafts[0], "Sıradaki");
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
