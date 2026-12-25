//! #1 Multi-Agent Orchestrator Pipeline, #2 Auto-Verify Loop, and #3 Autonomous Sprint Mode.
use super::{Act, DialogKind};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    extra,
    kit::{Look, field, lamp, notice, press, press_small, segmented, switch},
    theme::{Ink, surface, weight},
    toast::Toast,
    view::{El, cut, glyph, short_name, small},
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
    pub preset: u8,
    pub steps: Vec<PipeStep>,
    pub active_step: Option<usize>,
    pub running: bool,
}

impl Default for PipelineState {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            preset: 0,
            steps: preset_steps(0),
            active_step: None,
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
    pub attempts: u8,
    pub running: bool,
    pub last_ok: Option<bool>,
    pub last_output: String,
    pub target_tab: Option<u64>,
}

#[derive(Default)]
pub struct SprintState {
    pub running: bool,
    pub queue: Vec<(u64, String)>,
    pub current: Option<(u64, String, u64)>,
    pub report: Vec<(String, bool, String)>,
}

impl App {
    pub(super) fn pipeline_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::PipePrompt(s) => self.extra.suite.pipeline.prompt = s,
            Act::PipePreset(p) => {
                if !self.extra.suite.pipeline.running {
                    self.extra.suite.pipeline.preset = p;
                    self.extra.suite.pipeline.steps = preset_steps(p);
                }
            }
            Act::PipeStop => {
                self.extra.suite.pipeline.running = false;
                self.extra.suite.pipeline.active_step = None;
                return self.toast(Toast::new("Orkestratör zinciri durduruldu."));
            }
            Act::PipeStart => {
                let goal = self.extra.suite.pipeline.prompt.trim().to_owned();
                if goal.is_empty() {
                    return self.toast(Toast::error("Önce zincir için bir görev yaz."));
                }
                let preset = self.extra.suite.pipeline.preset;
                self.extra.suite.pipeline.steps = preset_steps(preset);
                self.extra.suite.pipeline.running = true;
                self.extra.suite.pipeline.active_step = Some(0);
                return self.launch_pipeline_step(0, goal);
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn launch_pipeline_step(&mut self, idx: usize, input: String) -> Task<Msg> {
        let Some(step) = self.extra.suite.pipeline.steps.get(idx).cloned() else {
            self.extra.suite.pipeline.running = false;
            self.extra.suite.pipeline.active_step = None;
            return self.toast(Toast::new("Orkestratör zinciri tamamlandı."));
        };
        let prompt = format!("{}\n\n{input}", step.instruction);
        let (dir, far) = self.suite_target();
        match self.begins((&dir, far.as_deref()), step.conn, prompt) {
            Ok((tab, task)) => {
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
        let Some(tab_id) = self.extra.suite.pipeline.steps.get(idx).and_then(|s| s.tab) else {
            return Task::none();
        };
        let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) else {
            self.extra.suite.pipeline.running = false;
            return Task::none();
        };
        if t.busy || t.waiting() {
            return Task::none();
        }
        let failed = t.cancelled || !t.error.is_empty();
        let answer = crate::compare::answer(t).unwrap_or_default();
        if let Some(s) = self.extra.suite.pipeline.steps.get_mut(idx) {
            s.done = !failed;
            s.failed = failed;
        }
        if failed {
            self.extra.suite.pipeline.running = false;
            self.extra.suite.pipeline.active_step = None;
            return self.toast(Toast::error("Zincir hata nedeniyle durdu."));
        }
        let next_input = format!(
            "Ana hedef:\n{}\n\nÖnceki adımın çıktısı:\n{}",
            self.extra.suite.pipeline.prompt.trim(),
            answer
        );
        self.launch_pipeline_step(idx + 1, next_input)
    }

    pub(super) fn pipeline_card(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pipeline;
        let pro = &self.extra.suite.pro;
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
                            format!("{} ({} adım)", cp.name, cp.steps.len()),
                            c.fg
                        ))
                        .width(Fill),
                        press_small("Çalıştır", Look::Primary, Some(Act::CustomRun(i).into())),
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
            let member_rows = pro.council_tabs.iter().map(|(conn, tab_id)| {
                let st = self.tabs.iter().find(|t| t.id == *tab_id).map_or("—", |t| {
                    if t.busy {
                        "Çalışıyor…"
                    } else if !t.error.is_empty() {
                        "Hata"
                    } else {
                        "Hazır"
                    }
                });
                let tone = match st {
                    "Hazır" => c.success,
                    "Hata" => c.red,
                    _ => c.copper,
                };
                container(
                    row![
                        lamp(tone),
                        small(format!("{} · {st}", short_name(*conn)), c.fg),
                        space().width(Fill),
                        press_small("Sohbete git", Look::Outline, Some(Msg::Focus(*tab_id)))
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
                p.preset == 0,
                Act::PipePreset(0).into(),
            ),
            ("Kodla → İncele", p.preset == 1, Act::PipePreset(1).into()),
            ("Analiz → Uygula", p.preset == 2, Act::PipePreset(2).into()),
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
                (!p.prompt.trim().is_empty()).then(|| Act::PipeStart.into()),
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
    pub(super) fn verify_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::VerifyCmd(s) => self.extra.suite.verify.command = s,
            Act::VerifyRetries(n) => self.extra.suite.verify.max_retries = n.min(5),
            Act::VerifyToggle(on) => {
                self.extra.suite.verify.enabled = on;
                self.extra.suite.verify.attempts = 0;
            }
            Act::VerifyRunNow => {
                let id = self.current().id;
                return self.run_verify(id);
            }
            Act::VerifyDone(tab_id, res) => {
                self.extra.suite.verify.running = false;
                match res {
                    Ok((true, _, out)) => {
                        self.extra.suite.verify.last_ok = Some(true);
                        self.extra.suite.verify.last_output = out;
                        self.extra.suite.verify.attempts = 0;
                        return self.toast(Toast::new("Otomatik doğrulama geçti."));
                    }
                    Ok((false, code, out)) => {
                        self.extra.suite.verify.last_ok = Some(false);
                        self.extra.suite.verify.last_output = out.clone();
                        let max = self.extra.suite.verify.max_retries.max(1);
                        if self.extra.suite.verify.enabled
                            && self.extra.suite.verify.attempts < max
                            && let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id)
                        {
                            self.extra.suite.verify.attempts += 1;
                            let attempt = self.extra.suite.verify.attempts;
                            let cmd = self.extra.suite.verify.command.clone();
                            let msg = format!(
                                "Otomatik doğrulama (`{cmd}`) çıkış kodu {code} ile başarısız oldu (deneme {attempt}/{max}). Lütfen hataları düzelt:\n```\n{out}\n```"
                            );
                            let open = std::mem::replace(&mut self.active, pos);
                            let order = iced::widget::text_editor::Content::with_text(&msg);
                            let t = self.tab();
                            let kept = std::mem::replace(&mut t.draft, order);
                            let (pictures, along) = t.unload();
                            let sent = self.update(Msg::Send);
                            let t = self.tab();
                            (t.draft, t.pictures, t.along) = (kept, pictures, along);
                            self.active = open;
                            return Task::batch([
                                sent,
                                self.toast(Toast::new(format!(
                                    "Doğrulama başarısız ({attempt}/{max}), asistana geri gönderildi."
                                ))),
                            ]);
                        }
                        return self
                            .toast(Toast::error(format!("Doğrulama başarısız (çıkış {code}).")));
                    }
                    Err(e) => {
                        self.extra.suite.verify.last_ok = Some(false);
                        self.extra.suite.verify.last_output = e.clone();
                        return self.toast(Toast::error(e));
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn run_verify(&mut self, tab_id: u64) -> Task<Msg> {
        let cmd_line = self.extra.suite.verify.command.trim().to_owned();
        if cmd_line.is_empty() || self.extra.suite.verify.running {
            return Task::none();
        }
        self.extra.suite.verify.running = true;
        self.extra.suite.verify.target_tab = Some(tab_id);
        let cmd_local = cmd_line.clone();
        self.suite_bridge(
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
                let mut child = std::process::Command::new(plan.program());
                child
                    .args(&plan.args()[1..])
                    .current_dir(&dir)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                huddlemux_core::system::background(&mut child);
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
            move |res| Act::VerifyDone(tab_id, res).into(),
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
        let status = match (v.running, v.last_ok) {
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
                        "Asistan yanıtını bitirince bu komut otomatik çalışır; hata çıkarsa çıktıyı asistana geri gönderip düzelttirir.",
                        c.muted
                    ),
                    row![
                        small("Otomatik çalıştır", c.fg),
                        space().width(Fill),
                        switch(v.enabled, Act::VerifyToggle(!v.enabled).into(), c)
                    ]
                    .align_y(Center),
                    field("Doğrulama komutu (ör. cargo check veya npm test)", &v.command)
                        .on_input(|s| Act::VerifyCmd(s).into()),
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
                        (!v.command.trim().is_empty() && !v.running)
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
            Act::SprintStart => {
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
                self.advance_sprint()
            }
            _ => Task::none(),
        }
    }

    fn advance_sprint(&mut self) -> Task<Msg> {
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
        let (dir, far) = self.suite_target();
        let conn = self.current().chat.connection;
        match self.begins((&dir, far.as_deref()), conn, text.clone()) {
            Ok((tab, task)) => {
                self.extra.suite.sprint.current = Some((entry_id, text, tab));
                let mark = self.board_act(crate::board::Act::Move(entry_id, 1));
                Task::batch([task, mark])
            }
            Err(why) => {
                self.extra.suite.sprint.report.push((text, false, why));
                self.advance_sprint()
            }
        }
    }

    pub(super) fn sprint_follows(&mut self) -> Task<Msg> {
        if !self.extra.suite.sprint.running {
            return Task::none();
        }
        let Some((entry_id, title, tab_id)) = self.extra.suite.sprint.current.clone() else {
            return Task::none();
        };
        let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) else {
            self.extra.suite.sprint.current = None;
            return self.advance_sprint();
        };
        if t.busy || t.waiting() {
            return Task::none();
        }
        let ok = !t.cancelled && t.error.is_empty();
        let summary = if ok {
            cut(&crate::compare::answer(t).unwrap_or_default(), 140)
        } else {
            t.error.clone()
        };
        self.extra.suite.sprint.report.push((title, ok, summary));
        self.extra.suite.sprint.current = None;
        let move_task = if ok {
            self.board_act(crate::board::Act::Move(entry_id, 2))
        } else {
            Task::none()
        };
        Task::batch([move_task, self.advance_sprint()])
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
        let mut completed: Vec<(u64, u64, String, bool, String, String)> = Vec::new();
        for t in &self.tabs {
            if t.turn == 0 || t.busy || t.waiting() {
                continue;
            }
            if self.extra.suite.seen_done.get(&t.id).copied() == Some(t.turn) {
                continue;
            }
            let ok = !t.cancelled && t.error.is_empty();
            let answer = crate::compare::answer(t).unwrap_or_default();
            completed.push((t.id, t.turn, t.title.clone(), ok, t.error.clone(), answer));
        }
        for (tab_id, turn, title, ok, err, answer) in completed {
            self.extra.suite.seen_done.insert(tab_id, turn);
            // #14 Outbound Webhook on done/error
            if hook_on
                && ((ok && self.extra.suite.hook.on_done)
                    || (!ok && self.extra.suite.hook.on_error))
            {
                let hook = self.extra.suite.hook.clone();
                let head = if ok {
                    format!("Yanıt hazır · {title}")
                } else {
                    format!("Hata · {title}")
                };
                let body = if ok { cut(&answer, 240) } else { err };
                std::thread::spawn(move || {
                    let _ = hook.send(&head, &body);
                });
            }
            // #15 Auto-extract decisions from finished replies
            if ok
                && self.extra.suite.auto_decisions
                && !answer.is_empty()
                && self.extra.suite.decisions.extract_from_reply(&answer) > 0
            {
                let text = answer.clone();
                tasks.push(self.suite_bridge(
                    json!({"op":"decisions","action":"extract","text":text}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::profile::DecisionLog::decode(&p))
                    },
                    move |dir| {
                        let mut log = huddlemux_core::profile::DecisionLog::load(&dir);
                        if log.extract_from_reply(&text) > 0 {
                            let _ = log.save(&dir);
                        }
                        Ok(log)
                    },
                    |res| Act::DecLoaded(res).into(),
                ));
            }
            // #2 Auto-Verify on active tab
            if ok
                && self.extra.suite.verify.enabled
                && !self.extra.suite.verify.command.trim().is_empty()
                && tab_id == self.current().id
            {
                tasks.push(self.run_verify(tab_id));
            }
            // #24 Trusted Project Event Hooks (`on_turn_done` / `on_error`) — 0 tokens, opt-in only
            if tab_id == self.current().id
                && let Some(cmd) = self.trusted_project_hook(ok)
            {
                tasks.push(self.run_trusted_hook(cmd));
            }
        }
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
                let mut child = std::process::Command::new(plan.program());
                child
                    .args(&plan.args()[1..])
                    .current_dir(&dir)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                huddlemux_core::system::background(&mut child);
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
