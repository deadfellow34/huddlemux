//! Unified suite of multi-agent automation, workspace, safety, voice, webhook,
//! and project intelligence tools.
pub mod automation;
pub mod intel_ui;
pub mod pro_ui;
pub mod tools_ui;
pub mod workspace;

use crate::{
    app::{App, Msg, Tab, blocking},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, badge, field, press, press_small, searching},
    theme::{Ink, surface, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{
    checkpoint::Checkpoint,
    github::Overview as GithubOverview,
    mcp_manage::Inventory as McpInventory,
    notify_hook::NotifyHook,
    ops::{CiRun, DiffHunk, FsEntry, PrComment, ServiceItem},
    profile::{DecisionLog, ProjectProfile},
    symbols::SymbolHit,
    sysinfo::HostHealth,
    tunnel::Tunnel,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, row},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

/// Title shared by the Command Palette, top menu bar, and Tools Hub dialog.
pub(crate) const HUB_TITLE: &str = "Araçlar merkezi";

/// Which modal dialog of the suite is currently open (inside `extra::Card::Suite`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Hub,
    Pipeline,
    Verify,
    Sprint,
    Github,
    Split,
    Terminal,
    Tunnels,
    Checkpoints,
    Profile,
    Mcp,
    Webhook,
    Decisions,
    Logs,
    Hunks,
    Secrets,
    Context,
    Files,
    Fleet,
    Services,
    Db,
    Prune,
    Tags,
    Backup,
    Intel,
}

#[derive(Default)]
pub struct Suite {
    hub_filter: String,
    /// Active orchestrator pipeline (#1 & #2).
    pub pipeline: automation::PipelineState,
    /// Auto-verify loop configuration & live state (#2).
    pub verify: automation::VerifyState,
    /// Autonomous sprint runner state (#3).
    pub sprint: automation::SprintState,
    /// Cached GitHub issues, PRs, Actions CI, PR comments (#4, #7, #8).
    pub github: workspace::GithubState,
    /// Multi-pane split view configuration (#5 & #8).
    pub split: workspace::SplitState,
    /// Embedded PTY + VT100 + tmux terminal sessions (#6, #13, #14, #15).
    pub term: workspace::TermState,
    /// Managed SSH `-L` port-forward tunnels (#7).
    pub tunnels: Arc<Mutex<Vec<Tunnel>>>,
    pub tunnel_port: String,
    pub tunnel_local: String,
    /// Host resource health keyed by space (`""` for local) (#8).
    pub health: HashMap<String, (HostHealth, Instant)>,
    pub health_asking: bool,
    /// Working-tree checkpoints (#9).
    pub checkpoints: Vec<Checkpoint>,
    pub checkpoint_label: String,
    pub auto_checkpoint: bool,
    pub checkpoint_busy: bool,
    /// Loaded `huddlemux.toml` profile per project key (#10 & #24).
    pub profiles: HashMap<String, ProjectProfile>,
    /// Interactive MCP & Skills inventory (#11).
    pub mcp: McpInventory,
    pub mcp_name: String,
    pub mcp_target: String,
    pub mcp_busy: bool,
    /// Local Push-to-Talk voice dictation status (#13).
    pub voice_listening: bool,
    /// Outbound Telegram / Discord / Webhook settings (#14).
    pub hook: NotifyHook,
    pub hook_loaded: bool,
    pub hook_testing: bool,
    /// Project decision log (#15).
    pub decisions: DecisionLog,
    pub(super) decision_project: Option<automation::Project>,
    pub decision_input: String,
    pub auto_decisions: bool,
    /// Pro suite tools state (Council, Custom Builder, Logs, Hunks, Secrets, Symbols, FS, Fleet, Services, DB, Prune, Tags, TTS, Backup).
    pub pro: pro_ui::ProState,
    /// Zero-token intelligence, Sandbox, A/B Arena, Clipboard Beam & Standup state.
    pub intel: intel_ui::IntelState,
    /// Last finished turn ID seen per tab.
    pub seen_done: HashMap<u64, u64>,
    /// Last approval key notified via webhook.
    pub seen_approval: u64,
}

#[derive(Clone, Debug)]
pub enum Act {
    Open(DialogKind),
    FilterTools(String),
    Intel(intel_ui::IntelAct),
    // #1 Pipeline + Council + #2 Custom Builder
    PipePrompt(String),
    PipePreset(u8),
    PipeStart,
    PipeStop,
    PipeTab(u8),
    CustomName(String),
    CustomRole(String),
    CustomConn(u8),
    CustomInstr(String),
    CustomAddStep,
    CustomSave,
    CustomDelete(usize),
    CustomRun(usize),
    CouncilPrompt(String),
    CouncilStart,
    CouncilSynthesize,
    // #3 Smart Quota Failover
    FailoverNow,
    // #2 Auto-Verify
    VerifyCmd(String),
    VerifyRetries(u8),
    VerifyToggle(bool),
    VerifyRunNow,
    VerifyDone(u64, Result<(bool, i32, String), String>),
    // #3 Sprint
    SprintStart,
    SprintStop,
    // #4 GitHub + #7 CI + #8 PR Comments
    GithubRefresh,
    GithubLoaded(Result<GithubOverview, String>),
    GithubSolve(u64, String),
    GithubPrTitle(String),
    GithubPrDraft(bool),
    GithubCreatePr,
    GithubPrCreated(Result<String, String>),
    GithubTab(u8),
    CiRefresh,
    CiLoaded(Result<Vec<CiRun>, String>),
    CiFetchLog(u64),
    CiLogLoaded(Result<String, String>),
    CiFixInChat,
    PrCommentsLoad(u64),
    PrCommentsLoaded(Result<Vec<PrComment>, String>),
    PrCommentFix(usize),
    // #5 Split-Pane
    SplitMode(u8),
    SplitPick(usize, u64),
    SplitSend(usize),
    SplitDraft(usize, String),
    // #6 + #13 + #14 Embedded VT100/tmux Terminal
    TermInput(String),
    TermRun,
    TermDone(automation::Project, usize, Result<String, String>),
    TermClear,
    TermNew,
    TermSelect(usize),
    TermTmux(bool),
    TermSendKey(String),
    TermCapture,
    // #7 SSH Port Tunnels + #15 Web Preview Probe
    TunnelRemote(String),
    TunnelLocal(String),
    TunnelOpen(u16, u16),
    TunnelClose(usize),
    PreviewProbe(u16),
    PreviewProbed(Result<String, String>),
    PreviewSendError,
    // #8 Host Health
    HealthPoll,
    HealthLoaded(String, HostHealth),
    // #9 Checkpoints
    CpRefresh,
    CpLabel(String),
    CpAuto(bool),
    CpCapture,
    CpRestore(String),
    CpLoaded(Result<Vec<Checkpoint>, String>),
    CpCaptured(Result<Vec<Checkpoint>, String>),
    CpRestored(Result<Vec<Checkpoint>, String>),
    CpSilentLoaded(Result<Vec<Checkpoint>, String>),
    // #10 Project Profile + #24 Trusted Hooks
    ProfileLoad,
    ProfileInit,
    ProfileApply,
    ProfileTrustHooks(bool),
    ProfileLoaded(String, Result<ProjectProfile, String>),
    // #11 MCP & Skills
    McpRefresh,
    McpName(String),
    McpTarget(String),
    McpAdd,
    McpToggleServer(String, bool),
    McpToggleSkill(String, String, bool),
    McpLoaded(Result<McpInventory, String>),
    // #13 Voice Dictation
    VoiceStart,
    VoiceDone(Result<String, String>),
    // #14 Outbound Webhooks
    HookEnabled(bool),
    HookKind(String),
    HookUrl(String),
    HookToken(String),
    HookChatId(String),
    HookTrigger(u8, bool),
    HookSave,
    HookTest,
    HookSent(Result<(), String>),
    // #15 Decisions
    DecRefresh,
    DecInput(String),
    DecAuto(bool),
    DecAdd,
    DecRemove(u64),
    DecInject(u64),
    DecLoaded(automation::Project, Result<DecisionLog, String>),
    // #4 Log Watcher
    LogSource(String),
    LogScan,
    LogLoaded(Result<String, String>),
    LogSendToChat,
    // #5 Single-Hunk Revert
    HunksRefresh,
    HunksLoaded(Result<Vec<DiffHunk>, String>),
    HunkRevert(usize),
    HunkReverted(Result<Vec<DiffHunk>, String>),
    // #6 Secret Guard
    SecretRedactAndSend,
    SecretSendAnyway,
    SecretScanStaged,
    // #9 Symbols & #18 Web Docs
    CtxTab(u8),
    SymQuery(String),
    SymSearch,
    SymLoaded(Result<Vec<SymbolHit>, String>),
    SymInject(String, usize),
    SymExtracted(Result<String, String>),
    WebUrl(String),
    WebFetch,
    WebLoaded(Result<String, String>),
    WebInject,
    // #10 SSH File Browser
    FsList(String),
    FsListed(Result<Vec<FsEntry>, String>),
    FsRead(String),
    FsReadDone(Result<String, String>),
    FsWritePath(String),
    FsWriteBody(String),
    FsWrite,
    FsWritten(Result<(), String>),
    FsInject,
    // #11 Fleet
    FleetCmd(String),
    FleetRun,
    FleetDone(Result<String, String>),
    // #12 Services / Docker
    ServicesRefresh,
    ServicesLoaded(Result<Vec<ServiceItem>, String>),
    ServiceOp(String, String),
    ServiceLogs(String),
    ServiceLogLoaded(Result<String, String>),
    ServiceLogSend,
    // #16 Read-Only DB Inspector
    DbTarget(String),
    DbSql(String),
    DbSchema,
    DbRun,
    DbDone(Result<String, String>),
    DbInject,
    // #17 Surgical Context Pruner
    PruneToggle(u64, u64),
    PruneFork,
    // #19 Tags & Workspaces
    TagInput(String),
    TagFilter(String),
    TagToggle(String),
    TagAddCustom,
    // #23 TTS
    SpeakMessage(usize),
    SpeakStop,
    // #25 Encrypted Backup
    BackupPass(String),
    BackupPath(String),
    BackupExport,
    BackupImport,
    BackupDone(bool, Result<usize, String>),
}

impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Suite(act).into()
    }
}

/// Returns a button that navigates back to the unified Tools Hub.
pub(super) fn back_to_hub<'a>() -> El<'a> {
    press(
        "Araçlar",
        Look::Plain,
        Some(Act::Open(DialogKind::Hub).into()),
    )
}

impl App {
    /// Returns `(project_dir, optional_ssh_space)` for starting new chats (Pipeline, Sprint, GitHub).
    pub(super) fn suite_target(&self) -> (String, Option<String>) {
        let target = self.automation_project(self.current());
        (target.dir, target.space)
    }

    /// #6 Secret Guard check run before `Msg::Send` (zero tokens, zero delay on clean messages).
    /// Returns `true` if a secret was detected and the confirmation card was opened.
    pub(crate) fn suite_check_secrets(&mut self, text: &str) -> bool {
        if cfg!(test) {
            return false;
        }
        if self.extra.suite.pro.secret_bypass_once {
            self.extra.suite.pro.secret_bypass_once = false;
            return false;
        }
        let findings = huddlemux_core::secrets::scan(text);
        if findings.is_empty() {
            return false;
        }
        self.extra.suite.pro.secret_findings = findings;
        self.extra.suite.pro.secret_pending_text = text.to_owned();
        self.extra.card = Some(Card::Suite(DialogKind::Secrets));
        true
    }

    /// Runs a JSON op either over the current SSH pipe (with `"project"` and `"v20"` check)
    /// or locally via `local_fn`.
    pub(crate) fn suite_bridge<T: Send + 'static>(
        &self,
        req: Value,
        decode_ssh: impl FnOnce(Value) -> Result<T, String> + Send + 'static,
        local_fn: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
        done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        self.suite_bridge_for(self.current(), req, decode_ssh, local_fn, done)
    }

    /// Background events belong to their originating tab, even after a focus change.
    fn suite_bridge_for<T: Send + 'static>(
        &self,
        tab: &Tab,
        mut req: Value,
        decode_ssh: impl FnOnce(Value) -> Result<T, String> + Send + 'static,
        local_fn: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
        done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        if let Some(ssh) = &tab.ssh {
            let Some(link) = self.ssh.links.get(&ssh.space).filter(|l| !l.pipe.closed()) else {
                return Task::done(done(Err(
                    "SSH bağlantısı kapalı. Önce yeniden bağlan.".into()
                )));
            };
            if !link.knows("v20") {
                return Task::done(done(Err(
                    "Uzak bilgisayardaki Huddlemux bu özelliği desteklemiyor. Önce orayı güncelle."
                        .into(),
                )));
            }
            req["project"] = json!(link.root);
            let pipe = link.pipe.clone();
            return blocking(
                move || {
                    let (_, v) = pipe.suite_request(req)?;
                    decode_ssh(v)
                },
                done,
            );
        }
        let dir = tab.chat.cwd.clone();
        blocking(move || local_fn(dir), done)
    }

    pub(crate) fn suite_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::FilterTools(filter) => {
                self.extra.suite.hub_filter = filter;
                Task::none()
            }
            Act::Open(kind) => {
                self.close_popup();
                self.extra.card = Some(Card::Suite(kind));
                match kind {
                    DialogKind::Github => self.suite_act(Act::GithubRefresh),
                    DialogKind::Checkpoints => self.suite_act(Act::CpRefresh),
                    DialogKind::Profile => self.suite_act(Act::ProfileLoad),
                    DialogKind::Mcp => self.suite_act(Act::McpRefresh),
                    DialogKind::Decisions => self.suite_act(Act::DecRefresh),
                    DialogKind::Prune => {
                        self.extra.suite.pro.prune_drop.clear();
                        Task::none()
                    }
                    DialogKind::Hunks => self.pro_act(Act::HunksRefresh),
                    DialogKind::Services => self.pro_act(Act::ServicesRefresh),
                    DialogKind::Files => self.pro_act(Act::FsList(String::new())),
                    DialogKind::Context => self.pro_act(Act::SymSearch),
                    DialogKind::Tags => {
                        self.ensure_tags_loaded();
                        Task::none()
                    }
                    DialogKind::Tunnels => {
                        if let Ok(mut list) = self.extra.suite.tunnels.lock() {
                            list.retain_mut(|t| t.alive());
                        }
                        Task::none()
                    }
                    DialogKind::Webhook => {
                        if !self.extra.suite.hook_loaded {
                            self.extra.suite.hook = NotifyHook::load();
                            self.extra.suite.hook_loaded = true;
                        }
                        Task::none()
                    }
                    DialogKind::Split => {
                        self.ensure_split_slots();
                        Task::none()
                    }
                    DialogKind::Terminal => {
                        self.prepare_terminal();
                        Task::none()
                    }
                    DialogKind::Intel => {
                        let tab = self.extra.suite.intel.tab;
                        self.intel_act(intel_ui::IntelAct::Tab(tab))
                    }
                    _ => Task::none(),
                }
            }
            Act::PipePrompt(_) | Act::PipePreset(_) | Act::PipeStart | Act::PipeStop => {
                self.pipeline_act(act)
            }
            Act::VerifyCmd(_)
            | Act::VerifyRetries(_)
            | Act::VerifyToggle(_)
            | Act::VerifyRunNow
            | Act::VerifyDone(..) => self.verify_act(act),
            Act::SprintStart | Act::SprintStop => self.sprint_act(act),
            Act::GithubRefresh
            | Act::GithubLoaded(_)
            | Act::GithubSolve(..)
            | Act::GithubPrTitle(_)
            | Act::GithubPrDraft(_)
            | Act::GithubCreatePr
            | Act::GithubPrCreated(_)
            | Act::GithubTab(_)
            | Act::CiRefresh
            | Act::CiLoaded(_)
            | Act::CiFetchLog(_)
            | Act::CiLogLoaded(_)
            | Act::CiFixInChat
            | Act::PrCommentsLoad(_)
            | Act::PrCommentsLoaded(_)
            | Act::PrCommentFix(_) => self.github_act(act),
            Act::SplitMode(_) | Act::SplitPick(..) | Act::SplitSend(_) | Act::SplitDraft(..) => {
                self.split_act(act)
            }
            Act::TermInput(_)
            | Act::TermRun
            | Act::TermDone(..)
            | Act::TermClear
            | Act::TermNew
            | Act::TermSelect(_)
            | Act::TermTmux(_)
            | Act::TermSendKey(_)
            | Act::TermCapture => self.term_act(act),
            Act::TunnelRemote(_)
            | Act::TunnelLocal(_)
            | Act::TunnelOpen(..)
            | Act::TunnelClose(_)
            | Act::PreviewProbe(_)
            | Act::PreviewProbed(_)
            | Act::PreviewSendError => self.tunnel_act(act),
            Act::HealthPoll | Act::HealthLoaded(..) => self.health_act(act),
            Act::CpRefresh
            | Act::CpLabel(_)
            | Act::CpAuto(_)
            | Act::CpCapture
            | Act::CpRestore(_)
            | Act::CpLoaded(_)
            | Act::CpCaptured(_)
            | Act::CpRestored(_)
            | Act::CpSilentLoaded(_) => self.checkpoint_act(act),
            Act::ProfileLoad
            | Act::ProfileInit
            | Act::ProfileApply
            | Act::ProfileTrustHooks(_)
            | Act::ProfileLoaded(..) => self.profile_act(act),
            Act::McpRefresh
            | Act::McpName(_)
            | Act::McpTarget(_)
            | Act::McpAdd
            | Act::McpToggleServer(..)
            | Act::McpToggleSkill(..)
            | Act::McpLoaded(_) => self.mcp_act(act),
            Act::VoiceStart | Act::VoiceDone(_) => self.voice_act(act),
            Act::HookEnabled(_)
            | Act::HookKind(_)
            | Act::HookUrl(_)
            | Act::HookToken(_)
            | Act::HookChatId(_)
            | Act::HookTrigger(..)
            | Act::HookSave
            | Act::HookTest
            | Act::HookSent(_) => self.hook_act(act),
            Act::DecRefresh
            | Act::DecInput(_)
            | Act::DecAuto(_)
            | Act::DecAdd
            | Act::DecRemove(_)
            | Act::DecInject(_)
            | Act::DecLoaded(..) => self.decisions_act(act),
            Act::Intel(a) => self.intel_act(a),
            other => self.pro_act(other),
        }
    }

    pub(crate) fn suite_card<'a>(&'a self, kind: DialogKind, c: Ink) -> El<'a> {
        match kind {
            DialogKind::Hub => self.hub_card(c),
            DialogKind::Pipeline => self.pipeline_card(c),
            DialogKind::Verify => self.verify_card(c),
            DialogKind::Sprint => self.sprint_card(c),
            DialogKind::Github => self.github_card(c),
            DialogKind::Split => self.split_card(c),
            DialogKind::Terminal => self.term_card(c),
            DialogKind::Tunnels => self.tunnel_card(c),
            DialogKind::Checkpoints => self.checkpoint_card(c),
            DialogKind::Profile => self.profile_card(c),
            DialogKind::Mcp => self.mcp_card(c),
            DialogKind::Webhook => self.webhook_card(c),
            DialogKind::Decisions => self.decisions_card(c),
            DialogKind::Logs => self.logs_card(c),
            DialogKind::Hunks => self.hunks_card(c),
            DialogKind::Secrets => self.secrets_card(c),
            DialogKind::Context => self.context_card(c),
            DialogKind::Files => self.fs_card(c),
            DialogKind::Fleet => self.fleet_card(c),
            DialogKind::Services => self.services_card(c),
            DialogKind::Db => self.db_card(c),
            DialogKind::Prune => self.prune_card(c),
            DialogKind::Tags => self.tags_card(c),
            DialogKind::Backup => self.backup_card(c),
            DialogKind::Intel => self.intel_dialog(c),
        }
    }

    /// Clean, spacious launcher grouping all advanced tools into 4 calm sections.
    pub(crate) fn suite_hub(&self, c: Ink) -> Column<'_, Msg> {
        let filter = &self.extra.suite.hub_filter;
        let query = crate::seek::Query::new(filter);
        let search = searching(
            field("Araç adı veya komut ara…", filter)
                .id("suite-tools-filter")
                .on_input(|s| Act::FilterTools(s).into()),
            c,
        );
        let entry =
            |icon: &'static str, title: &'static str, note: &'static str, kind: DialogKind| {
                let uses_agent = matches!(
                    kind,
                    DialogKind::Pipeline
                        | DialogKind::Sprint
                        | DialogKind::Verify
                        | DialogKind::Github
                        | DialogKind::Split
                );
                if !filter.trim().is_empty() {
                    let labels = crate::seek::plain(&format!(
                        "{title} {note} {} {}",
                        crate::lang::say(title),
                        crate::lang::say(note)
                    ));
                    query.score(&[(&labels, 1.)])?;
                }
                let line = row![
                    glyph(icon, c.fg, 16.),
                    column![
                        crate::lang::text(title)
                            .size(13.5)
                            .color(c.fg)
                            .font(weight(Weight::Medium)),
                        small(note, c.muted)
                    ]
                    .spacing(2)
                    .width(Fill),
                    uses_agent.then(|| badge("Ajan çağrısı", c.copper)),
                    press_small("Aç", Look::Outline, Some(Act::Open(kind).into()))
                ]
                .spacing(10)
                .align_y(Center);
                Some(El::from(
                    container(line)
                        .padding([8, 12])
                        .width(Fill)
                        .style(move |_| surface(c.sunken, c.line(), 9.)),
                ))
            };
        fn section<'a>(head: &'static str, rows: Vec<Option<El<'a>>>, c: Ink) -> Option<El<'a>> {
            rows.iter().any(Option::is_some).then(|| {
                column![
                    crate::lang::text(head)
                        .size(12.5)
                        .color(c.muted)
                        .font(weight(Weight::Semibold)),
                    Column::with_children(rows.into_iter().flatten()).spacing(5)
                ]
                .spacing(6)
                .into()
            })
        }
        let auto = section(
            "Otomasyon & Çoklu Ajan",
            vec![
                entry(
                    "swap",
                    "Orkestratör zinciri & Ajan Konseyi",
                    "Sabit şablonlar, özel zincir tasarımcısı ve 3’lü hakem konseyi (/pipeline)",
                    DialogKind::Pipeline,
                ),
                entry(
                    "check",
                    "Otomatik doğrulama döngüsü",
                    "Yanıt bitince test/derleme çalıştırıp hatayı asistana geri yollar (/verify)",
                    DialogKind::Verify,
                ),
                entry(
                    "clock",
                    "Otonom gece modu (Sprint)",
                    "İş panosundaki yapılacakları sırayla çalıştırıp raporlar (/sprint)",
                    DialogKind::Sprint,
                ),
                entry(
                    "bug",
                    "Canlı log & hata avcısı",
                    "Proje/Docker loglarındaki ERROR/PANIC bloklarını sıfır tokenla yakala (/logs)",
                    DialogKind::Logs,
                ),
            ],
            c,
        );
        let code = section(
            "Kod, Git & Güvenlik",
            vec![
                entry(
                    "branch",
                    "GitHub Issue, PR & Actions CI",
                    "Issue çöz, PR yorumlarını çek ve kırılan CI loglarını tek tıkla düzelt (/issues)",
                    DialogKind::Github,
                ),
                entry(
                    "diff",
                    "Blok bazlı geri alma (Hunk)",
                    "Dosyanın tamamını bozmadan tek bir diff bloğunu geri sar (/hunks)",
                    DialogKind::Hunks,
                ),
                entry(
                    "undo",
                    "Dosya anlık görüntüleri (Checkpoint)",
                    "Git geçmişini bozmadan çalışma dosyalarını kaydet ve geri al (/checkpoints)",
                    DialogKind::Checkpoints,
                ),
                entry(
                    "shield",
                    "Gizli bilgi & sızıntı koruması",
                    "API anahtarı, özel anahtar ve .env sızıntılarını gönderim/commit öncesi yakala (/secrets)",
                    DialogKind::Secrets,
                ),
            ],
            c,
        );
        let infra = section(
            "Çalışma Alanı, SSH & Altyapı",
            vec![
                entry(
                    "columns",
                    "Çoklu bölünmüş ekran (Split-Pane)",
                    "Yerel ve farklı SSH sohbetlerini 2×1 veya 2×2 aynı anda yönet (/split)",
                    DialogKind::Split,
                ),
                entry(
                    "shell",
                    "Gömülü terminal (VT100 & tmux)",
                    "Renkli VT100 ızgaralı ve kalıcı tmux oturumlu terminal (/term)",
                    DialogKind::Terminal,
                ),
                entry(
                    "folder",
                    "Dosya gezgini & aktarım (Yerel & SSH)",
                    "Uzak SSH ve yerel proje dosyalarını oku, mesaja ekle veya yaz (/files)",
                    DialogKind::Files,
                ),
                entry(
                    "globe",
                    "SSH port tünelleri & canlı önizleme",
                    "Uzak sunucudaki portları aç ve HTTP önizleme hatalarını denetle (/ports)",
                    DialogKind::Tunnels,
                ),
                entry(
                    "server",
                    "Docker, servisler & açık portlar",
                    "Konteynerleri başlat/durdur, logları incele ve dinleyen portları gör (/services)",
                    DialogKind::Services,
                ),
                entry(
                    "server",
                    "Çoklu sunucu filosu (Fleet)",
                    "Kayıtlı SSH sunucularının sağlığını gör ve bakım komutu çalıştır (/fleet)",
                    DialogKind::Fleet,
                ),
                entry(
                    "table",
                    "Veritabanı şema & salt-okunur sorgu",
                    "SQLite/Postgres şemasını incele ve güvenli SELECT sorgusu çalıştır (/db)",
                    DialogKind::Db,
                ),
            ],
            c,
        );
        let ctx = section(
            "Bağlam, Proje & Ayarlar",
            vec![
                entry(
                    "search",
                    "Akıllı bağlam araçları (@fn & @url)",
                    "Sadece tek fonksiyon gövdesi veya temiz web dokümanı ekle — token tasarrufu (/context)",
                    DialogKind::Context,
                ),
                entry(
                    "bars",
                    "Cerrahi bağlam budama",
                    "Gereksiz ağır mesajları ayıklayıp hafif yeni sohbetle devam et (/prune)",
                    DialogKind::Prune,
                ),
                entry(
                    "list",
                    "Proje karar defteri",
                    "Mimari kararları sakla ve sohbetlere ekle (/decisions)",
                    DialogKind::Decisions,
                ),
                entry(
                    "list",
                    "Sohbet etiketleri & çalışma alanları",
                    "Sohbetleri Acil, Bug, Refactor gibi etiketlerle grupla (/tags)",
                    DialogKind::Tags,
                ),
                entry(
                    "settings",
                    "Proje profili & olay kancaları (huddlemux.toml)",
                    "Proje varsayılanları ve onaylı [hooks] otomasyonu (/profile)",
                    DialogKind::Profile,
                ),
                entry(
                    "tools",
                    "MCP & Beceri yöneticisi",
                    "Proje .mcp.json sunucularını ve becerileri aç/kapat (/mcp)",
                    DialogKind::Mcp,
                ),
                entry(
                    "bell",
                    "Telegram / Discord / Webhook bildirimleri",
                    "Yanıt, hata ve izin beklerken dış kanala haber gönder (/notify)",
                    DialogKind::Webhook,
                ),
                entry(
                    "shield",
                    "Şifreli ayar yedekleme & geri yükleme",
                    "Tema, kısayollar, kurallar ve istemleri parolayla şifreleyip taşı (/backup)",
                    DialogKind::Backup,
                ),
                entry(
                    "tools",
                    "Sandbox & Akıllı Araçlar",
                    "İzole Sandbox, Hata Hafızası, Kural Çıkarıcı, Paket Kalkanı, A/B Arena, Rapor & SSH Pano (/sandbox)",
                    DialogKind::Intel,
                ),
            ],
            c,
        );
        let sections = [auto, code, infra, ctx];
        let empty = sections.iter().all(Option::is_none);
        column![
            search,
            empty.then(|| small("Eşleşen araç bulunamadı.", c.muted))
        ]
        .extend(sections.into_iter().flatten())
    }

    fn hub_card(&self, c: Ink) -> El<'_> {
        self.dialog(
            Dialog {
                sign: glyph("tools", c.fg, 18.),
                title: HUB_TITLE.into(),
                body: self.suite_hub(c),
                bar: row![press(
                    "Kapat",
                    Look::Outline,
                    Some(extra::Act::Leave.into())
                )],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    /// Periodic lifecycle hook run after each `App::update`.
    pub(crate) fn suite_follows(&mut self) -> Task<Msg> {
        if !cfg!(test) && !self.extra.suite.hook_loaded {
            self.extra.suite.hook = NotifyHook::load();
            self.extra.suite.hook_loaded = true;
        }
        Task::batch([
            self.turn_hooks_follow(),
            self.pipeline_follows(),
            self.sprint_follows(),
            self.health_maybe_poll(),
        ])
    }

    /// Runs before a user message is sent (auto-checkpoint if enabled, silently skipping non-git/read-only).
    pub(crate) fn suite_before_send(&mut self, prompt: &str) -> Task<Msg> {
        self.maybe_suggest_rule(prompt);
        if !self.extra.suite.auto_checkpoint || prompt.trim().is_empty() || !self.may_work() {
            return Task::none();
        }
        if self.current().ssh.is_none() && self.repo().is_none() {
            return Task::none();
        }
        let label: String = prompt
            .lines()
            .next()
            .unwrap_or("Sohbet")
            .chars()
            .take(60)
            .collect();
        self.suite_bridge(
            json!({"op":"checkpoint","action":"capture","label":label}),
            |v| {
                let raw = v.to_string();
                let parsed = huddlemux_core::json::parse(raw.as_bytes())
                    .unwrap_or(huddlemux_core::json::Value::Null);
                Ok(huddlemux_core::checkpoint::decode_list(&parsed))
            },
            move |dir| {
                let _ = Checkpoint::capture(&dir, &label);
                Ok(Checkpoint::list(&dir))
            },
            |res| Act::CpSilentLoaded(res).into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{Doc, Msg},
        testing::Window,
    };
    use huddlemux_core::{
        archive::ledger::{Ledger, Turn},
        connection::Connection,
        index::Stats,
        model::Tokens,
    };
    use iced::Size;

    #[test]
    fn all_suite_slash_commands_open_and_render_cleanly() {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(Size::new(1280., 800.)));
        a.tab().chat.cwd = std::env::temp_dir();
        a.tab().add_doc(Doc::new(
            false,
            "Dev server running at http://localhost:5173".into(),
        ));
        let _ = a.update(Msg::New(Connection::Claude));
        a.tab().chat.cwd = std::env::temp_dir();

        let cmds = [
            ("/tools", DialogKind::Hub),
            ("/pipeline", DialogKind::Pipeline),
            ("/verify", DialogKind::Verify),
            ("/sprint", DialogKind::Sprint),
            ("/issues", DialogKind::Github),
            ("/prs", DialogKind::Github),
            ("/ci", DialogKind::Github),
            ("/split", DialogKind::Split),
            ("/term", DialogKind::Terminal),
            ("/ports", DialogKind::Tunnels),
            ("/checkpoints", DialogKind::Checkpoints),
            ("/profile", DialogKind::Profile),
            ("/mcp", DialogKind::Mcp),
            ("/notify", DialogKind::Webhook),
            ("/decisions", DialogKind::Decisions),
            ("/logs", DialogKind::Logs),
            ("/hunks", DialogKind::Hunks),
            ("/secrets", DialogKind::Secrets),
            ("/context", DialogKind::Context),
            ("/files", DialogKind::Files),
            ("/fleet", DialogKind::Fleet),
            ("/services", DialogKind::Services),
            ("/db", DialogKind::Db),
            ("/prune", DialogKind::Prune),
            ("/tags", DialogKind::Tags),
            ("/backup", DialogKind::Backup),
        ];
        for (cmd, expected) in cmds {
            let _ = a.slash(cmd);
            assert!(
                matches!(a.extra.card, Some(Card::Suite(k)) if k == expected),
                "{cmd} did not open {expected:?}"
            );
            let texts = Window::new().texts(&a);
            assert!(!texts.is_empty(), "{cmd} produced empty UI");
        }
        // Render all 3 tabs of Pipeline (Presets / Custom Builder / Council)
        let _ = a.slash("/pipeline");
        for t in 0..=2 {
            let _ = a.suite_act(Act::PipeTab(t));
            assert!(!Window::new().texts(&a).is_empty());
        }
        // Render all 3 tabs of GitHub (Issue & PR / Actions CI / PR Comments)
        let _ = a.slash("/issues");
        for t in 0..=2 {
            let _ = a.suite_act(Act::GithubTab(t));
            assert!(!Window::new().texts(&a).is_empty());
        }
        // Render both tabs of Context (Symbols / Web URL)
        let _ = a.slash("/context");
        for t in 0..=1 {
            let _ = a.suite_act(Act::CtxTab(t));
            assert!(!Window::new().texts(&a).is_empty());
        }
        // Verify /term tmux toggle + VT100 + ANSI spans
        let _ = a.slash("/term");
        let _ = a.suite_act(Act::TermTmux(true));
        assert!(!Window::new().texts(&a).is_empty());
        let spans = workspace::ansi_spans("\x1b[32mOK\x1b[0m plain \x1b[1;31mERR\x1b[0m", a.ink());
        assert_eq!(spans.len(), 3);
    }

    #[test]
    fn host_health_and_token_hotspots_render_in_details_without_cluttering_header() {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(Size::new(1280., 800.)));
        a.tab().chat.cwd = std::env::temp_dir();
        a.tab().add_doc(Doc::new(true, "Merhaba".into()));
        let _ = a.suite_act(Act::HealthLoaded(
            String::new(),
            HostHealth {
                load: "1.4".into(),
                ram_pct: Some(52),
                disk_free_gb: Some(120),
            },
        ));
        assert!(a.current_health_summary().unwrap().contains("RAM %52"));
        let make_turn = |tok: u64, tools: u64| Turn {
            at: 100,
            stats: Stats {
                tokens: Tokens {
                    total: tok,
                    ..Tokens::default()
                },
                ..Stats::default()
            },
            tools,
        };
        let ledger = Ledger {
            stats: Stats {
                tokens: Tokens {
                    total: 150_000,
                    ..Tokens::default()
                },
                ..Stats::default()
            },
            turns: vec![make_turn(30_000, 2), make_turn(120_000, 9)],
            whole: true,
            ..Ledger::default()
        };
        let _ = a.update(crate::details::Act::Open.into());
        a.tab().book.told = Some(Box::new(ledger));
        let texts = Window::new().texts(&a);
        assert!(texts.iter().any(|t| t.contains("RAM %52")), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Sıcak noktalar"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Tur #2"), "{texts:?}");
    }

    #[test]
    fn tools_filter_preserves_keyboard_focus_and_finds_localized_commands() {
        let mut a = App::new().0;
        let _ = a.suite_act(Act::Open(DialogKind::Hub));
        let mut window = Window::new();
        window.texts(&a);
        window.next(&a);
        for letter in ["d", "o", "g", "r", "u"] {
            for msg in window.press(&a, letter, iced::keyboard::Modifiers::empty()) {
                let _ = a.update(msg);
            }
        }
        assert_eq!(a.extra.suite.hub_filter, "dogru");
        let found = window.texts(&a);
        assert!(found.iter().any(|t| t.contains("/verify")));
        assert!(!found.iter().any(|t| t.contains("/sprint")));
        a.prefs.language = crate::lang::Language::English;
        let _ = a.suite_act(Act::FilterTools("night mode".into()));
        let found = window.texts(&a);
        a.prefs.language = crate::lang::Language::Turkish;
        assert!(
            found.iter().any(|t| t == "Autonomous night mode (Sprint)"),
            "{found:?}"
        );
        assert!(found.iter().any(|t| t == "Agent call"));
        let _ = a.suite_act(Act::FilterTools("/sandbox".into()));
        assert!(window.texts(&a).iter().any(|t| t.contains("/sandbox")));
    }

    #[test]
    fn pipeline_presets_and_verify_config_work() {
        let (mut a, _) = App::new();
        for p in 0..=2 {
            let _ = a.suite_act(Act::PipePreset(p));
            assert!(a.extra.suite.pipeline.steps.len() >= 2);
        }
        let _ = a.slash("/verify cargo check");
        assert!(a.extra.suite.verify.enabled);
        assert_eq!(a.extra.suite.verify.command, "cargo check");
        let _ = a.suite_act(Act::VerifyRetries(99));
        assert_eq!(a.extra.suite.verify.max_retries, 5);
    }

    #[test]
    fn suite_target_uses_remote_folder_over_ssh() {
        let mut a = App::new().0;
        let local = std::env::temp_dir();
        a.tab().chat.cwd = local.clone();
        a.ssh_saved();
        a.far("Mac", local.clone());
        let (dir, space) = a.suite_target();
        assert!(!dir.is_empty() && dir != local.to_string_lossy());
        assert!(space.is_some());
    }
}
