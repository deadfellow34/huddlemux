//! Unified suite of multi-agent automation, workspace, safety, voice, webhook,
//! and project intelligence tools.
#[cfg(test)]
mod acceptance;
pub mod automation;
pub mod conflicts;
pub(crate) mod context;
pub mod continuity;
pub mod ghost;
pub mod guide;
pub mod history;
pub(crate) mod hub;
pub mod inbox;
pub mod intel_ui;
pub mod launcher;
pub mod map;
pub(crate) mod place;
pub mod pro_ui;
pub mod release;
pub mod resources;
pub mod timeline;
pub mod tools_ui;
pub mod workspace;
pub mod xray;

use crate::{
    app::{App, Msg, Tab, blocking},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, field, press, press_small, searching},
    theme::Ink,
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{
    checkpoint::{Checkpoint, Coming},
    github::Overview as GithubOverview,
    mcp_manage::Inventory as McpInventory,
    notify_hook::NotifyHook,
    ops::{CiRun, DiffHunk, FsEntry, PrComment, Services},
    profile::{DecisionLog, ProjectProfile},
    sysinfo::HostHealth,
    tunnel::Tunnel,
};
use iced::Task;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Instant,
};

/// Title shared by the Command Palette, top menu bar, and Tools Hub dialog.
pub(crate) const HUB_TITLE: &str = "Araçlar merkezi";

// Persist stable names, never enum ordinals. Unknown names cannot invoke commands.
macro_rules! tool_kinds {
    ($($name:ident,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum DialogKind { $($name,)* }
        impl DialogKind {
            #[cfg(test)]
            pub const ALL: &[Self] = &[$(Self::$name,)*];
            pub fn key(self) -> &'static str {
                match self { $(Self::$name => stringify!($name),)* }
            }
            pub fn named(key: &str) -> Option<Self> {
                match key {
                    $(stringify!($name) => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}

tool_kinds! {
    Guide,
    Resources,
    Timeline,
    Ghost,
    Continuity,
    Xray,
    Release,
    Map,
    Conflicts,
    Inbox,
    History,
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

struct PanelRequest {
    key: u64,
    tab: u64,
    project: automation::Project,
}

impl App {
    fn panel_request(&self) -> PanelRequest {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        PanelRequest {
            key: NEXT.fetch_add(1, Ordering::Relaxed),
            tab: self.current().id,
            project: self.automation_project(self.current()),
        }
    }

    /// Hands an answer on as long as the window shows the project that it is about.
    pub(super) fn answers_here(&self) -> impl Fn(Act) -> Msg + Clone + Send + 'static {
        let project = self.automation_project(self.current());
        move |answer| Act::For(project.clone(), Box::new(answer)).into()
    }

    fn panel_key(&self, request: &Option<PanelRequest>) -> Option<u64> {
        let request = request.as_ref()?;
        (request.tab == self.current().id
            && request.project == self.automation_project(self.current()))
        .then_some(request.key)
    }
}

#[derive(Default)]
pub struct Suite {
    mcp_request: Option<PanelRequest>,
    sym_request: Option<PanelRequest>,
    staged_request: Option<PanelRequest>,
    fs_request: Option<PanelRequest>,
    pub guide: guide::State,
    pub(crate) active_layout: guide::Active,
    pub resources: resources::State,
    pub timeline: timeline::State,
    pub ghost: ghost::State,
    pub continuity: continuity::State,
    pub xray: xray::State,
    pub release: release::State,
    pub map: map::State,
    pub conflicts: conflicts::State,
    pub inbox: inbox::State,
    pub history: history::State,
    hub_filter: String,
    launcher: launcher::Launcher,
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
    pub checkpoint_busy: bool,
    /// The one whose button has been pressed once.
    pub checkpoint_sure: Option<String>,
    /// Why the automatic one failed last. The same reason is told only once.
    pub checkpoint_failed: String,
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
    /// Last approval key notified via webhook, per tab.
    pub seen_approval: HashMap<u64, u64>,
}

#[derive(Clone, Debug)]
pub enum Act {
    Guide(guide::Action),
    Resources(resources::Action),
    Timeline(timeline::Action),
    Ghost(ghost::Action),
    Continuity(continuity::Action),
    Xray(xray::Action),
    Release(release::Action),
    Map(map::Action),
    Conflicts(conflicts::Action),
    Inbox(inbox::Action),
    History(history::Action),
    Flow(automation::Flow),
    /// An answer about one project, which must not land in another one.
    For(automation::Project, Box<Act>),
    Open(DialogKind),
    FilterTools(String),
    Launcher(launcher::Change),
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
    CouncilSynthesize(u64, bool),
    CouncilRetry(u64, usize),
    CouncilStop(u64),
    // #3 Smart Quota Failover
    FailoverNow,
    // #2 Auto-Verify
    VerifyCmd(String),
    VerifyRetries(u8),
    VerifyToggle(bool),
    VerifyRunNow,
    VerifyStop,
    VerifyDone(u64, Result<(bool, i32, String), String>),
    // #3 Sprint
    SprintStart,
    SprintRead(
        u64,
        automation::Project,
        bool,
        Result<crate::stored::Both, String>,
    ),
    SprintStop,
    // #4 GitHub + #7 CI + #8 PR Comments
    GithubRefresh,
    /// An answer about one project. The window may show another one by now.
    GithubFor(automation::Project, Box<Act>),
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
    PrCommentsLoaded(u64, Result<Vec<PrComment>, String>),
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
    TermStop,
    TermNew,
    TermSelect(usize),
    TermTmux(bool),
    TermSendKey(String),
    TermCapture,
    // #7 SSH Port Tunnels + #15 Web Preview Probe
    TunnelRemote(String),
    TunnelLocal(String),
    TunnelOpen(u16, u16),
    TunnelOpened(Result<String, String>),
    TunnelClose(usize),
    PreviewProbe(u16),
    Preview(workspace::preview::Action),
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
    CpLoaded(String, Result<Vec<Checkpoint>, String>),
    CpCaptured(String, Result<Vec<Checkpoint>, String>),
    CpRestored(String, Result<Vec<Checkpoint>, String>),
    CpSilentLoaded(String, Result<Vec<Checkpoint>, String>),
    // #10 Project Profile + #24 Trusted Hooks
    ProfileLoad,
    ProfileInit,
    ProfileApply,
    ProfileRules(bool),
    ProfileGranted(Result<(), String>),
    ProfileTrustHooks(bool),
    /// The profile of a chat whose reply is over, and whether that went well.
    ProfileSeen(u64, bool, String, Box<ProjectProfile>),
    ProfileLoaded(String, Result<ProjectProfile, String>),
    // #11 MCP & Skills
    McpRefresh,
    McpName(String),
    McpTarget(String),
    McpAdd(u64),
    McpToggleServer(u64, String, bool),
    McpToggleSkill(u64, String, String, bool),
    McpLoaded(u64, Result<McpInventory, String>),
    // #13 Voice Dictation
    VoiceStart,
    VoiceDone(u64, Result<String, String>),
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
    HunksLoaded(u64, bool, Result<(String, Vec<DiffHunk>), String>),
    HunkRevert(u64, usize),

    // #6 Secret Guard
    SecretRedactAndSend,
    SecretSendAnyway,
    SecretScanStaged,
    SecretStaged(u64, Result<huddlemux_core::git::leaks::Staged, String>),
    // #9 Symbols & #18 Web Docs
    Context(u64, context::Action),
    ContextDetails,
    CtxTab(u8),
    SymQuery(String),
    SymSearch,
    SymLoaded(u64, Result<huddlemux_core::symbols::Found, String>),
    SymInject(u64, String, usize),
    SymExtracted(u64, Result<String, String>),
    WebUrl(String),
    WebFetch,
    WebLoaded(Result<String, String>),
    WebInject,
    // #10 SSH File Browser
    FsList(String),
    FsListed(u64, Result<Vec<FsEntry>, String>),
    FsMore,
    FsRead(String),
    FsReadDone(u64, String, Result<String, String>),
    FsWritePath(String),
    FsWriteBody(String),
    FsWrite,
    FsWritten(String, Result<place::Wrote, String>),
    FsInject(u64),
    // #11 Fleet
    FleetCmd(String),
    FleetRun,
    FleetDone(Result<String, String>),
    // #12 Services / Docker
    ServicesRefresh,
    ServicesLoaded(Result<Services, String>),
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
    BackupPreview(
        u64,
        Result<huddlemux_core::workspace_meta::RestorePlan, String>,
    ),
    BackupDone(bool, Result<usize, String>),
    BackupReport(Result<(usize, Vec<&'static str>), String>),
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

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SendRoute {
    Send,
    Hold,
    Add,
    Live,
    Steer,
    Into(u64),
    Interrupt(Option<u64>),
    Edit(u64),
}

#[derive(PartialEq)]
pub(super) struct Submission {
    tab: u64,
    turn: u64,
    connection: huddlemux_core::connection::Connection,
    target: (String, Option<String>),
    route: SendRoute,
    prefix: String,
    text: String,
    files: Vec<crate::pictures::Shot>,
}

impl App {
    /// Returns `(project_dir, optional_ssh_space)` for starting new chats (Pipeline, Sprint, GitHub).
    pub(super) fn suite_target(&self) -> (String, Option<String>) {
        let target = self.automation_project(self.current());
        (target.dir, target.space)
    }

    fn secret_submission(&self, route: SendRoute) -> Option<Submission> {
        let t = self.current();
        let f = &t.followups;
        let (text, files) = match route {
            SendRoute::Into(id) | SendRoute::Interrupt(Some(id)) => {
                let row = f.queue.rows().iter().find(|row| row.id == id)?;
                (row.text.clone(), f.pictures(id).to_vec())
            }
            SendRoute::Edit(id) => {
                let (editing, text) = f.edit_text()?;
                if id != editing {
                    return None;
                }
                (text, f.edit_pictures.clone())
            }
            _ => {
                let written = t.written();
                (written.text, written.pictures)
            }
        };
        Some(Submission {
            tab: t.id,
            turn: t.turn,
            connection: t.chat.connection,
            target: self.suite_target(),
            route,
            prefix: t
                .carry
                .as_ref()
                .filter(|_| matches!(route, SendRoute::Send | SendRoute::Hold))
                .map(|carry| carry.prefix.clone())
                .unwrap_or_default(),
            text,
            files,
        })
    }

    pub(crate) fn suite_check_secrets(&mut self, route: SendRoute) -> bool {
        let Some(candidate) = self.secret_submission(route) else {
            return true;
        };
        let pro = &mut self.extra.suite.pro;
        if pro.approved.take().as_ref() == Some(&candidate) {
            return false;
        }
        // The lines are those of the user. The quotes before them were looked at already.
        let mut findings = huddlemux_core::handoff::scan(&candidate.text);
        findings.extend(huddlemux_core::handoff::scan(&candidate.prefix));
        if findings.is_empty() {
            return false;
        }
        pro.secret_findings = findings;
        pro.pending_send = Some(candidate);
        self.extra.card = Some(Card::Suite(DialogKind::Secrets));
        true
    }

    fn confirm_secret(&mut self, redact: bool) -> Task<Msg> {
        use crate::follow::Action;
        if !matches!(self.extra.card, Some(Card::Suite(DialogKind::Secrets))) {
            return Task::none();
        }
        let Some(pending) = self.extra.suite.pro.pending_send.take() else {
            return Task::none();
        };
        self.extra.suite.pro.secret_findings.clear();
        self.extra.card = None;
        let route = pending.route;
        if self.secret_submission(route).as_ref() != Some(&pending)
            || self.current().opening.pending()
            || self.pastes()
            || matches!(route, SendRoute::Hold) != self.current().runs_there()
            || matches!(route, SendRoute::Send) && self.current().busy
        {
            self.tab().error = "Gönderim değişti. Yeniden dene.".into();
            return Task::none();
        }
        let msg = match route {
            SendRoute::Send | SendRoute::Hold => Msg::Send,
            SendRoute::Add => Msg::Queue(Action::Add),
            SendRoute::Live => Msg::Queue(Action::AddLive),
            SendRoute::Steer => Msg::Queue(Action::Steer),
            SendRoute::Into(id) => Msg::Queue(Action::Into(id)),
            SendRoute::Edit(_) => Msg::Queue(Action::Save),
            SendRoute::Interrupt(id) => {
                Msg::Queue(Action::Interrupt(pending.tab, pending.turn, id))
            }
        };
        if redact {
            let safe = huddlemux_core::handoff::redact(&pending.text);
            let content = iced::widget::text_editor::Content::with_text(&safe);
            let t = self.tab();
            match route {
                SendRoute::Edit(id) => t.followups.editing = Some((id, content)),
                SendRoute::Into(_) | SendRoute::Interrupt(Some(_)) => return Task::none(),
                _ => {
                    if !pending.prefix.is_empty()
                        && let Some(carry) = &mut t.carry
                    {
                        for excerpt in carry.excerpts.iter_mut().filter(|e| e.selected) {
                            excerpt.text = huddlemux_core::secrets::redact(&excerpt.text);
                        }
                        carry.rebuild();
                    }
                    // The redacted text already contains the quotes and pasted blocks.
                    t.along = Default::default();
                    t.noting = None;
                    t.pasted = None;
                    t.draft = content;
                }
            }
        } else {
            self.extra.suite.pro.approved = Some(pending);
        }
        // Only synchronous dispatch may consume the exact approval. An early return
        // or deferred read must never authorize a later submission.
        let task = self.update(msg);
        self.extra.suite.pro.approved = None;
        task
    }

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
        req: Value,
        decode_ssh: impl FnOnce(Value) -> Result<T, String> + Send + 'static,
        local_fn: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
        done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        // Its sender lives as long as the work, so nobody stops it.
        let (goes_on, stop) = std::sync::mpsc::channel();
        let local = move |dir, _| {
            drop(goes_on);
            local_fn(dir)
        };
        self.suite_check(tab, req, stop, decode_ssh, local, done)
    }

    /// The same for work that takes long. It ends when the other side of `stop` is gone.
    fn suite_check<T: Send + 'static>(
        &self,
        tab: &Tab,
        mut req: Value,
        stop: std::sync::mpsc::Receiver<()>,
        decode_ssh: impl FnOnce(Value) -> Result<T, String> + Send + 'static,
        local_fn: impl FnOnce(std::path::PathBuf, std::sync::mpsc::Receiver<()>) -> Result<T, String>
        + Send
        + 'static,
        done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let Some(ssh) = &tab.ssh else {
            let dir = tab.chat.cwd.clone();
            return blocking(move || local_fn(dir, stop), done);
        };
        let Some(link) = self.ssh.links.get(&ssh.space).filter(|l| !l.pipe.closed()) else {
            return Task::done(done(Err(
                "SSH bağlantısı kapalı. Önce yeniden bağlan.".into()
            )));
        };
        if !link.knows("v20") || (req.get("item_id").is_some() && !link.knows("item-id-v1")) {
            return Task::done(done(Err(
                "Uzak bilgisayardaki Huddlemux bu özelliği desteklemiyor. Önce orayı güncelle."
                    .into(),
            )));
        }
        req["project"] = json!(link.root);
        let pipe = link.pipe.clone();
        // A message may follow at once, and the snapshot is of the files before it.
        let ahead = (req["action"] == "capture").then(|| pipe.clone().ahead(req.clone()));
        blocking(
            move || {
                // What was not run holds the sender of a request that nobody stops.
                let _local = local_fn;
                let ahead = ahead.unwrap_or_else(move || pipe.ahead(req));
                let (_, v) = ahead.collect(&stop)?;
                decode_ssh(v)
            },
            done,
        )
    }

    pub(crate) fn suite_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Context(id, action) => self.context_action(id, action),
            Act::ContextDetails => {
                self.extra.card = None;
                self.update(crate::details::Act::Open.into())
            }
            Act::Guide(event) => self.guide_act(event),
            Act::Flow(flow) => self.flow_act(flow),
            Act::For(project, answer) if project == self.automation_project(self.current()) => {
                self.suite_act(*answer)
            }
            Act::For(_, answer) => {
                self.extra.suite.pro.dropped(&answer);
                Task::none()
            }
            Act::Resources(event) => self.resources_act(event),
            Act::Timeline(event) => self.timeline_act(event),
            Act::Ghost(event) => self.ghost_act(event),
            Act::Continuity(event) => self.continuity_act(event),
            Act::Xray(event) => self.xray_act(event),
            Act::Release(event) => self.release_act(event),
            Act::Map(event) => self.map_act(event),
            Act::Conflicts(event) => self.conflicts_act(event),
            Act::Inbox(event) => self.inbox_act(event),
            Act::History(event) => self.history_act(event),
            Act::Launcher(change) => {
                let key = self.profile_key();
                if let Err(e) = self.extra.suite.launcher.apply(&key, change) {
                    return self.toast(Toast::error(e));
                }
                Task::none()
            }
            Act::FilterTools(filter) => {
                self.extra.suite.hub_filter = filter;
                self.hub_top()
            }
            Act::Open(kind) => {
                if self.extra.suite.pro.pending_send.take().is_some() {
                    self.extra.suite.pro.secret_findings.clear();
                }
                self.prime_tools();
                self.close_popup();
                let project = self.automation_project(self.current());
                self.extra.suite.pro.opens_in(project);
                self.extra.card = Some(Card::Suite(kind));
                match kind {
                    DialogKind::Backup => {
                        let p = &mut self.extra.suite.pro;
                        p.backup_preview = None;
                        p.backup_pass.clear();
                        p.backup_revision = p.backup_revision.wrapping_add(1);
                        Task::none()
                    }
                    DialogKind::Guide => self.guide_home(),
                    DialogKind::Resources => self.resources_act(resources::Action::Open),
                    DialogKind::Timeline => self.timeline_act(timeline::Action::Open),
                    DialogKind::Ghost => self.ghost_act(ghost::Action::Open),
                    DialogKind::Continuity => self.continuity_act(continuity::Action::Open),
                    DialogKind::Xray => self.xray_act(xray::Action::Open),
                    DialogKind::Release => self.release_act(release::Action::Open),
                    DialogKind::Map => self.map_act(map::Action::Open),
                    DialogKind::Sprint => self.refresh_sprint(false),
                    DialogKind::Pipeline if self.current().ssh.is_none() => {
                        self.scan_programs(false)
                    }
                    DialogKind::Conflicts => self.conflicts_act(conflicts::Action::Open),
                    DialogKind::Inbox => self.inbox_act(inbox::Action::Open),
                    DialogKind::History => self.history_act(history::Action::Open),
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
                    DialogKind::Context => {
                        self.extra.suite.sym_request = None;
                        self.extra.suite.pro.sym_hits.clear();
                        self.extra.suite.pro.sym_status = Default::default();
                        self.extra.suite.pro.ctx_tab = 2;
                        self.tab().context_pick = Default::default();
                        Task::none()
                    }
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
            | Act::VerifyStop
            | Act::VerifyRunNow
            | Act::VerifyDone(..) => self.verify_act(act),
            Act::SprintRead(..) | Act::SprintStart | Act::SprintStop => self.sprint_act(act),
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
            | Act::PrCommentsLoaded(..)
            | Act::GithubFor(..)
            | Act::PrCommentFix(_) => self.github_act(act),
            Act::SplitMode(_) | Act::SplitPick(..) | Act::SplitSend(_) | Act::SplitDraft(..) => {
                self.split_act(act)
            }
            Act::TermInput(_)
            | Act::TermRun
            | Act::TermDone(..)
            | Act::TermClear
            | Act::TermStop
            | Act::TermNew
            | Act::TermSelect(_)
            | Act::TermTmux(_)
            | Act::TermSendKey(_)
            | Act::TermCapture => self.term_act(act),
            Act::TunnelRemote(_)
            | Act::TunnelLocal(_)
            | Act::TunnelOpen(..)
            | Act::TunnelOpened(_)
            | Act::TunnelClose(_)
            | Act::PreviewProbe(_)
            | Act::Preview(_)
            | Act::PreviewSendError => self.tunnel_act(act),
            Act::HealthPoll | Act::HealthLoaded(..) => self.health_act(act),
            Act::CpRefresh
            | Act::CpLabel(_)
            | Act::CpAuto(_)
            | Act::CpCapture
            | Act::CpRestore(_)
            | Act::CpLoaded(..)
            | Act::CpCaptured(..)
            | Act::CpRestored(..)
            | Act::CpSilentLoaded(..) => self.checkpoint_act(act),
            Act::ProfileLoad
            | Act::ProfileInit
            | Act::ProfileRules(_)
            | Act::ProfileGranted(_)
            | Act::ProfileApply
            | Act::ProfileTrustHooks(_)
            | Act::ProfileSeen(..)
            | Act::ProfileLoaded(..) => self.profile_act(act),
            Act::McpRefresh
            | Act::McpName(_)
            | Act::McpTarget(_)
            | Act::McpAdd(_)
            | Act::McpToggleServer(..)
            | Act::McpToggleSkill(..)
            | Act::McpLoaded(..) => self.mcp_act(act),
            Act::VoiceStart | Act::VoiceDone(..) => self.voice_act(act),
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
            DialogKind::Resources => self.resources_card(c),
            DialogKind::Guide => self.guide_card(c),
            DialogKind::Timeline => self.timeline_card(c),
            DialogKind::Ghost => self.ghost_card(c),
            DialogKind::Continuity => self.continuity_card(c),
            DialogKind::Xray => self.xray_card(c),
            DialogKind::Release => self.release_card(c),
            DialogKind::Map => self.map_card(c),
            DialogKind::Conflicts => self.conflicts_card(c),
            DialogKind::Inbox => self.inbox_card(c),
            DialogKind::History => self.history_card(c),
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

    /// Periodic lifecycle hook run after each `App::update`.
    pub(crate) fn suite_follows(&mut self) -> Task<Msg> {
        if !cfg!(test) && !self.extra.suite.hook_loaded {
            self.extra.suite.hook = NotifyHook::load();
            self.extra.suite.hook_loaded = true;
        }
        Task::batch([
            self.turn_hooks_follow(),
            self.conflicts_follow(),
            self.pipeline_follows(),
            self.sprint_follows(),
            self.health_maybe_poll(),
        ])
    }

    fn wants_checkpoint(&self, prompt: &str) -> bool {
        self.prefs.auto_checkpoint && !prompt.trim().is_empty() && self.may_work()
    }
    /// An answer on this computer begins at once, but not before the snapshot is there: its
    /// worker finds this mark. Over SSH the other computer sets one itself.
    pub(crate) fn checkpoint_mark(&self, prompt: &str) -> Option<Coming> {
        let here = self.current().ssh.is_none() && crate::platform::keeps();
        let base = huddlemux_core::system::own().ok().filter(|_| here)?;
        self.checkpoint_mark_in(&base, prompt)
    }
    fn checkpoint_mark_in(&self, base: &Path, prompt: &str) -> Option<Coming> {
        let dir = &self.current().chat.cwd;
        // Without a mark the answer does not wait. That is no reason to hold it back.
        let mark = || Checkpoint::coming_in(base, dir).ok();
        self.wants_checkpoint(prompt).then(mark).flatten()
    }
    /// The snapshot that goes along with a message, if the user wants one before each. A queued
    /// message or one that goes by itself needs it as much as a typed one.
    pub(crate) fn checkpoint_before(
        &self,
        prompt: &str,
        mark: Option<Coming>,
    ) -> Option<Task<Msg>> {
        if !self.wants_checkpoint(prompt) {
            return None;
        }
        let label: String = prompt
            .lines()
            .next()
            .unwrap_or("Sohbet")
            .chars()
            .take(60)
            .collect();
        let origin = self.profile_key();
        Some(self.suite_bridge(
            json!({"op":"checkpoint","action":"capture","label":label}),
            |v| {
                let raw = v.to_string();
                let parsed = huddlemux_core::json::parse(raw.as_bytes())
                    .unwrap_or(huddlemux_core::json::Value::Null);
                Ok(huddlemux_core::checkpoint::decode_list(&parsed))
            },
            move |dir| {
                let _mark = mark;
                // Without Git there is nothing to say before every message.
                huddlemux_core::git::top(&dir).map_err(|_| String::new())?;
                Checkpoint::capture(&dir, &label)?;
                Ok(Checkpoint::list(&dir))
            },
            move |res| Act::CpSilentLoaded(origin.clone(), res).into(),
        ))
    }
}

#[cfg(test)]
mod tools_tests;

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
    fn voice_returns_to_its_tab_or_a_separate_unsent_draft() {
        let mut a = App::new().0;
        let id = a.current().id;
        a.serial += 1;
        a.tabs
            .push(Tab::new(a.serial, a.current().chat.clone(), "Other".into()));
        a.active = 1;
        let _ = a.voice_act(Act::VoiceDone(id, Ok("spoken".into())));
        assert_eq!(a.tabs[0].draft.text(), "spoken");
        assert!(a.current().draft.is_empty());
        a.tabs.remove(0);
        a.active = 0;
        let _ = a.voice_act(Act::VoiceDone(id, Ok("saved".into())));
        assert_eq!(a.tabs[1].draft.text(), "saved");
        assert!(a.current().draft.is_empty());
    }

    #[test]
    fn stale_project_cannot_install_inventory_or_append_symbols() {
        let mut a = App::new().0;
        a.extra.card = Some(Card::Suite(DialogKind::Mcp));
        let _ = a.mcp_act(Act::McpRefresh);
        let key = a.extra.suite.mcp_request.as_ref().unwrap().key;
        a.tab().chat.cwd.push("other");
        let _ = a.mcp_act(Act::McpLoaded(key, Ok(Default::default())));
        assert!(a.extra.suite.mcp_busy);
        a.extra.card = Some(Card::Suite(DialogKind::Context));
        let _ = a.pro_act(Act::SymSearch);
        let key = a.extra.suite.sym_request.as_ref().unwrap().key;
        a.tab().chat.cwd.push("another");
        let _ = a.pro_act(Act::SymExtracted(key, Ok("secret".into())));
        assert!(a.current().draft.is_empty());
    }

    #[test]
    fn failed_and_out_of_order_file_reads_leave_no_preview_to_inject() {
        let mut a = App::new().0;
        a.extra.card = Some(Card::Suite(DialogKind::Files));
        let _ = a.pro_act(Act::FsRead("a".into()));
        let first = a.extra.suite.fs_request.as_ref().unwrap().key;
        let loaded = Act::FsReadDone(first, "a".into(), Ok("a text".into()));
        let _ = a.pro_act(loaded.clone());
        assert_eq!(a.extra.suite.pro.fs_content, "a text");
        let _ = a.pro_act(Act::FsRead("b".into()));
        let next = a.extra.suite.fs_request.as_ref().unwrap().key;
        let _ = a.pro_act(loaded);
        let _ = a.pro_act(Act::FsReadDone(next, "b".into(), Err("failed".into())));
        let _ = a.pro_act(Act::FsInject(next));
        assert!(a.current().draft.is_empty());
        assert!(a.extra.suite.pro.fs_open_path.is_empty());
        assert!(a.extra.suite.pro.fs_content.is_empty());
    }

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
            ("/historypoints", DialogKind::History),
            ("/resources", DialogKind::Resources),
            ("/timeline", DialogKind::Timeline),
            ("/continuity", DialogKind::Continuity),
            ("/ghost", DialogKind::Ghost),
            ("/xray", DialogKind::Xray),
            ("/release", DialogKind::Release),
            ("/map", DialogKind::Map),
            ("/conflicts", DialogKind::Conflicts),
            ("/inbox", DialogKind::Inbox),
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
                ram_pct: Some(92),
                disk_free_gb: Some(120),
            },
        ));
        assert!(a.current_health_summary().unwrap().contains("RAM %92"));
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
        assert!(texts.iter().any(|t| t.contains("RAM %92")), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Sıcak noktalar"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Tur #2"), "{texts:?}");
        // Nothing runs out, so nothing is said.
        let calm = HostHealth {
            load: "1.4".into(),
            ram_pct: Some(52),
            disk_free_gb: Some(58),
        };
        let _ = a.suite_act(Act::HealthLoaded(String::new(), calm));
        let texts = Window::new().texts(&a);
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("RAM") || t.contains("Disk")),
            "{texts:?}"
        );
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
            found.iter().any(|t| t == "Work through the tasks"),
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
        assert_eq!(a.extra.suite.verify.max_retries, Some(5));
        let _ = a.suite_act(Act::VerifyRetries(0));
        assert_eq!(a.extra.suite.verify.max_retries, Some(0));
    }

    /// A quote is one line of the message, so the next line of a template seemed to be the
    /// value of an empty name. The question about it would come up without end.
    #[test]
    fn a_template_in_a_quote_raises_no_alarm_and_stays_whole_beside_a_key() {
        let mut a = App::new().0;
        let t = a.tab();
        t.chat.connection = Connection::Codex;
        t.chat.cwd = std::env::temp_dir();
        let template = "Şablon:\nGITHUB_TOKEN=\nDATABASE_URL=\nPORT=3000 ve diğer ayarlar";
        t.add_doc(Doc::new(true, template.into()));
        t.add_doc(Doc::new(false, "Tamam, ekledim.".into()));
        let _ = a.update(Msg::Switch(Connection::Claude));
        let id = a.current().id;
        let _ = a.update(Msg::Transfer(id, crate::transfer::Act::Go(true)));
        let carry = a.current().carry.clone().unwrap();
        let quote = carry.excerpts[0].line();
        let head = huddlemux_core::handoff::headed("Eski", "Codex");
        let chat = format!("{head}\n{quote}");
        a.tab().take_back(&format!("Devam et\n\n{chat}"));
        assert!(!a.suite_check_secrets(SendRoute::Send));
        // The line is the one of the user, whatever goes before it.
        let own = "Devam et\nDB_PASSWORD=";
        let words = format!("{own}cok-gizli-bir-deger");
        a.tab().draft = iced::widget::text_editor::Content::with_text(&words);
        let (worker, inbox) = crate::worker::Handle::idle();
        a.tab().worker = Some(worker);
        let _ = a.update(Msg::Send);
        assert!(inbox.try_recv().is_err());
        let found = &a.extra.suite.pro.secret_findings;
        assert_eq!(found.iter().map(|f| f.line).collect::<Vec<_>>(), [2]);
        let _ = a.suite_act(Act::SecretRedactAndSend);
        let crate::worker::Command::Send(request) = inbox.try_recv().unwrap().cmd else {
            panic!()
        };
        let safe = format!("{}{own}<REDACTED>\n\n{chat}", carry.prefix);
        assert_eq!(request.text, safe);
        assert!(a.extra.card.is_none());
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
