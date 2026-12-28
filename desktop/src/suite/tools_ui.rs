//! #8 Host Health, #9 Checkpoints, #10 Project Profile (`huddlemux.toml`),
//! #11 Interactive MCP & Skills Manager, #13 Voice Dictation,
//! #14 Telegram/Discord/Webhook Notifications, and #15 Project Decision Log.
use super::Act;
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    extra,
    kit::{Look, field, press, press_small, segmented, switch},
    theme::{Ink, surface, weight},
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::{
    checkpoint::Checkpoint,
    connection::Connection,
    mcp_manage,
    model::Provider,
    profile::{DecisionLog, ProjectProfile},
    sysinfo::HostHealth,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, row, space},
};
use serde_json::json;
use std::time::{Duration, Instant};

const HEALTH_INTERVAL: Duration = Duration::from_secs(20);

impl App {
    // --- #8 Host Health (CPU load / RAM % / Disk GB) ---
    pub(crate) fn current_health(&self) -> Option<&HostHealth> {
        let (h, _) = self.extra.suite.health.get(self.health_key())?;
        (!h.load.is_empty() || h.ram_pct.is_some() || h.disk_free_gb.is_some()).then_some(h)
    }
    fn health_key(&self) -> &str {
        self.current().ssh.as_ref().map_or("", |s| s.space.as_str())
    }
    /// Local counters are displayed only in the expanded chat details.
    /// The SSH header also shows them in its connection tooltip.
    fn health_visible(&self) -> bool {
        self.current().ssh.is_some()
            || (self.panel_shows(crate::panel::Tab::Details) && !self.detail_folded("chat"))
    }
    pub(crate) fn current_health_summary(&self) -> Option<String> {
        self.current_health().map(HostHealth::summary)
    }

    pub(super) fn health_maybe_poll(&mut self) -> Task<Msg> {
        if cfg!(test) || self.extra.suite.health_asking || !self.health_visible() {
            return Task::none();
        }
        if self.current().ssh.is_some()
            && self
                .ssh_link()
                .is_none_or(|l| l.pipe.closed() || !l.knows("v20"))
        {
            return Task::none();
        }
        let stale = self
            .extra
            .suite
            .health
            .get(self.health_key())
            .is_none_or(|(_, at)| at.elapsed() >= HEALTH_INTERVAL);
        if !stale {
            return Task::none();
        }
        self.health_act(Act::HealthPoll)
    }

    pub(super) fn health_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::HealthPoll => {
                if self.extra.suite.health_asking {
                    return Task::none();
                }
                let key = self
                    .current()
                    .ssh
                    .as_ref()
                    .map_or_else(String::new, |s| s.space.clone());
                self.extra.suite.health_asking = true;
                self.suite_bridge(
                    json!({"op":"health"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(HostHealth::decode(&p))
                    },
                    |dir| Ok(HostHealth::sample(&dir)),
                    move |res| Act::HealthLoaded(key.clone(), res.unwrap_or_default()).into(),
                )
            }
            Act::HealthLoaded(key, health) => {
                self.extra.suite.health_asking = false;
                self.extra
                    .suite
                    .health
                    .insert(key, (health, Instant::now()));
                Task::none()
            }
            _ => Task::none(),
        }
    }

    // --- #9 Checkpoints ---
    pub(super) fn checkpoint_act(&mut self, act: Act) -> Task<Msg> {
        let origin = self.profile_key();
        match act {
            Act::CpLoaded(k, _)
            | Act::CpCaptured(k, _)
            | Act::CpRestored(k, _)
            | Act::CpSilentLoaded(k, _)
                if k != origin =>
            {
                self.extra.suite.checkpoint_busy = false;
            }
            Act::CpRestore(_) | Act::CpCapture if self.extra.suite.checkpoint_busy => {}
            Act::CpLabel(s) => self.extra.suite.checkpoint_label = s,
            Act::CpAuto(on) => {
                self.prefs.auto_checkpoint = on;
                self.extra.suite.checkpoint_failed.clear();
                return self.save();
            }
            Act::CpRefresh => {
                self.extra.suite.checkpoint_sure = None;
                self.extra.suite.checkpoint_busy = true;
                return self.suite_bridge(
                    json!({"op":"checkpoint","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::checkpoint::decode_list(&p))
                    },
                    |dir| Ok(Checkpoint::list(&dir)),
                    move |res| Act::CpLoaded(origin.clone(), res).into(),
                );
            }
            Act::CpCapture => {
                self.extra.suite.checkpoint_busy = true;
                let label = if self.extra.suite.checkpoint_label.trim().is_empty() {
                    format!("Elle kayıt · {}", cut(&self.current().title, 40))
                } else {
                    self.extra.suite.checkpoint_label.trim().to_owned()
                };
                self.extra.suite.checkpoint_label.clear();
                let l2 = label.clone();
                return self.suite_bridge(
                    json!({"op":"checkpoint","action":"capture","label":label}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::checkpoint::decode_list(&p))
                    },
                    move |dir| {
                        Checkpoint::capture(&dir, &l2)?;
                        Ok(Checkpoint::list(&dir))
                    },
                    move |res| Act::CpCaptured(origin.clone(), res).into(),
                );
            }
            Act::CpRestore(id) => {
                let t = self.current();
                let works = match &t.ssh {
                    Some(_) => self.far_at_work(),
                    // A checkpoint is of the whole repository, whatever folder is open.
                    None => {
                        let dir = &t.chat.cwd;
                        let top = huddlemux_core::git::top(dir);
                        self.at_work(dir) || top.is_ok_and(|top| self.at_work(&top))
                    }
                };
                if works {
                    self.extra.suite.checkpoint_sure = None;
                    let why = huddlemux_core::checkpoint::AT_WORK;
                    return self.toast(Toast::error(why));
                }
                if self.extra.suite.checkpoint_sure.as_ref() != Some(&id) {
                    self.extra.suite.checkpoint_sure = Some(id);
                    return Task::none();
                }
                self.extra.suite.checkpoint_sure = None;
                self.extra.suite.checkpoint_busy = true;
                let id2 = id.clone();
                return self.suite_bridge(
                    json!({"op":"checkpoint","action":"restore","item_id":id}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::checkpoint::decode_list(&p))
                    },
                    move |dir| {
                        Checkpoint::restore(&dir, &id2)?;
                        Ok(Checkpoint::list(&dir))
                    },
                    move |res| Act::CpRestored(origin.clone(), res).into(),
                );
            }
            Act::CpLoaded(_, Ok(list)) => {
                self.extra.suite.checkpoint_busy = false;
                self.extra.suite.checkpoints = list;
            }
            Act::CpCaptured(_, Ok(list)) => {
                self.extra.suite.checkpoint_busy = false;
                self.extra.suite.checkpoints = list;
                return Task::batch([
                    self.checkpoint_hook(),
                    self.toast(Toast::new("Anlık görüntü kaydedildi.")),
                ]);
            }
            Act::CpRestored(_, Ok(list)) => {
                self.extra.suite.checkpoint_busy = false;
                self.extra.suite.checkpoints = list;
                return self.toast(Toast::new(
                    "Anlık görüntü geri yüklendi. Önceki hal listenin başında.",
                ));
            }
            Act::CpSilentLoaded(_, Ok(list)) => {
                self.extra.suite.checkpoints = list;
                self.extra.suite.checkpoint_failed.clear();
                return self.checkpoint_hook();
            }
            Act::CpSilentLoaded(_, Err(e)) => {
                if !e.is_empty() && self.extra.suite.checkpoint_failed != e {
                    self.extra.suite.checkpoint_failed = e.clone();
                    let title = "Otomatik anlık görüntü alınamadı.";
                    return self.toast(Toast::error(format!("{title} {e}")));
                }
            }
            Act::CpLoaded(_, Err(e)) | Act::CpCaptured(_, Err(e)) | Act::CpRestored(_, Err(e)) => {
                self.extra.suite.checkpoint_busy = false;
                return self.toast(Toast::error(e));
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn checkpoint_card(&self, c: Ink) -> El<'_> {
        let now = time::now();
        let rows = self.extra.suite.checkpoints.iter().map(|cp| {
            let when = time::ago(now.saturating_sub(cp.at));
            let sure = self.extra.suite.checkpoint_sure.as_ref() == Some(&cp.id);
            let press = Some(Act::CpRestore(cp.id.clone()).into());
            container(
                row![
                    column![
                        crate::lang::own(cut(&cp.label, 52))
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium)),
                        small(
                            format!("{when} · {}", &cp.tree[..cp.tree.len().min(8)]),
                            c.muted
                        )
                    ]
                    .spacing(2)
                    .width(Fill),
                    press_small(
                        if sure { "Eminim, geri al" } else { "Geri al" },
                        if sure { Look::Danger } else { Look::Outline },
                        press.filter(|_| !self.extra.suite.checkpoint_busy)
                    )
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let add_bar = row![
            field(
                "Anlık görüntü etiketi (isteğe bağlı)…",
                &self.extra.suite.checkpoint_label
            )
            .on_input(|s| Act::CpLabel(s).into())
            .on_submit(Act::CpCapture.into()),
            press(
                "Anlık görüntü al",
                Look::Primary,
                Some(Act::CpCapture.into())
            )
        ]
        .spacing(8)
        .align_y(Center);
        let empty = self
            .extra
            .suite
            .checkpoints
            .is_empty()
            .then(|| small("Henüz anlık görüntü yok.", c.muted));
        self.dialog(
            Dialog {
                sign: glyph("undo", c.fg, 18.),
                title: super::DialogKind::Checkpoints.title().into(),
                body: column![
                    small(
                        "Git geçmişini kirletmeden çalışma dosyalarının anlık görüntüsünü alır ve tek tıkla geri sarar (yerel ve SSH).",
                        c.muted
                    ),
                    small(
                        "Geri almadan önce şimdiki hal de kaydedilir. Sonradan eklenen dosyalar yerinde kalır.",
                        c.muted
                    ),
                    row![
                        small("Her mesajdan önce otomatik anlık görüntü al", c.fg),
                        space().width(Fill),
                        switch(
                            self.prefs.auto_checkpoint,
                            Act::CpAuto(!self.prefs.auto_checkpoint).into(),
                            c
                        )
                    ]
                    .align_y(Center),
                    add_bar,
                    empty,
                    Column::with_children(rows).spacing(6)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::CpRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 640.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #10 Project Profile (`huddlemux.toml`) ---
    pub(super) fn profile_key(&self) -> String {
        Self::profile_key_of(self.current())
    }
    pub(super) fn profile_key_of(t: &super::Tab) -> String {
        match &t.ssh {
            Some(s) => format!("ssh:{}:{}", s.space, t.chat.cwd.display()),
            None => t.chat.cwd.to_string_lossy().into_owned(),
        }
    }
    pub(super) fn read_profile(
        &self,
        t: &super::Tab,
        done: impl Fn(Result<ProjectProfile, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        self.suite_bridge_for(
            t,
            json!({"op":"profile","action":"read"}),
            |v| {
                let raw = v.to_string();
                let p = huddlemux_core::json::parse(raw.as_bytes())
                    .unwrap_or(huddlemux_core::json::Value::Null);
                Ok(ProjectProfile::decode(&p))
            },
            |dir| Ok(ProjectProfile::load(&dir)),
            done,
        )
    }

    fn consent(&self, key: &str) -> Option<String> {
        let p = self.extra.suite.profiles.get(key).filter(|p| p.present)?;
        Some(json!(["hooks-v2", key, p.encode()]).to_string())
    }
    pub(super) fn trusts_profile(&self, key: &str) -> bool {
        self.consent(key)
            .is_some_and(|id| huddlemux_core::workspace_meta::is_hook_trusted(&id))
    }
    fn checkpoint_hook(&self) -> Task<Msg> {
        let key = self.profile_key();
        if self.trusts_profile(&key)
            && let Some(p) = self.extra.suite.profiles.get(&key)
            && !p.on_checkpoint.trim().is_empty()
        {
            return self.run_trusted_hook(self.current(), p.on_checkpoint.trim().to_owned());
        }
        Task::none()
    }
    pub(super) fn profile_act(&mut self, act: Act) -> Task<Msg> {
        let key = self.profile_key();
        match act {
            Act::ProfileLoad => self.read_profile(self.current(), move |res| {
                Act::ProfileLoaded(key.clone(), res).into()
            }),
            Act::ProfileSeen(id, ok, key, profile) => self.profile_seen(id, ok, key, *profile),
            Act::ProfileInit => {
                let assistant = self.current().chat.connection.provider().bin().to_owned();
                let verify = self
                    .extra
                    .suite
                    .verify
                    .project
                    .as_ref()
                    .filter(|p| **p == self.automation_project(self.current()))
                    .map_or_else(String::new, |_| self.extra.suite.verify.command.clone());
                let (a2, v2) = (assistant.clone(), verify.clone());
                self.suite_bridge(
                    json!({"op":"profile","action":"init","assistant":assistant,"verify":verify}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(ProjectProfile::decode(&p))
                    },
                    move |dir| {
                        ProjectProfile::write_starter(&dir, &a2, &v2)?;
                        Ok(ProjectProfile::load(&dir))
                    },
                    move |res| Act::ProfileLoaded(key.clone(), res).into(),
                )
            }
            Act::ProfileApply => {
                let Some(p) = self.extra.suite.profiles.get(&key).cloned() else {
                    return Task::none();
                };
                if !p.present {
                    return Task::none();
                }
                if !p.verify.is_empty() && self.verifying() {
                    return self.toast(Toast::error("Doğrulama çalışıyor…"));
                }
                if !p.assistant.is_empty() {
                    // Its subscription, or the program itself for one that has none, like agy.
                    let to =
                        Provider::parse(&p.assistant).and_then(|p| Connection::resolve(p, None));
                    match to {
                        Ok(to) if to.provider() != self.current().chat.connection.provider() => {
                            return Task::batch([
                                self.switch_provider(to),
                                self.toast(Toast::new(
                                    "Geçişten sonra profili yeni sohbette uygula.",
                                )),
                            ]);
                        }
                        Err(e) => return self.toast(Toast::error(e)),
                        _ => {}
                    }
                }
                let mut tasks = Vec::new();
                let asked = [&p.held_mode, &p.mode].into_iter().find(|m| !m.is_empty());
                let asked = asked.cloned().unwrap_or_default();
                if !p.model.is_empty() {
                    tasks.push(self.update(Msg::Pick("model".into(), p.model)));
                }
                if !p.effort.is_empty() {
                    let level = self.effort_typed(&p.effort);
                    tasks.push(self.update(Msg::Pick("effort".into(), level)));
                }
                if let Some(mode) = huddlemux_core::mode::Mode::parse(&p.mode) {
                    tasks.push(self.update(crate::composer::modes::Act::Pick(mode).into()));
                }
                if !p.verify.is_empty() {
                    let _ = self.verify_act(Act::VerifyCmd(p.verify));
                    let _ = self.verify_act(Act::VerifyRetries(p.verify_retries));
                }
                let told = self.profile_applied(&asked);
                tasks.push(self.toast(told));
                Task::batch(tasks)
            }
            Act::ProfileRules(approve) => {
                let Some(p) = self.extra.suite.profiles.get(&key) else {
                    return Task::none();
                };
                let expected = p.encode();
                self.suite_bridge(
                    json!({"op":"profile-rules","expected":expected,"approve":approve}),
                    |_| Ok(()),
                    move |dir| {
                        huddlemux_core::rules::Rules::approve_project(&dir, &expected, approve)
                    },
                    |res| Act::ProfileGranted(res).into(),
                )
            }
            Act::ProfileGranted(Ok(())) => {
                self.toast(Toast::new("Proje komut izinleri güncellendi."))
            }
            Act::ProfileGranted(Err(e)) => self.toast(Toast::error(e)),
            Act::ProfileTrustHooks(trusted) => {
                let Some(id) = self.consent(&key) else {
                    return Task::none();
                };
                match huddlemux_core::workspace_meta::set_hook_trusted(&id, trusted) {
                    Ok(()) => {
                        let msg = if trusted {
                            "Bu projenin olay kancaları onaylandı."
                        } else {
                            "Bu projenin olay kancaları kapatıldı."
                        };
                        self.toast(Toast::new(msg))
                    }
                    Err(e) => self.toast(Toast::error(e)),
                }
            }
            Act::ProfileLoaded(k, Ok(prof)) => {
                self.extra.suite.profiles.insert(k, prof);
                Task::none()
            }
            Act::ProfileLoaded(_, Err(e)) => self.toast(Toast::error(e)),
            _ => Task::none(),
        }
    }

    /// A file never gives the mode that asks for nothing any more, and not every assistant has
    /// every mode. Then the profile was applied without the mode that it `asked` for.
    fn profile_applied(&self, asked: &str) -> Toast {
        use huddlemux_core::mode::{Mode, offered};
        let t = self.current();
        if asked.is_empty() || t.rights.mode.name() == asked {
            return Toast::new("Proje profili bu sohbete uygulandı.");
        }
        let mode = Mode::picked(asked);
        let name = mode.map_or(asked.into(), |mode| crate::lang::say(mode.label()));
        let here = |mode| t.governed() && offered(t.chat.connection).contains(&mode);
        Toast::error(if mode.is_some_and(here) {
            format!(
                "Proje profili uygulandı, ama “{name}” izni açılmadı. Bunu bir dosya açamaz, mesaj kutusundaki izin menüsünden kendin seç."
            )
        } else {
            format!("Proje profili uygulandı, ama “{name}” izni bu sohbette yok.")
        })
    }

    pub(super) fn profile_card(&self, c: Ink) -> El<'_> {
        let trusted = self.trusts_profile(&self.profile_key());
        let prof = self.extra.suite.profiles.get(&self.profile_key());
        let body: El<'_> = match prof.filter(|p| p.present) {
            Some(p) => column![
                small("Bu projede `huddlemux.toml` etkin:", c.success),
                small(format!("Asistan: {}", if p.assistant.is_empty() { "—" } else { &p.assistant }), c.fg),
                small(format!("Model: {}", if p.model.is_empty() { "—" } else { &p.model }), c.fg),
                small(format!("Çaba: {}", if p.effort.is_empty() { "—" } else { &p.effort }), c.fg),
                if p.held_mode.is_empty() {
                    small(format!("İzin modu: {}", if p.mode.is_empty() { "—" } else { &p.mode }), c.fg)
                } else {
                    small(format!("İzin modu: {} · Dosyadan alınmaz", p.held_mode), c.gold)
                },
                small(format!("Doğrulama komutu: {}", if p.verify.is_empty() { "—" } else { &p.verify }), c.fg),
                small(
                    format!(
                        "Olay kancaları: done={} · hata={}",
                        if p.on_turn_done.is_empty() {
                            "—"
                        } else {
                            &p.on_turn_done
                        },
                        if p.on_error.is_empty() {
                            "—"
                        } else {
                            &p.on_error
                        }
                    ),
                    c.muted,
                ),
                small(format!("on_checkpoint: {}",p.on_checkpoint),c.muted),
                small(format!("allow: {} · deny: {}",p.allow.join(", "),p.deny.join(", ")),c.fg),
                row![
                    press_small("Komut kurallarını onayla", Look::Outline,Some(Act::ProfileRules(true).into())),
                    press_small("Onayı kaldır", Look::Outline,Some(Act::ProfileRules(false).into()))
                ].spacing(8),
                row![
                    small("Bu projenin [hooks] komutlarına güven", c.fg),
                    space().width(Fill),
                    switch(
                        trusted,
                        Act::ProfileTrustHooks(!trusted)
                        .into(),
                        c
                    )
                ]
                .align_y(Center),
                press(
                    "Ayarları bu sohbete uygula",
                    Look::Primary,
                    Some(Act::ProfileApply.into()),
                ),
            ]
            .spacing(8)
            .into(),
            None => column![
                small(
                    "Bu projede henüz `huddlemux.toml` yok. Oluşturarak varsayılan asistan, çaba ve doğrulama komutunu sabitleyebilirsin.",
                    c.muted
                ),
                press("huddlemux.toml oluştur", Look::Primary, Some(Act::ProfileInit.into()))
            ]
            .spacing(10)
            .into(),
        };
        self.dialog(
            Dialog {
                sign: glyph("settings", c.fg, 18.),
                title: super::DialogKind::Profile.title().into(),
                body: column![body],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::ProfileLoad.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 560.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #11 Interactive MCP & Skills Manager ---
    pub(super) fn mcp_act(&mut self, act: Act) -> Task<Msg> {
        let active = self.panel_key(&self.extra.suite.mcp_request);
        match act {
            Act::McpLoaded(key, _)
            | Act::McpAdd(key)
            | Act::McpToggleServer(key, ..)
            | Act::McpToggleSkill(key, ..)
                if Some(key) != active
                    || !matches!(
                        self.extra.card,
                        Some(extra::Card::Suite(super::DialogKind::Mcp))
                    ) =>
            {
                return Task::none();
            }
            Act::McpName(s) => self.extra.suite.mcp_name = s,
            Act::McpTarget(s) => self.extra.suite.mcp_target = s,
            Act::McpRefresh => {
                if active.is_none() {
                    self.extra.suite.mcp_name.clear();
                    self.extra.suite.mcp_target.clear();
                }
                self.extra.suite.mcp = Default::default();
                let request = self.panel_request();
                let key = request.key;
                self.extra.suite.mcp_request = Some(request);
                self.extra.suite.mcp_busy = true;
                return self.suite_bridge(
                    json!({"op":"mcp","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(mcp_manage::decode(&p))
                    },
                    |dir| Ok(mcp_manage::inspect(&dir)),
                    move |res| Act::McpLoaded(key, res).into(),
                );
            }
            Act::McpAdd(key) => {
                let name = self.extra.suite.mcp_name.trim().to_owned();
                let target = self.extra.suite.mcp_target.trim().to_owned();
                if name.is_empty() || target.is_empty() {
                    return self.toast(Toast::error("MCP adı ve komut/URL gerekli."));
                }
                let (n2, t2) = (name.clone(), target.clone());
                return self.suite_bridge(
                    json!({"op":"mcp","action":"add","name":name,"target":target}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(mcp_manage::decode(&p))
                    },
                    move |dir| mcp_manage::add_server(&dir, &n2, &t2),
                    move |res| Act::McpLoaded(key, res).into(),
                );
            }
            Act::McpToggleServer(key, name, on) => {
                let n2 = name.clone();
                return self.suite_bridge(
                    json!({"op":"mcp","action":"toggle_server","name":name,"enabled":on}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(mcp_manage::decode(&p))
                    },
                    move |dir| mcp_manage::toggle_server(&dir, &n2, on),
                    move |res| Act::McpLoaded(key, res).into(),
                );
            }
            Act::McpToggleSkill(key, owner, name, on) => {
                let (o2, n2) = (owner.clone(), name.clone());
                return self.suite_bridge(
                    json!({"op":"mcp","action":"toggle_skill","owner":owner,"name":name,"enabled":on}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes()).unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(mcp_manage::decode(&p))
                    },
                    move |dir| mcp_manage::toggle_skill(&dir, &o2, &n2, on),
                    move |res| Act::McpLoaded(key, res).into(),
                );
            }
            Act::McpLoaded(_, Ok(inv)) => {
                let suite = &mut self.extra.suite;
                suite.mcp_busy = false;
                // What was typed is only gone once it stands in the list.
                if inv.servers.iter().any(|s| s.name == suite.mcp_name.trim()) {
                    suite.mcp_name.clear();
                    suite.mcp_target.clear();
                }
                suite.mcp = inv;
            }
            Act::McpLoaded(_, Err(e)) => {
                self.extra.suite.mcp_busy = false;
                return self.toast(Toast::error(e));
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn mcp_card(&self, c: Ink) -> El<'_> {
        let key = self
            .panel_key(&self.extra.suite.mcp_request)
            .unwrap_or_default();
        let empty = Default::default();
        let inv = if key == 0 {
            &empty
        } else {
            &self.extra.suite.mcp
        };
        let srv_rows = inv.servers.iter().map(|s| {
            container(
                row![
                    column![
                        crate::lang::own(s.name.clone())
                            .size(12.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium)),
                        small(cut(&s.target, 56), c.muted)
                    ]
                    .spacing(2)
                    .width(Fill),
                    switch(
                        s.enabled,
                        Act::McpToggleServer(key, s.name.clone(), !s.enabled).into(),
                        c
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
        let skill_rows = inv.skills.iter().take(40).map(|s| {
            // Keep the protocol key for toggles, including on older SSH hosts.
            let owner = match s.owner.as_str() {
                "Ortak" => crate::lang::say("Paylaşılan"),
                other => other.into(),
            };
            container(
                row![
                    container(small(format!("{} · {}", s.name, owner), c.fg)).width(Fill),
                    switch(
                        s.enabled,
                        Act::McpToggleSkill(key, s.owner.clone(), s.name.clone(), !s.enabled)
                            .into(),
                        c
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
        let add = row![
            field("Sunucu adı", &self.extra.suite.mcp_name)
                .width(150)
                .on_input(|s| Act::McpName(s).into()),
            field("Komut veya https:// URL", &self.extra.suite.mcp_target)
                .on_input(|s| Act::McpTarget(s).into())
                .on_submit(Act::McpAdd(key).into()),
            press("Ekle", Look::Primary, Some(Act::McpAdd(key).into()))
        ]
        .spacing(8)
        .align_y(Center);
        let no_srvs = inv
            .servers
            .is_empty()
            .then(|| small("Bu projede .mcp.json sunucusu yok.", c.muted));
        let no_skills = inv
            .skills
            .is_empty()
            .then(|| small("Kurulu beceri bulunamadı.", c.muted));
        self.dialog(
            Dialog {
                sign: glyph("tools", c.fg, 18.),
                title: super::DialogKind::Mcp.title().into(),
                body: column![
                    small(
                        "Proje `.mcp.json` sunucularını ve kurulu becerileri aç/kapat (yerel ve SSH).",
                        c.muted
                    ),
                    small(
                        "Sunucular yalnızca sende ve Claude Code için kapanır. Açık sohbetlerde asistan yeniden başlayınca geçerli olur.",
                        c.muted
                    ),
                    add,
                    small(format!("MCP Sunucuları ({})", inv.servers.len()), c.muted),
                    no_srvs,
                    Column::with_children(srv_rows).spacing(5),
                    small(format!("Beceriler ({})", inv.skills.len()), c.muted),
                    no_skills,
                    Column::with_children(skill_rows).spacing(5),
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::McpRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 680.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #13 Push-to-Talk Voice Dictation ---
    pub(super) fn voice_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::VoiceStart => {
                if self.extra.suite.voice_listening {
                    return Task::none();
                }
                let id = self.current().id;
                self.extra.suite.voice_listening = true;
                let english = self.prefs.language == crate::lang::Language::English;
                Task::batch([
                    self.toast(Toast::new("Dinleniyor… (konuş, bitince otomatik yazılır)")),
                    blocking(
                        move || huddlemux_core::voice::dictate_once(english, 10),
                        move |res| Act::VoiceDone(id, res).into(),
                    ),
                ])
            }
            Act::VoiceDone(id, Ok(spoken)) => {
                self.extra.suite.voice_listening = false;
                let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
                    // Preserve the transcript in a separate, unsent, folderless draft.
                    let chat = huddlemux_core::chat::Chat::at(
                        self.current().chat.connection,
                        Default::default(),
                        None,
                    )
                    .expect("a new chat");
                    self.serial += 1;
                    let mut tab = crate::app::Tab::new(
                        self.serial,
                        chat,
                        crate::lang::pick("Dikte", "Dictation").into(),
                    );
                    tab.draft = iced::widget::text_editor::Content::with_text(&spoken);
                    self.tabs.push(tab);
                    return self.toast(Toast::new(crate::lang::pick(
                        "Dikte yeni bir taslağa kaydedildi.",
                        "Dictation saved in a new draft.",
                    )));
                };
                let current = t.draft.text();
                let next = if current.trim().is_empty() {
                    spoken
                } else {
                    format!("{} {spoken}", current.trim_end())
                };
                t.draft = iced::widget::text_editor::Content::with_text(&next);
                if self.current().id == id {
                    crate::app::focus()
                } else {
                    Task::none()
                }
            }
            Act::VoiceDone(_, Err(e)) => {
                self.extra.suite.voice_listening = false;
                self.toast(Toast::error(e))
            }
            _ => Task::none(),
        }
    }

    // --- #14 Telegram / Discord / Webhook Notifications ---
    pub(super) fn hook_act(&mut self, act: Act) -> Task<Msg> {
        let h = &mut self.extra.suite.hook;
        match act {
            Act::HookEnabled(v) => {
                h.enabled = v;
                return self.keep_hook_switches();
            }
            Act::HookKind(k) => h.kind = k,
            Act::HookUrl(s) => h.url = s,
            Act::HookToken(s) => h.bot_token = s,
            Act::HookChatId(s) => h.chat_id = s,
            Act::HookTrigger(which, v) => {
                match which {
                    0 => h.on_done = v,
                    1 => h.on_error = v,
                    _ => h.on_approval = v,
                }
                return self.keep_hook_switches();
            }
            Act::HookSave => match self.extra.suite.hook.save() {
                Ok(()) => return self.toast(Toast::new("Dış bildirim ayarları kaydedildi.")),
                Err(e) => return self.toast(Toast::error(e)),
            },
            Act::HookTest => {
                if self.extra.suite.hook_testing {
                    return Task::none();
                }
                self.extra.suite.hook_testing = true;
                let hook = self.extra.suite.hook.clone();
                return blocking(
                    move || hook.send("Test", "Huddlemux dış bildirimi çalışıyor."),
                    |res| Act::HookSent(res).into(),
                );
            }
            Act::HookSent(Ok(())) => {
                self.extra.suite.hook_testing = false;
                return self.toast(Toast::new("Test bildirimi gönderildi."));
            }
            Act::HookSent(Err(e)) => {
                self.extra.suite.hook_testing = false;
                return self.toast(Toast::error(e));
            }
            _ => {}
        }
        Task::none()
    }

    /// They work at once, so they also have to be there after the next start.
    fn keep_hook_switches(&mut self) -> Task<Msg> {
        if !crate::platform::keeps() {
            return Task::none();
        }
        match self.extra.suite.hook.save_switches() {
            Ok(()) => Task::none(),
            Err(why) => self.toast(Toast::error(why)),
        }
    }

    pub(super) fn webhook_card(&self, c: Ink) -> El<'_> {
        let h = &self.extra.suite.hook;
        let kinds = [
            (
                "Telegram",
                h.kind == "telegram",
                Act::HookKind("telegram".into()).into(),
            ),
            (
                "Discord",
                h.kind == "discord",
                Act::HookKind("discord".into()).into(),
            ),
            (
                "Webhook",
                h.kind == "webhook",
                Act::HookKind("webhook".into()).into(),
            ),
        ];
        let fields: El<'_> = if h.kind == "telegram" {
            column![
                field("Telegram Bot Token (123456:ABC…)", &h.bot_token)
                    .on_input(|s| Act::HookToken(s).into()),
                field("Telegram Chat ID", &h.chat_id).on_input(|s| Act::HookChatId(s).into()),
            ]
            .spacing(8)
            .into()
        } else {
            field("https:// webhook adresi", &h.url)
                .on_input(|s| Act::HookUrl(s).into())
                .into()
        };
        let toggle_row = |label: &'static str, on: bool, idx: u8| {
            El::from(
                row![
                    small(label, c.fg),
                    space().width(Fill),
                    switch(on, Act::HookTrigger(idx, !on).into(), c)
                ]
                .align_y(Center),
            )
        };
        let triggers = container(
            column![
                toggle_row("Yanıt bitince", h.on_done, 0),
                toggle_row("Hata olunca", h.on_error, 1),
                toggle_row("İzin beklerken", h.on_approval, 2),
            ]
            .spacing(10),
        )
        .padding([10, 12])
        .width(Fill)
        .style(move |_| surface(c.sunken, c.line(), 10.));
        self.dialog(
            Dialog {
                sign: glyph("bell", c.fg, 18.),
                title: super::DialogKind::Webhook.title().into(),
                body: column![
                    row![
                        small("Dış bildirimleri aç", c.fg),
                        space().width(Fill),
                        switch(h.enabled, Act::HookEnabled(!h.enabled).into(), c)
                    ]
                    .align_y(Center),
                    segmented(kinds, c),
                    fields,
                    triggers,
                ],
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Test gönder",
                        Look::Outline,
                        (h.configured() && !self.extra.suite.hook_testing)
                            .then(|| Act::HookTest.into())
                    ),
                    press("Kaydet", Look::Primary, Some(Act::HookSave.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 600.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #15 Project Decision Log ---
    pub(super) fn decisions_act(&mut self, act: Act) -> Task<Msg> {
        let project = self.automation_project(self.current());
        if self.extra.suite.decision_project.as_ref() != Some(&project) {
            self.extra.suite.decision_project = Some(project.clone());
            self.extra.suite.decisions = DecisionLog::default();
            self.extra.suite.decision_input.clear();
        }
        match act {
            Act::DecInput(s) => self.extra.suite.decision_input = s,
            Act::DecAuto(v) => self.extra.suite.auto_decisions = v,
            Act::DecRefresh => {
                return self.suite_bridge(
                    json!({"op":"decisions","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(DecisionLog::decode(&p))
                    },
                    |dir| Ok(DecisionLog::load(&dir)),
                    move |res| Act::DecLoaded(project.clone(), res).into(),
                );
            }
            Act::DecAdd => {
                let text = self.extra.suite.decision_input.trim().to_owned();
                if text.len() < 6 {
                    return self.toast(Toast::error("En az 6 karakterlik bir karar yaz."));
                }
                self.extra.suite.decision_input.clear();
                let t2 = text.clone();
                return self.suite_bridge(
                    json!({"op":"decisions","action":"add","text":text,"auto":false}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(DecisionLog::decode(&p))
                    },
                    move |dir| {
                        let _lock = DecisionLog::lock(&dir)?;
                        let mut log = DecisionLog::load(&dir);
                        log.add(&t2, false);
                        log.save(&dir)?;
                        Ok(log)
                    },
                    move |res| Act::DecLoaded(project.clone(), res).into(),
                );
            }
            Act::DecRemove(id) => {
                return self.suite_bridge(
                    json!({"op":"decisions","action":"remove","item_id":id}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(DecisionLog::decode(&p))
                    },
                    move |dir| {
                        let _lock = DecisionLog::lock(&dir)?;
                        let mut log = DecisionLog::load(&dir);
                        log.remove(id);
                        log.save(&dir)?;
                        Ok(log)
                    },
                    move |res| Act::DecLoaded(project.clone(), res).into(),
                );
            }
            Act::DecInject(id) => {
                if let Some(d) = self.extra.suite.decisions.items.iter().find(|d| d.id == id) {
                    let note = format!("Proje kararı: {}", d.text);
                    let current = self.current().draft.text();
                    let next = if current.trim().is_empty() {
                        note
                    } else {
                        format!("{note}\n\n{current}")
                    };
                    self.tab().draft = iced::widget::text_editor::Content::with_text(&next);
                    self.extra.card = None;
                    return crate::app::focus();
                }
            }
            Act::DecLoaded(origin, Ok(log)) if origin == project => {
                self.extra.suite.decisions = log
            }
            Act::DecLoaded(_, Err(e)) => return self.toast(Toast::error(e)),
            _ => {}
        }
        Task::none()
    }

    pub(super) fn decisions_card(&self, c: Ink) -> El<'_> {
        let rows = self.extra.suite.decisions.items.iter().rev().map(|d| {
            container(
                row![
                    container(small(d.text.clone(), c.fg)).width(Fill),
                    press_small(
                        "Mesaja ekle",
                        Look::Outline,
                        Some(Act::DecInject(d.id).into())
                    ),
                    press_small("Sil", Look::Danger, Some(Act::DecRemove(d.id).into()))
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let add_bar = row![
            field("Yeni proje kararı ekle…", &self.extra.suite.decision_input)
                .on_input(|s| Act::DecInput(s).into())
                .on_submit(Act::DecAdd.into()),
            press("Ekle", Look::Primary, Some(Act::DecAdd.into()))
        ]
        .spacing(8)
        .align_y(Center);
        let empty = self
            .extra
            .suite
            .decisions
            .items
            .is_empty()
            .then(|| small("Henüz proje kararı yok.", c.muted));
        self.dialog(
            Dialog {
                sign: glyph("list", c.fg, 18.),
                title: super::DialogKind::Decisions.title().into(),
                body: column![
                    small(
                        "Projedeki mimari kararları saklar; yanıtlardaki “Karar:” satırlarını otomatik çıkarabilir (yerel ve SSH).",
                        c.muted
                    ),
                    row![
                        small("Yanıtlardan “Karar:” satırlarını otomatik topla", c.fg),
                        space().width(Fill),
                        switch(
                            self.extra.suite.auto_decisions,
                            Act::DecAuto(!self.extra.suite.auto_decisions).into(),
                            c
                        )
                    ]
                    .align_y(Center),
                    add_bar,
                    empty,
                    Column::with_children(rows).spacing(6)
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::DecRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 660.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod health_tests {
    use super::*;

    #[test]
    fn hidden_local_status_needs_no_background_samples() {
        let mut app = App::new().0;
        app.tab().chat.id = Some("history".into());
        app.right = false;
        assert!(!app.health_visible());
        app.right = true;
        app.prefs.tab = crate::panel::Tab::Details;
        assert!(app.health_visible());
        app.prefs.details_folded.push("chat".into());
        assert!(!app.health_visible());
    }
}
