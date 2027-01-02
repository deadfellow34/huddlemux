use crate::{
    composer::{Choice, Line, Listing, Mention, Recall, modes, usual::FIRST},
    data::{self, Library, Store, Usage},
    git::{self, Of},
    layout::Heights,
    notes::Notes,
    palette::{Level, Move, Palette},
    pictures::{self, Shot},
    platform::Prefs,
    preferences::{Depth, Set},
    sidebar::act::Naming,
    steady,
    story::{Piece, past},
    toast::{Copied, Toast},
    turn::{Attempt, Phase},
    work::{Approval, Git, ResultView, Shared, TaskList},
    worker::{self, Bus, Command, Handle, Input, Output, Request, Snapshot, Wire},
};
use huddlemux_core::{
    chat::{Chat, Message},
    connection::Connection,
    files::Files,
    jobs::SHELL_SIGN,
    progress::Detail,
    servers,
    stream::{CommandInfo, Event, Settings, Tool},
    system,
};
use iced::{
    Subscription, Task,
    keyboard::{self, Key, key::Named},
    mouse,
    widget::{operation, scrollable, text_editor},
    window,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic},
    time::{Duration, Instant},
};

/// Coming back to the window reads the archive again after this long.
pub(crate) const ARCHIVE_AGE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Chat,
    Remote,
    Connections,
    Settings,
    Usage,
    Git,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsTab {
    General,
    Look,
    Chat,
    Persona,
    Keys,
    Copies,
    Storage,
    Sync,
    Tools,
    About,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Menu {
    Providers,
    Model,
    Effort,
    AgentLimit,
    CustomLimit,
    Mode,
    Detail,
    Commands,
    /// Photos and files for the message.
    Add,
    /// Where a new chat works.
    Place,
    /// Drafts that were set aside.
    Drafts,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Left,
    Right,
    Bottom,
    /// The list of the Git page.
    Git,
}
#[derive(Debug, Clone)]
pub enum Msg {
    /// A question that nobody waits for, by its chat and turn.
    Queue(crate::follow::Action),
    /// A chat in a copy of its project.
    Apart(crate::apart::Act),
    Returned(crate::returned::Act),
    /// A question beside the chat.
    Side(crate::side::Act),
    /// Saved prompts and drafts that were set aside.
    Shelf(crate::shelf::Act),
    Along(crate::along::Act),
    /// Words that are marked in the chat.
    Quote(crate::quote::Act),
    /// What a turn changed in the folder.
    Touched(crate::touched::Act),
    OutputQuestion(String),
    AskOutput(usize, &'static str),
    ReviewPreview,
    AddFinding(String),
    Ssh(Arc<crate::ssh::Ui>),
    /// Scrolls the list with this name on.
    Further(&'static str),
    Popup(Option<Popup>),
    /// Where the dots of a message stand, for the menu that opens there.
    PopupAt(Option<iced::Rectangle>),
    Editor(crate::open::Open),
    Terminal(crate::terminal::Act),
    Walk(crate::walk::Act),
    Renewed(crate::renewed::Act),
    Broken(crate::broken::Act),
    After(crate::held::Act),
    Shortcut(Box<Msg>),
    Viewport(u64, f32),
    SettingsIndex,
    /// Closes the settings, whatever a page of them still asks.
    SettingsDone,
    ComposerSize(u64, iced::Rectangle),
    Peer(crate::remote::Ui),
    Versions(crate::preferences::VersionsAct),
    System(iced::theme::Mode),
    Init(Box<(Prefs, Notes)>),
    Choose,
    /// Chats without a project.
    Free(crate::free::Act),
    Project(Option<PathBuf>),
    New(Connection),
    Switch(Connection),
    /// The same because this message got no answer here.
    Relieve(Connection, u64),
    /// The form before a chat goes on with another assistant, and the chat it is for.
    Transfer(u64, crate::transfer::Act),
    /// Another chat begins at a message of this one.
    Branch(crate::branch::Act),
    RemoveContext,
    /// Puts back what `RemoveContext` took out of this chat.
    BringContext(u64),
    Open(usize),
    Focus(u64),
    ReviewRequests(u64),
    ReturnToDraft(u64),
    Close(u64),
    /// The next open chat, or the one before.
    Cycle(bool),
    Do(crate::shortcuts::Do),
    NextFocus(bool),
    Escape,
    /// The same key press when a field or marked words have taken it. It closes what is in
    /// front, but gives no answer and leaves no page.
    Mild(Box<Msg>),
    Tick,
    Size(iced::Size),
    Drag(Drag),
    Move(iced::Point),
    Release,
    Indexed(u64, Result<Arc<Library>, String>),
    Refresh,
    Scope(bool),
    Palette(Move),
    ArchiveScroll(f32),
    /// List one project in the sidebar, or all of them.
    Only(Option<PathBuf>),
    /// The system asks for less motion, or no longer.
    Calm(bool),
    /// Nothing but Cmd or Ctrl is held, or no longer.
    Held(keyboard::Modifiers),
    /// It has been held long enough to show the numbers.
    Numbers(u64),
    /// Open the nth chat of the sidebar.
    Nth(usize),
    /// The window got or lost the keyboard.
    Window(bool),
    /// Ages and day headings of the sidebar moved on.
    Minute,
    /// Something from the row menu of a chat.
    Act(crate::sidebar::act::Act),
    /// What other windows of Ortak have changed.
    Others(Box<crate::others::News>),
    /// Somebody clicked the note of this chat.
    Alerted(u64),
    /// A button or the field of a notification was used.
    Noted(crate::notify::Click),
    SampleNote,
    Say(Toast),
    /// The message over the page was read.
    Seen,
    HoldToast(bool),
    ToastFocus(bool),
    ToastAction,
    NextToast,
    ToastTime,
    Edit(text_editor::Action),
    /// Writes this file in place of the name that is being typed.
    Mention(String),
    /// The files of a folder were read.
    Files(PathBuf, Result<Arc<Files>, String>),
    /// Files that were dropped on the window or chosen for the message.
    Dropped(Vec<PathBuf>),
    /// Another run of Ortak was started, and this window does what it is for.
    Arrive(crate::arrive::Errand),
    /// From the task bar.
    Shell(crate::shell::Event),
    /// Asks for a file of the project, or for any file.
    Attach(bool),
    /// The pointer moved onto a row of the open menu.
    Over(usize),
    /// The message sent before the one in the box, or the one after it.
    Recall(bool),
    /// Letters typed while nothing had the keyboard.
    TypeOn(String),
    Send,
    Retry(u64, u64),
    EditAgain(u64),
    /// Puts words into the message box.
    Write(String),
    Expand(u64, bool),
    WholePlan(u64),
    /// Shows all steps of a group, named by its first one.
    Group(u64, String),
    /// Folds or unfolds an old turn or a long question.
    Unfold(usize),
    Details(u64),
    Set(crate::preferences::Set),
    /// Other keys for a command.
    Keys(crate::shortcuts::Change),
    /// A chat in a window of its own.
    Alone(crate::alone::Act),
    /// Opens the settings at this row.
    Setting(crate::preferences::Goal),
    /// Gives a page of the settings the values it came with.
    Defaults(SettingsTab),
    AgentList(u64),
    AgentChoice(u64, Option<u64>),
    Aide(crate::aide::Act),
    Team(crate::team_panel::TeamAct),
    Step(u64, String),
    /// Opens or closes a thought: the key of its message and its place there.
    Thought(u64, usize),
    /// Opens a step with all of its command.
    WholeStep(u64, String),
    Preferences(SettingsTab),
    QueryModel(String),
    LimitInput(String),
    AgentLimit(Option<std::num::NonZeroU8>),
    AgentsBy(huddlemux_core::hands::By),
    /// What is done to the size of a chat, and which one.
    ContextSize(u64, crate::size::Act),
    FullCode(Option<(u64, usize)>),
    Projects,
    Navigate(bool),
    MenuEnter,
    /// Something about the pictures of a message.
    Picture(crate::pictures::Act),
    Cancel,
    Wire(Wire),
    /// Something on the card of a waiting request.
    Permit(crate::permit::Key, crate::permit::Act),
    Start(Command),
    History,
    Loaded(u64, u64, Result<Box<History>, String>),
    /// A page of the chat that this one goes on with: the tab and the request.
    Earlier(u64, u64, Result<crate::earlier::Part, String>),
    /// What a long chat began with: the tab, the request and the words.
    Goal(u64, u64, Result<Option<String>, String>),
    Scrolled(f32, f32),
    /// The wheel turns over the chat, upwards or down.
    Wheel(bool),
    Measure(u64, usize, usize, f32),
    Latest,
    Find(crate::find::Ask),
    Menu(Menu),
    Pick(String, String),
    /// How freely the assistant may work in the open chat.
    Mode(modes::Act),
    /// Something on the card with the plan of an assistant.
    Proposal(crate::story::proposal::Act),
    /// The open chat as a file.
    Export(crate::export::Act),
    Aside(crate::details::Act),
    Ledger(crate::ledger::Act),
    Above(crate::above::Act),
    /// Where the messages inside an answer stand: the chat, the answer and its pieces.
    Placed(u64, u64, Vec<crate::own::Placed>),
    Chore(crate::chores::Act),
    Mcp(crate::mcp::Act),
    Server(crate::server::Act),
    Panel(crate::panel::Act),
    Reader(crate::reader::Act),
    Desk(crate::tasks::Act),
    ToggleLeft,
    ToggleRight,
    Tasks,
    Big,
    Work(String),
    Worked(u64, Of, Result<Box<ResultView>, String>),
    Updated(TaskList),
    Decide(u64, u64, bool),
    ActionText(String),
    RunAction(String),
    Jump(String, String, usize, usize),
    /// Something on the Git page.
    Repo(crate::git::Call),
    Page(Page),
    Repair,
    Probe(Connection, crate::probes::Probe),
    Checked(Arc<crate::probes::ResultRow>),
    PickPath(Connection),
    ShowPath(Connection),
    ProbeDetail(Connection),
    ProbePlaces,
    /// The window of Windows for environment variables.
    Variables,
    News(crate::preferences::News),
    Tools(crate::preferences::Finds),
    CheckAll,
    Rescan(bool),
    Selected(Connection, Option<PathBuf>),
    Saved(Result<(), String>),
    Period(u32),
    UsageFilter(Option<Connection>),
    /// Counts one model only; an empty name counts all.
    UsageModel(String),
    UsageMore,
    /// Where it went: by project, model or chat.
    UsagePart(usize),
    Cap(crate::cap::Act),
    Labels(crate::labels::Act),
    Rounds(crate::rounds::Act),
    Timed(crate::timed::Act),
    Extra(crate::extra::Act),
    Waiting(crate::waiting::Act),
    Pair(crate::pair::Act),
    /// Opens the page of the connections at this one.
    Program(Connection),
    Totals(
        u64,
        String,
        Result<huddlemux_core::allowance::Dashboard, String>,
    ),
    QuotaRefresh,
    ReleaseIdle,
    Quota(huddlemux_core::model::Provider, crate::usage::Answer),
    UsageDay(i64),
    QuotaTime,
    Copy(usize),
    DiffLines(u64, String, String, u32),
    CopyCode(usize, usize),
    CodePage(usize, usize, usize),
    CopyLink(String),
    OpenLink(String),
    CopyText(String),
    Wrap,
    Select(usize),
    SelectEdit(usize, text_editor::Action),
    Slash(String),
    Dismiss,
    Keep(crate::keep::Event),
    Veil(crate::veil::Event),
    Elsewhere(crate::elsewhere::Event),
    Quit,
    Closed,
    Graphics(crate::graphics::Event),
    #[cfg(feature = "visual-test")]
    Visual(crate::visual::Frame),
}
#[derive(Debug, Clone)]
pub struct History {
    pub chat: Chat,
    pub docs: past::Page,
    pub end: Option<u64>,
    /// The folder of the chat is gone, so it can only be read.
    pub homeless: bool,
    /// What comes to the log after this page.
    pub log: Option<crate::elsewhere::Source>,
}
/// The list follows its end again when it is scrolled this close to it.
const NEAR_END: f32 = 40.;
/// So long after a turn of the wheel the list is still on its way up.
const LIFTS: Duration = Duration::from_millis(400);
/// Older messages are fetched when this much is left above the reader, so they
/// are there before the first one is reached.
const AHEAD: f32 = 600.;
pub const CODE_LINES: usize = 160;
pub fn code_window(code: &str, offset: usize) -> (&str, bool) {
    let start = if offset == 0 {
        0
    } else {
        memchr::memchr_iter(b'\n', code.as_bytes())
            .nth(offset - 1)
            .map_or(0, |i| i + 1)
    };
    let span = &code[start..];
    let end = memchr::memchr_iter(b'\n', span.as_bytes())
        .nth(CODE_LINES - 1)
        .map_or(span.len(), |i| i + 1);
    (&span[..end], end < span.len())
}
/// Like str::lines().count(), including a final unterminated line.
pub(crate) fn line_count(text: &str) -> usize {
    memchr::memchr_iter(b'\n', text.as_bytes()).count()
        + usize::from(!text.is_empty() && !text.ends_with('\n'))
}
pub struct Doc {
    /// Its own among all messages of the app, whatever its place in a chat.
    pub key: u64,
    pub input: Option<u64>,
    /// It went out from this window to an assistant that the chat has left since.
    pub(crate) sent: bool,
    pub attempt: Option<Box<Attempt>>,
    /// What the answer used, as the log of the assistant tells.
    pub(crate) spent: Option<Box<crate::ledger::Spent>>,
    pub height: f32,
    pub user: bool,
    /// First real user message after continuing with quoted history.
    pub(crate) continued: bool,
    /// Told to this assistant about the chat before, not said to it.
    pub(crate) quote: bool,
    /// Read from the log of another assistant. It is shown, never offered to the next one:
    /// what the user kept back once would go out with it.
    pub(crate) lent: bool,
    /// Claude Code wrote it in the place of the user: what was said before it, summed up.
    pub recap: bool,
    /// What went with a message of the user.
    pub pictures: Vec<Shot>,
    /// How many pictures an old message had, as its log tells.
    pub unseen: usize,
    /// When the message was sent or written (Unix seconds); None if unknown.
    pub at: Option<i64>,
    /// Where the session of the assistant can be cut after it (branch.rs).
    pub(crate) mark: Option<huddlemux_core::fork::Fork>,
    /// What the answers that it repeats did to the files (returned.rs).
    pub(crate) did: Vec<crate::touched::Touched>,
    /// `height` counts the clock line under a dated user bubble (see
    /// Tab::clocks).
    clock_counted: bool,
    pub raw: String,
    /// What was said and done, in order (story.rs).
    pub pieces: Vec<Piece>,
    /// Where those of the user were drawn last (own.rs).
    pub(crate) placed: Vec<crate::own::Placed>,
    /// End of the thinking that the pieces hold, in everything shared of it.
    pub(crate) thought: usize,
    /// Unfolded by the user: a long question, or the old turn it ends.
    pub open: bool,
    /// Folded away with the turn it belongs to (Tab::hidden).
    pub(crate) tucked: bool,
    /// When it was sent, if that was just now.
    pub(crate) came: Option<Instant>,
    /// Shown as raw source ("Ham kaynak"). Its editor in `selection` is
    /// built only while the message is drawn (App::raw_editors).
    pub raw_view: bool,
    pub selection: Option<text_editor::Content>,
    pub code_offset: std::collections::HashMap<usize, usize>,
}
impl Doc {
    pub fn new(user: bool, raw: String) -> Self {
        Self::from_message(Message {
            user,
            text: raw,
            ..Default::default()
        })
    }
    pub(crate) fn quote(user: bool, raw: String) -> Self {
        Self {
            quote: true,
            ..Self::new(user, raw)
        }
    }
    /// The estimate includes the clock line. Tab::add_doc fits it to the tab's setting.
    pub fn from_message(m: Message) -> Self {
        static NEXT: atomic::AtomicU64 = atomic::AtomicU64::new(1);
        let mut doc = Self {
            key: NEXT.fetch_add(1, atomic::Ordering::Relaxed),
            input: None,
            sent: false,
            attempt: None,
            spent: None,
            height: 68. + line_count(&m.text).max(1) as f32 * 21.,
            user: m.user,
            continued: false,
            quote: false,
            lent: false,
            did: Vec::new(),
            recap: m.user && huddlemux_core::chat::recap(&m.text),
            pictures: Vec::new(),
            unseen: m.pictures,
            at: m.at,
            mark: m.mark.map(|at| huddlemux_core::fork::Fork {
                id: String::new(),
                at: Some(at),
            }),
            clock_counted: true,
            pieces: if m.text.is_empty() {
                Vec::new()
            } else {
                Vec::from([Piece::answer(m.text.len())])
            },
            raw: m.text,
            thought: 0,
            open: false,
            tucked: false,
            placed: Vec::new(),
            came: None,
            raw_view: false,
            selection: None,
            code_offset: Default::default(),
        };
        if doc.recap {
            doc.height = crate::story::recap::HEIGHT
        }
        Self {
            height: doc.height + doc.clock_line(),
            ..doc
        }
    }
    /// It went to the assistant from this window, whose clock told when.
    pub(crate) fn sent_here(&self) -> bool {
        self.sent || self.input.is_some_and(|id| id < crate::turn::PAST)
    }
    /// The user wrote it.
    pub fn asked(&self) -> bool {
        self.user && !self.recap
    }
    /// The pictures go with this message. Their room is only estimated.
    pub(crate) fn hold(&mut self, pictures: Vec<Shot>) {
        self.height += crate::pictures::height(pictures.len());
        self.pictures = pictures
    }
    /// The message as it was sent.
    pub(crate) fn message(&self) -> worker::Message {
        worker::Message {
            text: self.raw.clone(),
            pictures: self.pictures.clone(),
        }
    }
    /// Height of the clock line a dated user bubble draws under it.
    fn clock_line(&self) -> f32 {
        if self.asked() && self.at.is_some() {
            crate::clock::CLOCK_H
        } else {
            0.
        }
    }
    /// Counts or drops the clock line in `height` so it matches `shown`.
    /// Calling it again with the same value is a no-op.
    pub(crate) fn fit_clock(&mut self, shown: bool) {
        if self.clock_counted == shown {
            return;
        }
        self.clock_counted = shown;
        let delta = if shown {
            self.clock_line()
        } else {
            -self.clock_line()
        };
        self.height += delta
    }
}
/// Quotes of an earlier chat with their place in this one.
pub(crate) struct Quotes {
    carry: huddlemux_core::handoff::Transfer,
    docs: Vec<Doc>,
    title: String,
}
pub struct Tab {
    pub(crate) context_pick: crate::suite::context::Selection,
    pub(crate) size: crate::size::State,
    /// Questions of the assistant that it goes on without.
    pub(crate) standing: crate::permit::Standing,
    pub ssh: Option<crate::ssh::Target>,
    pub response: Option<usize>,
    /// The last turn failed and the user has not seen it.
    pub unread: bool,
    /// The last turn finished and the user has not seen the answer.
    pub fresh: bool,
    /// The user named this chat before it had an identity to file it under.
    pub named: bool,
    pub cancelled: bool,
    pub model_query: String,
    pub agent_limit: Option<std::num::NonZeroU8>,
    /// Who does the sub-agents of this chat. None: what the settings say.
    pub hands: Option<huddlemux_core::hands::By>,
    pub limit_input: String,
    pub(crate) next: crate::composer::next::Next,
    pub full_code: Option<(u64, usize)>,
    pub(crate) block_find: crate::find::BlockFind,
    /// Unloaded pages immediately preceding the keyed message, newest first.
    pub(crate) skipped_pages: std::collections::HashMap<u64, Vec<u64>>,
    /// The lines of a turn, in the whole window.
    pub lines: Option<crate::touched::Lines>,
    /// The question before files are put back.
    pub restore: Option<crate::touched::Ask>,
    pub id: u64,
    pub chat: Chat,
    pub title: String,
    pub draft: text_editor::Content,
    /// The pictures in the message box, in the order they were chosen.
    pub pictures: Vec<Shot>,
    pub(crate) opening: crate::pictures::Opening,
    /// Notes on lines that go with it, the one that is being written, and
    /// whether the window with all of them is open.
    pub along: crate::along::Along,
    pub noting: Option<crate::along::Noting>,
    pub listing: bool,
    /// The window with this pasted text is open.
    pub pasted: Option<u64>,
    /// Pictures of a message, in the whole window.
    pub viewer: Option<crate::pictures::Viewer>,
    /// Whether the agent takes pictures, once it told.
    pub sees: Option<bool>,
    pub transfer: Option<crate::transfer::Change>,
    /// It goes on by itself.
    pub(crate) rounds: Option<crate::rounds::Rounds>,
    /// It goes out when the terminal is done (held.rs).
    pub(crate) held: Option<crate::held::Held>,
    pub carry: Option<huddlemux_core::handoff::Transfer>,
    /// The visible transcript belongs to the chat, independently of the excerpts.
    pub(crate) continuation: Option<crate::transfer::Continuation>,
    /// What was said with the assistant before this one.
    pub(crate) earlier: crate::earlier::Earlier,
    /// What its answers knew besides their words.
    pub(crate) former: Vec<crate::transfer::Former>,
    /// Its first request, while only later pages are open.
    pub(crate) goal: crate::goal::Goal,
    /// What this assistant was told of it, once the messages themselves stand there.
    pub(crate) quoted: Vec<crate::earlier::Told>,
    /// The quotes that went out with a message, until the assistant is known to have them.
    pub(crate) spent: Option<huddlemux_core::handoff::Transfer>,
    /// A command went out before the quotes. They wait for the first message.
    pub(crate) ahead: bool,
    /// The quotes the user took out, until the next message is sent.
    pub(crate) laid_aside: Option<Quotes>,
    /// The chat this one came out of.
    pub(crate) origin: Option<crate::branch::Origin>,
    pub(crate) due: Option<crate::renewed::Due>,
    pub docs: Vec<Doc>,
    pub(crate) markdown_window: std::ops::Range<usize>,
    pub(crate) preview_window: Option<(usize, usize, usize)>,
    pub(crate) heights: Heights,
    pub tools: Vec<Tool>,
    pub options: Settings,
    /// Reported by the running session, not copied from a previous model.
    pub options_ready: bool,
    pub limits_known: bool,
    pub limits: Vec<huddlemux_core::allowance::Card>,
    pub state: Snapshot,
    pub pending: Vec<Request>,
    /// How far the user has got with the first of them.
    pub reply: crate::permit::Reply,
    pub approval: Option<(u64, Approval)>,
    pub error: String,
    /// What was asked of the assistant besides messages, until it has worked.
    pub order: Option<Command>,
    pub notice: String,
    pub turn: u64,
    pub busy: bool,
    pub start: Option<Instant>,
    pub duration: u64,
    pub worker: Option<Handle>,
    pub(crate) worker_idle_since: Option<Instant>,
    pub follow: bool,
    pub scroll: f32,
    pub end: Option<u64>,
    pub loading: bool,
    /// The open search bar.
    pub find: Option<Box<crate::find::Find>>,
    pub history_gen: u64,
    /// When the wheel was turned upwards last.
    lifted: Option<Instant>,
    /// Its log, which a terminal may write to.
    pub log: Option<crate::elsewhere::Log>,
    /// A terminal wrote to it after the assistant of this window has read it.
    pub(crate) outgrown: bool,
    pub reload_after_share: bool,

    pub commands: Vec<CommandInfo>,
    /// An earlier message that stands in the box.
    pub recall: Option<Recall>,
    pub git_error: String,
    pub git: Git,
    /// The patch in `git`, read.
    pub(crate) patch: Vec<crate::diff::File>,
    /// The repository of a project on another computer.
    pub(crate) far: crate::git::Repo,
    /// Those that were on the page before, by their path below the project: a message that is
    /// not finished waits there, and so does what runs.
    pub(crate) far_parked: std::collections::HashMap<String, crate::git::Repo>,
    /// The repositories in the folders below the project, when it is in none itself.
    pub(crate) below: crate::git::Below,
    /// The repository that the question in `approval` is about. For one on another computer
    /// it is the path below the project.
    pub(crate) about: Option<PathBuf>,
    pub wrap: bool,
    pub streaming: bool,
    /// The question beside the chat that is being written.
    pub side: Option<crate::side::Side>,
    pub(crate) aides: crate::aide::Aides,
    pub output_question: String,
    pub followups: crate::follow::State,
    pub show_hud: bool,
    /// What was picked during a turn, for the message after it.
    pub(crate) picks: Vec<(String, String)>,
    pub rights: crate::composer::Rights,
    pub(crate) chores: crate::chores::Chores,
    pub(crate) servers: crate::mcp::Servers,
    /// Where it will work, and the copy that is being made for it.
    pub(crate) place: Option<crate::apart::Place>,
    pub(crate) making: Option<crate::apart::Making>,
    pub viewport: f32,
    pub composer_bounds: iced::Rectangle,
    /// The provider reported its own token total in this tab, so
    /// `state.stats` follows it (Codex replaces the total, others add to it).
    pub tokens_synced: bool,
    pub(crate) book: crate::ledger::Book,
    /// Heights of dated user messages count their clock line ("Saatleri
    /// göster"); App::update keeps it in step with the setting.
    pub(crate) compact: bool,
    clocks: bool,
    /// Old turns show only their last message ("Yanıt bitince daralt").
    folds: bool,
}
impl Tab {
    pub fn new(id: u64, chat: Chat, title: String) -> Self {
        let state = Snapshot::read(&huddlemux_core::hud::Hud::new(&chat, &Default::default()));
        Self {
            id,
            chat,
            title,
            context_pick: Default::default(),
            size: Default::default(),
            standing: Default::default(),
            limits_known: false,
            limits: vec![],
            ssh: None,
            response: None,
            unread: false,
            fresh: false,
            named: false,
            cancelled: false,
            model_query: String::new(),
            agent_limit: None,
            hands: None,
            limit_input: String::new(),
            next: Default::default(),
            full_code: None,
            block_find: Default::default(),
            skipped_pages: Default::default(),
            lines: None,
            restore: None,
            draft: text_editor::Content::new(),
            pictures: Vec::new(),
            opening: Default::default(),
            along: Default::default(),
            noting: None,
            listing: false,
            pasted: None,
            viewer: None,
            sees: None,
            transfer: None,
            held: None,
            rounds: None,
            carry: None,
            continuation: None,
            earlier: Default::default(),
            former: Vec::new(),
            goal: Default::default(),
            quoted: Vec::new(),
            spent: None,
            ahead: false,
            laid_aside: None,
            origin: None,
            due: None,
            docs: Vec::new(),
            markdown_window: 0..0,
            preview_window: None,
            heights: Heights::default(),
            tools: Vec::new(),
            options: Default::default(),
            options_ready: false,
            state,
            pending: vec![],
            reply: Default::default(),
            approval: None,
            error: String::new(),
            order: None,
            notice: String::new(),
            turn: 0,
            busy: false,
            start: None,
            duration: 0,
            worker: None,
            worker_idle_since: None,
            follow: true,
            scroll: 0.,
            end: None,
            loading: false,
            find: None,
            history_gen: 0,
            lifted: None,
            log: None,
            outgrown: false,
            reload_after_share: false,

            commands: vec![],
            recall: None,
            git_error: String::new(),
            git: Git::default(),
            patch: Vec::new(),
            far: Default::default(),
            far_parked: Default::default(),
            below: Default::default(),
            about: None,
            wrap: true,
            streaming: false,
            side: None,
            aides: Default::default(),
            output_question: Default::default(),
            followups: Default::default(),
            show_hud: true,
            picks: Vec::new(),
            rights: Default::default(),
            chores: Default::default(),
            servers: Default::default(),
            place: None,
            making: None,
            viewport: 0.,
            composer_bounds: iced::Rectangle::default(),
            tokens_synced: false,
            book: Default::default(),
            compact: false,
            clocks: true,
            folds: true,
        }
    }
    pub fn add_doc(&mut self, mut doc: Doc) {
        doc.fit_clock(self.clocks);
        self.docs.push(doc);
        self.grow()
    }
    /// Fits every height to "Saatleri göster". Exact for measured heights
    /// too, because the clock line is a fixed CLOCK_H tall. Day headings
    /// hide with the clocks and the turn split follows them, so the gaps
    /// are rebuilt too.
    pub fn show_clocks(&mut self, shown: bool) {
        if self.clocks == shown {
            return;
        }
        self.clocks = shown;
        for d in &mut self.docs {
            d.fit_clock(shown);
        }
        self.reflow()
    }
    /// "Saatleri göster" as this tab's heights count it.
    pub fn clocks(&self) -> bool {
        self.clocks
    }
    pub fn fold(&mut self, on: bool) {
        if self.folds != on {
            self.folds = on;
            self.reflow()
        }
    }
    pub fn folds(&self) -> bool {
        self.folds
    }
    pub fn visible(&self, viewport: f32) -> (usize, usize, f32, f32) {
        let anchor = if self.follow { 0. } else { self.scroll };
        let (range, above, below) = self.heights.window(anchor, viewport, true);
        (
            range.start.min(self.docs.len()),
            range.end.min(self.docs.len()),
            above,
            below,
        )
    }
    /// Brings docs[i] to the top of the view. The heights decide what is drawn
    /// there, so they come first.
    pub fn show(&mut self, i: usize) -> Task<Msg> {
        if i >= self.docs.len() {
            return Task::none();
        }
        if self.hidden(i) {
            self.turn_over(i);
        }
        self.follow = false;
        let height = self.docs[i].height;
        self.scroll = (self.heights.after(i) + height - self.viewport).max(0.);
        steady::reveal(self.place(i))
    }
    pub fn label(&self) -> String {
        self.chat
            .cwd
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    pub(crate) fn matches(&self, chat: &Chat) -> bool {
        self.chat.id.is_some()
            && self.chat.id == chat.id
            && self.chat.connection == chat.connection
            && self.chat.cwd == chat.cwd
    }
    pub(crate) fn releasable(&self, delay: Duration) -> bool {
        self.ssh.is_none()
            && self
                .worker_idle_since
                .is_some_and(|at| at.elapsed() >= delay)
            && self.worker.as_ref().is_some_and(Handle::can_resume)
            && !self.needs_a_yes()
            && !self.waiting()
            && !self.loading
            && !self.makes()
            && !self.goes_on_after()
            && !self.runs_apart()
            && self.transfer.is_none()
            && self.followups.direction.is_none()
            && self.followups.queue.rows().is_empty()
    }
    /// A new worker builds its initial HUD from Chat instead of carrying forward the previous
    /// worker's live measurements.
    pub(crate) fn chat_measured(&mut self) {
        self.chat.stats = self.state.stats;
        self.chat.context = self.state.context;
        self.chat.capacity = self.state.capacity
    }
    pub(crate) fn release_idle_worker(&mut self, delay: Duration) -> bool {
        if !self.releasable(delay) {
            return false;
        }
        if let Some(worker) = self.worker.take() {
            self.chat_measured();
            if self.options_ready && self.chat.connection.profile().is_some() {
                self.chat.remember_acp_options(&self.options);
            }
            drop(worker.close());
            self.options_ready = false;
            self.worker_idle_since = None;
            return true;
        }
        false
    }

    pub fn waiting(&self) -> bool {
        !self.pending.is_empty() || self.approval.is_some()
    }
    pub fn delta(&mut self, text: &str, user: bool) {
        if self.streaming
            && let Some(doc) = self.docs.last_mut()
            && doc.user == user
        {
            doc.append(text)
        } else {
            self.add_doc(Doc::new(user, text.into()));
            self.streaming = true
        }
    }
    pub(crate) fn receive(&mut self, wire: Wire) {
        if self.id == wire.id
            && let Output::Notice(Event::Agents(rows)) = wire.value
        {
            return self.crewed(wire.turn, rows);
        }
        if self.id == wire.id
            && let Output::Notice(Event::Chores(rows)) = wire.value
        {
            return self.left_running(rows);
        }
        if self.id == wire.id
            && let Output::Notice(Event::Servers(rows)) = wire.value
        {
            return self.servers_are(rows);
        }
        if self.id == wire.id
            && let Output::Touched(touched) = wire.value
        {
            return self.learn(wire.turn, *touched);
        }
        if self.id == wire.id
            && self.turn == wire.turn
            && let Output::Notice(Event::Next(words)) = wire.value
        {
            return self.next_told(&words);
        }
        if self.id != wire.id || self.turn != wire.turn {
            return;
        }
        if !self.busy {
            // The assistant also has something to say between two turns.
            if let Output::Notice(Event::Notice(words)) = wire.value
                && !servers::told(&words)
            {
                self.notice = words
            }
            return;
        }
        self.apply_output(wire.value)
    }
    /// Whether an output is real turn progress for the busy line's silence
    /// warning. Snapshots arrive on a timer and SSH re-sends its plan and
    /// tools on every poll; account and option traffic is not progress.
    fn progress(&self, value: &Output) -> bool {
        match value {
            Output::Hud(s) => self.state.progressed(s),
            Output::Notice(Event::Plan(items)) => {
                self.open_attempt().is_some_and(|a| a.plan != *items)
            }
            Output::Notice(Event::Tool(tool)) => !self.tools.contains(tool),
            Output::Notice(
                Event::Limits(_) | Event::Options(..) | Event::Commands(_) | Event::Servers(_),
            )
            | Output::Done(..)
            | Output::Touched(_) => false,
            _ => true,
        }
    }
    pub(crate) fn apply_output(&mut self, value: Output) {
        if self.progress(&value)
            && let Some(a) = self.attempt()
        {
            a.heard();
        }
        match value {
            Output::Steering(status) => {
                use huddlemux_core::stream::Steering;
                let f = &mut self.followups;
                f.can_steer = status != Steering::Unconfirmed;
                f.can_steer_images = f.can_steer
                    && self.ssh.is_none()
                    && self.chat.connection == huddlemux_core::connection::Connection::Codex
                    && self.sees != Some(false);
                if status == Steering::Accepted {
                    if let Some(text) = f.direction.take() {
                        self.steered(text)
                    }
                } else if status == Steering::Unconfirmed {
                    f.halt();
                    if let Some(why) = self.unsure() {
                        self.error = why.into()
                    }
                }
            }
            Output::Delta(s) => {
                if let Some(i) = self.response {
                    if let Some(d) = self.docs.get_mut(i)
                        && let Some(a) = d.attempt.as_mut()
                        && a.id == self.turn
                        && a.end.is_none()
                    {
                        self.streaming = true;
                        a.phase = "Yanıt yazılıyor".into();
                        a.status = Phase::Running;
                        d.append(&s)
                    }
                } else {
                    self.delta(&s, false)
                }
            }
            Output::Hud(s) => {
                if let Some(d) = self.reply() {
                    d.snapshot(&s)
                }
                self.tokens_synced |= s.stats.tokens.total > self.state.stats.tokens.total;
                self.state = *s;
            }
            Output::Notice(e) => match e {
                Event::Limits(cards) => {
                    self.limits_known = true;
                    self.limits = cards;
                    if self.ssh.is_none() && self.chat.native.is_none() {
                        crate::usage::keep(crate::accounts::owner(&self.chat), &self.limits)
                    }
                }
                Event::Agents(_) => unreachable!(),
                Event::Chores(rows) => self.left_running(rows),
                Event::Servers(rows) => self.servers_are(rows),
                // The list of servers says it, and a mark under the message box.
                Event::Notice(s) if servers::told(&s) => (),
                Event::Failure(e) => {
                    if let Some(a) = self.attempt()
                        && a.failure.is_none()
                    {
                        a.failure = Some(e)
                    }
                }
                Event::Reason(words) => {
                    if let Some(a) = self.attempt() {
                        a.reason = words
                    }
                }
                Event::Tool(tool) => {
                    let failed = matches!(tool.status.as_str(), "failed" | "Hata")
                        || tool.exit.is_some_and(|code| code != 0);
                    let state = failed.then(|| {
                        use std::hash::{Hash, Hasher};
                        let mut hash = std::collections::hash_map::DefaultHasher::new();
                        (&self.git.status, &self.git.files, &self.git.patch).hash(&mut hash);
                        hash.finish()
                    });
                    if let Some(a) = self.attempt() {
                        a.step(&tool);
                        if let Some(state) = state
                            && let Some(step) = a.find(&tool.id)
                        {
                            step.file_state = state;
                        }
                    }
                    if let Some(t) = self.tools.iter_mut().find(|t| t.id == tool.id) {
                        if !tool.name.is_empty() {
                            t.name = tool.name
                        }
                        if !tool.kind.is_empty() {
                            t.kind = tool.kind
                        }
                        if !tool.patch.is_empty() {
                            t.patch = tool.patch
                        }
                        if !tool.detail.is_empty() {
                            t.detail = tool.detail
                        }
                        if !tool.input.is_empty() {
                            t.input = tool.input
                        }
                        if !tool.output.is_empty() {
                            t.output = tool.output
                        }
                        if !tool.reason.is_empty() {
                            t.reason = tool.reason
                        }
                        t.duration = tool.duration.or(t.duration);
                        t.exit = tool.exit.or(t.exit);
                        t.status = tool.status;
                    } else {
                        self.tools.push(tool)
                    }
                }
                Event::Notice(s) => self.notice = s,
                Event::Stop(s) => {
                    if self.response.is_none() {
                        self.notice = s;
                    }
                }
                Event::Options(opts, can) => {
                    self.options_ready = true;
                    self.options = *opts;
                    self.sees = Some(can.pictures)
                }
                Event::History(user, text) => self.replay(user, &text),
                Event::Commands(list) => self.commands = list,
                Event::Plan(items) => {
                    if let Some(d) = self.reply() {
                        d.planned(items)
                    }
                }
                Event::Remark(text) => {
                    if let Some(d) = self.reply() {
                        d.remark(&text)
                    }
                }
                Event::Proposal(plan) => {
                    if let Some(d) = self.reply() {
                        d.propose(&plan)
                    }
                }
                Event::Standing(questions) => self.questions_stand(questions),
                // Told between two turns, see `receive`.
                Event::Next(_) => {}
                Event::Mode(real) => self.mode_told(real),
                Event::Mark(mark) => self.marked(mark),
                Event::Session(id) => self.aides.named = Some((self.turn, id)),
            },
            // The plan has a card of its own already. Claude Code ends the turn with
            // either answer, and the user decides with the next message.
            Output::Ask(r) if self.lets_pass(&r) => {}
            Output::Ask(r) => {
                if r.id == self.id
                    && r.turn == self.turn
                    && !self.pending.iter().any(|q| q.key == r.key)
                {
                    if let Some(a) = self.attempt() {
                        a.status = Phase::Approval;
                    }
                    self.pending.push(r)
                }
            }
            Output::Withdraw(k) => {
                // An answered request has left the list already.
                if self.pending.iter().any(|q| q.key == k && q.left() == 0) {
                    self.error = "İzin isteği 2 dakika yanıtsız kaldığı için reddedildi.".into()
                }
                self.pending.retain(|q| q.key != k);
                if self.pending.is_empty()
                    && let Some(a) = self.attempt()
                {
                    a.status = Phase::Running;
                }
            }
            // `receive` has taken it, whichever turn it belongs to.
            Output::Touched(_) | Output::Speaks => {}
            Output::Done(chat, result) => {
                let same_session =
                    chat.id.is_some() && self.interrupt_session() == chat.id.as_deref();
                self.found_no_way_in(result.is_ok() && !self.cancelled);
                self.followups.finish_steering();
                if let Some(why) = self.unsure() {
                    self.followups.halt();
                    self.error = why.into()
                }
                self.busy = false;
                self.worker_idle_since = Some(Instant::now());
                self.streaming = false;
                self.finished_markdown(self.response);
                self.pending.clear();
                if self.notice == STOPPING {
                    self.notice.clear()
                }
                self.duration = self.start.take().map_or(0, |t| t.elapsed().as_secs());
                if result.is_ok() {
                    self.leave_silent_out();
                }
                // Nobody has read the message, whatever session it was for.
                let mut unread = self.ssh.as_ref().is_some_and(|s| s.delivery.refused);
                if let Some(i) = self.response.take() {
                    let d = &mut self.docs[i];
                    let partial = d.answered();
                    if let Some(a) = d.attempt.as_mut() {
                        if let Err(why) = &result
                            && a.failure.is_none()
                            && !self.cancelled
                        {
                            a.failure = huddlemux_core::failure::Failure::told(why)
                        }
                        let unasked = a.failure.as_ref().is_none_or(|f| f.unasked());
                        a.finish(result.is_err(), partial, self.cancelled);
                        // Nothing was sent, and Ortak has said why.
                        let told = |why: &String| !why.is_empty() && *why == self.notice;
                        if result.as_ref().is_err_and(told) {
                            a.refusal = Some(std::mem::take(&mut self.notice))
                        }
                        let begun = partial || !a.steps.is_empty();
                        unread |= a.refusal.is_some()
                            || self.ssh.is_none() && !begun && !self.cancelled && unasked;
                        a.held = !self.follow;
                        // A stop request is not a receipt. Only this turn's
                        // terminal event in the same session may start the head.
                        let restart = self.cancelled
                            && a.status == Phase::Stopped
                            && !self.followups.queue.paused
                            && self
                                .followups
                                .interrupt
                                .is_some_and(|(turn, _)| turn == self.turn)
                            && same_session;
                        if a.status != Phase::Complete && !restart {
                            self.followups.halt()
                        } else {
                            self.followups.ready = true
                        }
                        self.unread = a.failure.is_some() && a.status != Phase::Stopped;
                        self.fresh = a.status == Phase::Complete;
                    }
                } else if result.is_err() {
                    // The next message may have been meant for the new choice.
                    self.followups.halt();
                    // Whoever stopped it knows why.
                    if !self.cancelled {
                        self.error = self.order.as_ref().map_or(UNREACHED, missed).into()
                    }
                }
                if result.is_err() || self.cancelled {
                    self.keep_unsent()
                }
                if result.is_ok() {
                    self.order = None
                }
                let detail = self.chat.thinking;
                unread &= self.chat.id == chat.id;
                self.chat = *chat;
                self.chat.thinking = detail;
                // A chat without a name begins anew with the next message.
                let lost = (result.is_err() || self.cancelled) && self.chat.id.is_none();
                if let Some(sent) = self.spent.take() {
                    if lost || result.is_err() && unread {
                        self.carry = Some(sent);
                    } else {
                        self.quotes_told(sent)
                    }
                }
            }
        }
        self.send_next_direction();
    }
}
/// What did not work when the assistant was not reached for something else than a
/// message. A message that failed says so itself.
pub(crate) fn missed(order: &Command) -> &'static str {
    match order {
        Command::Open(true) => "Geçmiş yüklenemedi, asistana ulaşılamadı.",
        Command::Open(false) => "Seçenekler yüklenemedi, asistana ulaşılamadı.",
        Command::Configure(..) => "Seçim uygulanamadı, asistana ulaşılamadı.",
        Command::Listen => UNREACHED,
        Command::Send(_) => UNREACHED,
    }
}
const UNREACHED: &str = "Asistana ulaşılamadı.";
/// Below the box, until what was stopped has come to its end.
pub(crate) const STOPPING: &str = "Durduruluyor…";
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Popup {
    Chat,
    SshRuns(u64),
    SshAccess(u64),
    /// The editors behind the arrow in the bar.
    Editors,
    /// The dots of the Git page.
    Git,
    /// Who may look at the changes.
    Review,
    /// Where a commit goes.
    Commit,
    /// The dots of a changed file.
    Change,
    /// The other tabs of the panel at the right.
    Tabs,
    Palette,
    Row(Option<u64>, Option<usize>, u32),
    /// A chat of another computer that is not open here (ssh/list.rs).
    Far(u32),
    Message(usize),
    /// The dots of a message in the queue.
    Waiting(u64),
    /// Who waits for the user (waiting/bell.rs).
    Bell,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArchiveRow {
    Open(u64, Option<usize>),
    Group(&'static str),
    Session(usize),
    /// The folded chats that were put away, and how many.
    Shelf(usize),
    /// A project of `App::groups`.
    Project(usize),
    /// So many more chats of that project.
    More(usize, usize),
}
impl ArchiveRow {
    /// A chat and no line between chats.
    pub fn chat(&self) -> bool {
        matches!(self, Self::Open(..) | Self::Session(_))
    }
}
pub struct App {
    pub ssh: crate::ssh::State,
    pub remote: crate::remote::Remote,
    pub(crate) alone: crate::alone::State,
    pub system_dark: bool,
    pub prefs: Prefs,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Work goes on in a chat behind the open one: the page stays as it is.
    pub(crate) behind: bool,
    pub page: Page,
    pub menu: Option<Menu>,
    pub cursor: Option<usize>,
    /// The list of a typed "/" was closed with Escape; typing opens it again.
    pub(crate) hushed: bool,
    /// The file name that is being typed after "@".
    pub(crate) mention: Option<Mention>,
    pub(crate) files: Listing,
    pub(crate) pasting: Option<crate::pictures::Pasting>,
    /// Files are held over the window.
    pub(crate) held: bool,
    pub(crate) load: crate::arrive::Load,
    pub(crate) editors: crate::open::Editors,
    /// What is known about the repositories, by the folder of a chat. Only
    /// folders in which somebody has worked are in it (git/look.rs).
    pub(crate) repos: std::collections::HashMap<PathBuf, crate::git::Repo>,
    /// What the chat that was looked at last did, as its log tells.
    pub(crate) deeds: Arc<Mutex<huddlemux_core::archive::deeds::Deeds>>,
    pub(crate) ledgers: Arc<Mutex<huddlemux_core::archive::ledger::Ledgers>>,
    /// What the chats have used that others went on from.
    pub(crate) past: crate::ledger::kept::Kept,
    /// The branches, by the folder of a chat as well. To list them is no work
    /// in it yet, so they do not stand among the repositories.
    pub(crate) branches:
        std::collections::HashMap<PathBuf, Vec<huddlemux_core::git::branch::Branch>>,
    pub(crate) scribe: crate::git::Scribe,
    pub(crate) forge: crate::git::Forge,
    pub(crate) apart: crate::apart::Apart,
    pub(crate) returned: crate::returned::Returns,
    pub(crate) place: crate::arrive::Place,
    pub(crate) shell: crate::shell::Shell,
    pub width: f32,
    pub height: f32,
    pub drag: Option<Drag>,
    pub left: bool,
    pub wide_left: bool,
    pub popup: Option<Popup>,
    /// The dots of the message whose menu is open. None until they are found.
    pub(crate) popup_at: Option<iced::Rectangle>,
    pub settings_index: bool,
    pub return_page: Page,
    pub right: bool,
    pub(crate) panel: crate::panel::Panel,
    pub(crate) reader: crate::reader::Reader,
    pub(crate) desk: crate::tasks::Desk,
    pub(crate) sure: Option<crate::side::Sure>,
    /// Ports of this computer that lead to servers of a chat on another one.
    pub(crate) leads: Vec<crate::server::Lead>,
    /// Where the files are recorded before and after a turn.
    pub(crate) records: crate::touched::Records,
    pub tasks: bool,
    pub big: bool,
    pub list: TaskList,
    pub work_input: String,
    pub usage: Usage,
    pub projects: bool,
    pub settings_error: String,
    pub preferences: SettingsTab,
    pub rekey: Option<crate::shortcuts::Waiting>,
    /// See `Msg::Mild`.
    pub(crate) mild: bool,
    pub asked: crate::usage::Asked,
    pub diagnostics: crate::probes::Probes,
    pub(crate) about: crate::preferences::About,
    pub(crate) versions: crate::preferences::Versions,
    pub(crate) tools: crate::preferences::Tools,
    pub library: Arc<Library>,
    /// Where the context sizes of the chats are kept.
    pub(crate) sizes: huddlemux_core::context_size::Shelf,
    pub all: bool,
    pub palette: Palette,
    /// The sidebar, with the scroll arithmetic of its rows.
    pub rows: Vec<ArchiveRow>,
    /// The projects among them, when the list stands by project.
    pub(crate) groups: Vec<crate::sidebar::order::Group>,
    /// Projects whose chats are all shown.
    pub(crate) whole: Vec<PathBuf>,
    pub(crate) picked: crate::sidebar::pick::Picked,
    pub archive_heights: Heights,
    pub archive_offset: f32,
    standing: u64,
    pub(crate) turned: crate::motion::Turned,
    pub notes: Notes,
    pub naming: Option<Naming>,
    pub(crate) labels: Option<crate::labels::Labels>,
    pub(crate) rounds: Option<crate::rounds::Form>,
    pub(crate) timed: crate::timed::Timetable,
    pub(crate) extra: crate::extra::Extra,
    pub(crate) team: crate::team_panel::TeamState,
    pub(crate) pair: crate::pair::Pair,
    /// Chats that were put away are unfolded.
    pub shelf: bool,
    pub toast: Option<Toast>,
    pub(crate) waiting_toasts: std::collections::VecDeque<Toast>,
    /// Quotas that were said to be low.
    pub(crate) low: crate::usage::Told,
    pub copied: Option<(Copied, Instant)>,
    pub(crate) marked: Option<crate::quote::Marked>,
    /// What reviews found, by folder, and a review whose lines are not read yet.
    pub(crate) finds: std::collections::HashMap<PathBuf, crate::along::Finds>,
    pub(crate) found: Option<(PathBuf, Vec<crate::along::Named>)>,
    pub(crate) marking: std::rc::Rc<crate::quote::Drag>,
    /// The window has the keyboard, so the open chat counts as seen.
    pub focused: bool,
    pub alerts: crate::alert::Alerts,
    pub(crate) waiting: crate::waiting::State,
    pub scanning: bool,
    scan_pending: Option<bool>,
    pub(crate) scanned: Instant,
    /// What was said about the limits of spending.
    pub(crate) capped: crate::cap::Told,
    pub(crate) live: crate::sidebar::live::Live,
    pub(crate) awake: crate::awake::Awake,
    /// While the window is still out of sight (veil.rs).
    pub(crate) veil: Option<crate::veil::Veil>,
    pub ready: bool,
    bus: Bus,
    pub(crate) serial: u64,
    epoch: u64,
    pub(crate) usage_epoch: u64,
    permission: u64,
    pub(crate) store: Store,
    pub(crate) work: Shared,
    polling: bool,
    closing: bool,
    pub(crate) keep: crate::keep::Keep,
    pub graphics: crate::graphics::State,
    pub(crate) numbers: crate::shortcuts::Numbers,
    pub(crate) saved: crate::shelf::Shelf,
    /// The system asks for less motion.
    pub(crate) calm: bool,
    #[cfg(feature = "visual-test")]
    pub visual: crate::visual::State,
}
pub fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
    map: impl Fn(T) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(
        async move { tokio::task::spawn_blocking(f).await },
        move |v| match v {
            Ok(t) => map(t),
            Err(e) => Msg::Saved(Err(e.to_string())),
        },
    )
}
pub fn focus() -> Task<Msg> {
    operation::focus("composer")
}
/// Said of a line that is no command.
fn unknown(line: &str) -> String {
    let name = line.split_whitespace().next().unwrap_or_default();
    format!("{name} diye bir komut yok. Metin olarak göndermek için başına bir / daha ekle.")
}
pub(crate) fn bottom() -> Task<Msg> {
    operation::scroll_to(steady::LIST, scrollable::AbsoluteOffset { x: 0., y: 0. })
}
impl App {
    pub fn new() -> (Self, Task<Msg>) {
        #[cfg(all(test, windows))]
        crate::testing::prepare_fonts();
        let empty = Chat::at(Connection::Codex, PathBuf::new(), None).expect("empty chat");
        let app = Self {
            ssh: Default::default(),
            remote: Default::default(),
            alone: Default::default(),
            system_dark: true,
            prefs: Prefs::default(),
            tabs: vec![Tab::new(FIRST, empty, "Yeni sohbet".into())],
            active: 0,
            behind: false,
            page: Page::Chat,
            menu: None,
            cursor: None,
            hushed: false,
            mention: None,
            files: Default::default(),
            pasting: None,
            held: false,
            load: Default::default(),
            editors: Default::default(),
            repos: Default::default(),
            deeds: Default::default(),
            ledgers: Default::default(),
            past: Default::default(),
            branches: Default::default(),
            scribe: Default::default(),
            forge: Default::default(),
            apart: Default::default(),
            returned: Default::default(),
            place: Default::default(),
            shell: Default::default(),
            width: 1366.,
            height: 768.,
            drag: None,
            left: true,
            wide_left: true,
            popup: None,
            popup_at: None,
            settings_index: false,
            return_page: Page::Chat,
            right: false,
            panel: Default::default(),
            reader: Default::default(),
            projects: false,
            settings_error: String::new(),
            preferences: SettingsTab::General,
            rekey: None,
            mild: false,
            desk: Default::default(),
            sure: None,
            leads: Vec::new(),
            records: Default::default(),
            tasks: false,
            big: false,
            list: Default::default(),
            work_input: String::new(),
            usage: Usage {
                days: 7,
                ..Default::default()
            },
            diagnostics: Default::default(),
            about: Default::default(),
            versions: Default::default(),
            tools: Default::default(),
            asked: Default::default(),
            library: Default::default(),
            sizes: crate::platform::size_shelf(),
            all: true,
            palette: Default::default(),
            rows: vec![],
            groups: vec![],
            whole: vec![],
            picked: Default::default(),
            archive_heights: Heights::default(),
            archive_offset: 0.,
            standing: 0,
            turned: Default::default(),
            notes: Notes::default(),
            naming: None,
            labels: None,
            rounds: None,
            timed: Default::default(),
            extra: Default::default(),
            team: Default::default(),
            pair: Default::default(),
            shelf: false,
            toast: None,
            waiting_toasts: Default::default(),
            low: Default::default(),
            copied: None,
            marked: None,
            finds: Default::default(),
            found: None,
            marking: Default::default(),
            focused: true,
            alerts: Default::default(),
            waiting: Default::default(),
            scanning: true,
            scan_pending: None,
            scanned: Instant::now(),
            capped: Default::default(),
            live: Default::default(),
            awake: Default::default(),
            veil: None,
            ready: false,
            bus: Bus::new(),
            serial: FIRST,
            epoch: 0,
            usage_epoch: 0,
            permission: 0,
            store: Default::default(),
            work: Default::default(),
            polling: false,
            closing: false,
            keep: Default::default(),
            graphics: crate::graphics::State::new(),
            numbers: Default::default(),
            saved: Default::default(),
            calm: false,
            #[cfg(feature = "visual-test")]
            visual: Default::default(),
        };
        let persona = Task::batch([app.persona_look(), app.kept_begin()]);
        (
            app,
            Task::batch([
                iced::system::theme().map(Msg::System),
                blocking(crate::ssh::devices::read, |list| {
                    Msg::Ssh(Arc::new(crate::ssh::Ui::Profiles(
                        0,
                        list.unwrap_or_default(),
                    )))
                }),
                blocking(|| Box::new((Prefs::read(), Notes::read())), Msg::Init),
                blocking(huddlemux_core::editors::installed, |list| {
                    crate::open::Open::Found(list).into()
                }),
                persona,
                blocking(crate::ssh::fetch::tidy, |()| pictures::Act::Seen.into()),
                blocking(pictures::sweep, |()| pictures::Act::Seen.into()),
                blocking(crate::preview::sweep, |()| pictures::Act::Seen.into()),
                window::oldest()
                    .and_then(window::scale_factor)
                    .map(|f| Msg::Graphics(crate::graphics::Event::Scale(f))),
                focus(),
            ]),
        )
    }
    pub fn current(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    /// Rereads the model catalog when Codex or Claude Code changed its files,
    /// so new models and levels show without restarting.
    fn refresh_catalog(&mut self) {
        if self.library.catalog.stale() {
            let library = Arc::make_mut(&mut self.library);
            Arc::make_mut(&mut library.catalog).refresh();
        }
    }
    pub(crate) fn scan(&mut self, full: bool) -> Task<Msg> {
        // The window of another computer lists the chats of that one.
        if self.is_far() {
            self.scanning = false;
            return Task::none();
        }
        if self.scanning && self.epoch > 0 {
            self.scan_pending = Some(full || self.scan_pending.unwrap_or(false));
            return Task::none();
        }
        self.epoch += 1;
        let n = self.epoch;
        self.scanning = true;
        self.scanned = Instant::now();
        let store = self.store.clone();
        blocking(move || data::scan(store, full), move |v| Msg::Indexed(n, v))
    }
    pub(crate) fn save(&mut self) -> Task<Msg> {
        self.prefs.hand_over();
        self.extra.alike.note();
        blocking(crate::platform::many::save, Msg::Saved)
    }
    pub(crate) fn settings_open(&self) -> bool {
        matches!(
            self.page,
            Page::Settings | Page::Remote | Page::Connections | Page::Usage
        )
    }
    /// Says no to what a page of the settings asks, if it asks something.
    fn unask(&mut self) -> bool {
        self.rekey = None;
        if self.extra.sought.leave() {
            return true;
        }
        self.ssh.doubt.take().is_some() || self.ssh.folders.unask() || self.apart.unask()
    }
    /// A dialog of the chat stands over the page and takes what is typed.
    pub(crate) fn sheet(&self) -> bool {
        let t = self.current();
        let window = t.full_code.is_some() || t.lines.is_some() || t.viewer.is_some();
        let form = t.transfer.is_some()
            || t.side.is_some()
            || t.restore.is_some()
            || t.listing
            || t.pasted.is_some()
            || t.looks_at_chore()
            || t.aides.open.is_some() && self.aide_dock().is_none() && !self.aide_rests();
        let own = self.apart.setup.is_some() || self.saved.open.is_some();
        let own = own || self.apart.leaving.is_some() || self.returning();
        let own = own || self.onward_open() || self.labels.is_some() || self.rounds.is_some();
        let own = own || self.timed.open.is_some() || self.extra.card.is_some();
        let own = own || self.welcome_open();
        window || form || own || self.asks_full()
    }
    pub(crate) fn close_popup(&mut self) {
        if self.popup.take() == Some(Popup::Palette) {
            self.palette = Default::default()
        }
    }
    /// Rebuilds what the sidebar and an open palette show.
    pub(crate) fn filter(&mut self) {
        self.arrange();
        if self.palette_open() {
            self.look_again()
        }
    }
    /// Lists one project, or all. An empty new chat moves there with it, so
    /// the next message lands where the user is looking.
    fn only(&mut self, dir: Option<PathBuf>) -> Task<Msg> {
        self.projects = false;
        let mut tasks = Vec::new();
        if self.current().ssh.is_some() {
            tasks.push(self.ssh_event(crate::ssh::Ui::Local))
        }
        self.prefs.scope = dir;
        self.archive_offset = 0.;
        let t = self.current();
        let empty = t.ssh.is_none() && t.welcome();
        let scope = self.prefs.scope.clone();
        if let Some(dir) = scope.filter(|d| empty && *d != t.chat.cwd) {
            tasks.push(self.apply(Msg::Project(Some(dir))))
        }
        self.arrange();
        tasks.extend([
            operation::scroll_to("recent", scrollable::AbsoluteOffset { x: 0., y: 0. }),
            focus(),
            self.save(),
        ]);
        Task::batch(tasks)
    }
    pub(crate) fn new_tab(&mut self, chat: Chat, title: String) -> Task<Msg> {
        self.serial += 1;
        let mut tab = Tab::new(self.serial, chat, title);
        tab.chat.thinking = self.prefs.detail;
        self.apply_bypass_policy(&mut tab);
        if let Some(opts) =
            self.cached_acp_options(tab.chat.connection, None, tab.chat.model.as_deref())
        {
            tab.options = opts;
        }
        if self.current().docs.is_empty()
            && self.current().draft.text().is_empty()
            && !self.current().laden()
            && self.current().chat.id.is_none()
            && !self.current().busy
            && !self.current().waiting()
            && self.current().worker.is_none()
            && self.current().followups.queue.rows().is_empty()
        {
            self.tabs[self.active] = tab
        } else {
            self.active = self.tabs.len();
            self.tabs.push(tab)
        }
        self.activate()
    }
    /// Takes away what stands in front of the chat in a small window.
    pub(crate) fn show_chat(&mut self) {
        if self.width < 990. {
            self.left = false
        }
        if !self.docked() {
            self.right = false
        }
        self.uncover_chat()
    }
    /// Leaves the other pages, and a panel that has the whole page.
    fn uncover_chat(&mut self) {
        self.page = Page::Chat;
        (self.panel.whole, self.panel.list) = (false, false);
        if self.tasks_whole() {
            self.big = false
        }
    }
    /// The chat at this place is no longer open. Another one is in view instead.
    pub(crate) fn take_out(&mut self, i: usize) -> Tab {
        let old = self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.serial += 1;
            // The folder of a chat that came back can be gone.
            let dir = self.home_of(&old.chat.cwd);
            let dir = Some(dir).filter(|dir| !dir.as_os_str().is_empty());
            let dir = dir.unwrap_or(&self.prefs.dir).to_owned();
            let chat = self.fresh_chat(old.chat.connection, dir);
            let mut tab = Tab::new(self.serial, chat, "Yeni sohbet".into());
            self.begin_mode(&mut tab);
            self.tabs.push(tab)
        }
        let before = usize::from(i < self.active);
        self.active = self.active.saturating_sub(before).min(self.tabs.len() - 1);
        old
    }
    pub(crate) fn activate(&mut self) -> Task<Msg> {
        self.close_popup();
        let _ = self.picked.clear();
        self.cursor = None;
        self.mention = None;
        self.uncover_chat();
        self.menu = None;
        if self.width < 990. {
            self.left = false
        }
        if !self.docked() {
            self.right = false
        }
        self.tab().unread = false;
        self.projects = false;
        let t = &self.tabs[self.active];
        if t.ssh.is_some() {
            self.tasks = false;
        } else {
            self.prefs.usual.partner = Some(t.chat.connection);
            if !t.chat.cwd.as_os_str().is_empty() {
                self.prefs.dir = self.home_of(&t.chat.cwd).to_owned();
            }
        }
        if !self.prefs.dir.as_os_str().is_empty() {
            self.prefs.recent.retain(|p| p != &self.prefs.dir);
            self.prefs.recent.insert(0, self.prefs.dir.clone());
            self.prefs.recent.truncate(6);
        }
        self.filter();
        let save = self.save();
        let t = self.current();
        Task::batch([
            focus(),
            save,
            if t.follow {
                bottom()
            } else {
                operation::scroll_to(
                    steady::LIST,
                    scrollable::AbsoluteOffset { x: 0., y: t.scroll },
                )
            },
        ])
    }
    fn start(&mut self, cmd: Command) -> Task<Msg> {
        self.dispatch(cmd, None)
    }
    pub(crate) fn dispatch(&mut self, cmd: Command, retry: Option<u64>) -> Task<Msg> {
        let prompt = match &cmd {
            Command::Send(message) if self.prefs.auto_checkpoint => message.text.clone(),
            _ => String::new(),
        };
        let turn = self.current().turn;
        let mark = self.checkpoint_mark(&prompt);
        let sent = self.set_going(cmd, retry);
        // Over SSH the snapshot is asked for here, and the message only by its task.
        let goes = self.current().turn != turn;
        match goes
            .then(|| self.checkpoint_before(&prompt, mark))
            .flatten()
        {
            Some(point) => Task::batch([point, sent]),
            None => sent,
        }
    }
    fn set_going(&mut self, cmd: Command, retry: Option<u64>) -> Task<Msg> {
        if let Some(waits) = self.waits_for_version() {
            return waits;
        }
        if self.current().ssh.is_some() {
            return self.ssh_dispatch(cmd, retry);
        }
        let bus = self.bus.clone();
        let records = self.records.clone();
        let cat = self.library.catalog.clone();
        let (subagent_limit, no_agents) = (self.agent_limit(), self.agents_off());
        let hands = self.hands();
        let suggests = self.wants_next(self.current());
        let alone = self.goes_alone(&cmd);
        let t = self.tab();
        if t.busy || t.loading || t.transfer.is_some() || t.approval.is_some() {
            return Task::none();
        }
        // The chat is about to go on in a copy that is still being made.
        if t.making.is_some() {
            return Task::none();
        }
        if t.chat.cwd.as_os_str().is_empty() {
            t.error = "Önce bir proje klasörü ya da projesiz sohbet seç. Yazdıkların kalır.".into();
            return self.update(Msg::Choose);
        }
        let base = match system::own() {
            Ok(b) => b,
            Err(e) => {
                t.error = e;
                return Task::none();
            }
        };
        let outbound = match (&cmd, &t.carry) {
            (Command::Send(message), Some(ctx)) if !alone => {
                let text = &message.text;
                if text.len() + ctx.prefix.len() > ctx.available(message.pictures.len()) {
                    t.error="Mesaj ve seçilen geçmiş aktarım sınırını aştı. Mesajı kısalt veya geçmişi kaldır.".into();
                    return Task::none();
                }
                Command::Send(worker::Message {
                    text: format!("{}{text}", ctx.prefix),
                    pictures: message.pictures.clone(),
                })
            }
            _ => cmd.clone(),
        };
        self.size_goes();
        let t = self.tab();
        t.leave_terminal();
        t.turn += 1;
        t.busy = true;
        // Stopping the turn before it does not stop this one.
        t.cancelled = false;
        t.order = Some(cmd.clone()).filter(|cmd| !matches!(cmd, Command::Send(_)));
        t.error.clear();
        t.notice.clear();
        t.streaming = false;
        t.start = Some(Instant::now());
        if let Command::Send(message) = cmd {
            t.arm();
            t.quotes_leave(alone);
            if t.docs.is_empty() && !t.named {
                t.title = huddlemux_core::naming::of(&message.text)
            }
            t.follow = true;
            t.begin_attempt(message, retry);
        }
        let worker = t
            .worker
            .get_or_insert_with(|| Handle::start(&bus, t.id, base, records));
        (t.chat.subagent_limit, t.chat.no_agents) = (subagent_limit, no_agents);
        (t.chat.suggests, t.chat.hands) = (suggests, hands);
        let result = worker.run(Input {
            chat: t.chat.clone(),
            turn: t.turn,
            cmd: outbound,
            outgrown: t.outgrown,
            catalog: cat,
        });
        if let Err(e) = result {
            t.busy = false;
            t.start = None;
            t.carry = t.spent.take().or(t.carry.take());
            if let Some(a) = t.attempt() {
                a.finish(true, false, false)
            } else {
                t.error = e
            }
            t.response = None;
        } else {
            t.outgrown = false;
            if let Some(a) = t.attempt() {
                a.status = Phase::Starting;
            }
        }
        self.filter();
        self.follow_turn()
    }
    /// Shows the turn that has just begun, unless its chat is not the open one.
    pub(crate) fn follow_turn(&mut self) -> Task<Msg> {
        if self.behind {
            return Task::none();
        }
        self.menu = None;
        Task::batch([focus(), bottom()])
    }
    /// A menu names its message by the place that it has. That changes with older messages.
    pub(crate) fn leave_menu(&mut self, id: u64) {
        if self.current().id == id && matches!(self.popup, Some(Popup::Message(_))) {
            self.close_popup()
        }
    }
    pub(crate) fn load(&mut self, reset: bool) -> Task<Msg> {
        if !reset && self.current().end.is_none() {
            return self.load_earlier();
        }
        if self.current().ssh.is_some() {
            return self.ssh_read(self.current().id, !reset);
        }
        Self::load_history(self.tab(), reset)
    }
    pub(crate) fn load_history(t: &mut Tab, reset: bool) -> Task<Msg> {
        if t.ssh.is_some() {
            return Task::none();
        }
        if t.busy {
            return Task::none();
        }
        if t.chat.source.is_none() {
            return Task::none();
        }
        t.history_gen += 1;
        let seq = t.history_gen;
        t.loading = true;
        let id = t.id;
        let chat = t.chat.clone();
        let end = if reset { None } else { t.end };
        if reset {
            let waited = t.waits_with();
            t.continuation = None;
            t.earlier = Default::default();
            t.quoted.clear();
            t.docs.clear();
            t.skipped_pages.clear();
            t.heights.clear();
            t.log = None;
            t.wait_ends(waited);

            t.end = None
        }
        blocking(
            move || {
                // An older page changes nothing that was picked since the first one.
                let chat = if reset { chat.recall() } else { chat };
                let path = chat.source.as_deref().ok_or("Geçmiş dosyası bulunamadı.")?;
                let log = reset.then(|| crate::elsewhere::Source::open(path, &chat));
                let log = log.flatten();
                let end = log.as_ref().map(|log| log.at()).or(end);
                let (docs, end) = past::read(path, &chat, end).map_err(|e| e.to_string())?;
                Ok(Box::new(History {
                    homeless: reset && !chat.cwd.is_dir(),
                    chat,
                    docs: past::Page::new(docs),
                    end,
                    log,
                }))
            },
            move |v| Msg::Loaded(id, seq, v),
        )
    }
    pub(crate) fn usage_owner(&self) -> String {
        self.owner_of(self.current())
    }
    pub(crate) fn owner_of(&self, t: &Tab) -> String {
        if let Some(s) = &t.ssh {
            format!(
                "{}:{}",
                s.space,
                self.ssh.links.get(&s.space).map_or(0, |l| l.generation)
            )
        } else {
            "local".into()
        }
    }
    fn totals(&mut self) -> Task<Msg> {
        self.measure(false)
    }
    pub(crate) fn measure(&mut self, live: bool) -> Task<Msg> {
        let owner = self.usage_owner();
        if self.usage.owner != owner {
            self.usage = Usage {
                owner: owner.clone(),
                days: 7,
                ..Default::default()
            }
        }
        if live
            && (self.usage.loading
                || self
                    .usage
                    .last
                    .is_some_and(|x| x.elapsed() < Duration::from_secs(3)))
        {
            return Task::none();
        }
        if live {
            self.usage.last = Some(Instant::now())
        }
        self.usage_epoch += 1;
        let n = self.usage_epoch;
        self.usage.loading = true;
        self.usage.error.clear();
        let result = move |r| Msg::Totals(n, owner.clone(), r);
        let settings = self.usage.clone();
        if self.current().ssh.is_some() {
            let Some(link) = self.ssh_link() else {
                return self.update(result(Err("SSH bağlantısı kesildi.".into())));
            };
            let pipe = link.pipe.clone();
            let request = serde_json::json!({"op":"usage","project":link.root,"days":settings.days,"connection":settings.filter.map(|x|x.command()),"model":settings.model,"refresh":live});
            return blocking(
                move || {
                    let (_, v) = pipe.suite_request(request)?;
                    huddlemux_core::allowance::Dashboard::decode(v.to_string().as_bytes())
                        .ok_or("Uzak ölçüm okunamadı.".into())
                },
                result,
            );
        }
        let store = self.store.clone();
        let dir = self.current().chat.cwd.clone();
        let all = self.all;
        blocking(move || data::usage(store, dir, all, settings), result)
    }
    pub(crate) fn work(&mut self, line: String) -> Task<Msg> {
        if self.current().approval.is_some() && self.current().ssh.is_none() {
            return Task::none();
        }
        if let Some(call) = crate::git::typed(&line) {
            return self.git(call);
        }
        if self.current().ssh.is_some() {
            return self.ssh_command(line);
        }
        let shared = self.work.clone();
        let t = self.current();
        let id = t.id;
        let git = matches!(
            line.split_whitespace().next(),
            Some("/git" | "/review" | "/undo" | "/redo" | "/diff")
        );
        let mut chat = t.chat.clone();
        if let Some(dir) = t.git_dir().filter(|_| git) {
            chat.cwd = dir
        }
        let of = Of::here(git, &chat.cwd);
        blocking(
            move || {
                shared
                    .lock()
                    .map_err(|_| "Görevler kilitli.")?
                    .command(&chat, &line)
                    .map(Box::new)
            },
            move |r| Msg::Worked(id, of.clone(), r),
        )
    }
    pub fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            iced::time::every(Duration::from_secs(60)).map(|_| Msg::Minute),
            window::close_requests().map(|_| crate::keep::Event::Cross.into()),
            iced::system::theme_changes().map(Msg::System),
            self.bus.events().map(Msg::Wire),
            self.logs(),
            self.listen_to_keys(),
            self.extra.consoles.events(),
            self.aides(),
            self.chore_log(),
            self.chore_pages(),
            crate::drawing::store::work(),
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Msg::Held(m)),
                iced::Event::Window(window::Event::FileDropped(path)) => {
                    Some(Msg::Dropped(vec![path]))
                }
                iced::Event::Window(window::Event::FileHovered(_)) => {
                    Some(pictures::Act::Over(true).into())
                }
                iced::Event::Window(window::Event::FilesHoveredLeft) => {
                    Some(pictures::Act::Over(false).into())
                }
                iced::Event::Window(window::Event::Focused) => Some(Msg::Window(true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Msg::Window(false)),
                iced::Event::Window(
                    window::Event::Opened { size, .. } | window::Event::Resized(size),
                ) => Some(Msg::Size(size)),
                iced::Event::Window(window::Event::Rescaled(f)) => {
                    Some(Msg::Graphics(crate::graphics::Event::Scale(f)))
                }
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Msg::Release)
                }
                iced::Event::Mouse(mouse::Event::ButtonPressed(
                    way @ (mouse::Button::Back | mouse::Button::Forward),
                )) => Some(crate::titlebar::Act::Go(way == mouse::Button::Back).into()),
                _ => None,
            }),
        ];
        // A screenshot needs one frame that no timer disturbs.
        #[cfg(feature = "visual-test")]
        if self.visual.taking {
            return Subscription::batch(subs);
        }
        subs.extend(self.veil_subscription());
        if let Some(pulse) = self.ssh_subscription() {
            subs.push(pulse)
        }
        subs.extend(self.install_beat());
        if self.menu.is_some() && !self.settings_open() {
            subs.push(iced::event::listen_with(|event, status, _| {
                crate::composer::menu::key(&event, status)
            }));
        }
        subs.extend(self.ledger_pulse());
        subs.extend(self.welcome_keys());
        if let Some(pulse) = self.git_pulse() {
            subs.push(iced::time::every(pulse).map(|_| crate::git::Call::Pulse.into()))
        }
        if let Some(pulse) = self.storage_pulse() {
            subs.push(iced::time::every(pulse).map(|_| crate::storage::Act::Look.into()))
        }
        if let Some(pulse) = self.alike_pulse() {
            subs.push(iced::time::every(pulse).map(|_| crate::alike::Act::Pulse.into()))
        }
        if let Some(pulse) = self.reader_pulse() {
            subs.push(iced::time::every(pulse).map(|_| crate::reader::Act::Pulse.into()))
        }
        if self.git_ticks() {
            let tick = iced::time::every(Duration::from_millis(500));
            subs.push(tick.map(|_| crate::git::Call::Time.into()))
        }
        if self.lines_walk() {
            subs.push(iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(k @ (Named::ArrowDown | Named::ArrowUp)),
                    modifiers,
                    ..
                }) if status == iced::event::Status::Ignored && modifiers.is_empty() => {
                    Some(crate::touched::Act::Next(k == Named::ArrowDown).into())
                }
                _ => None,
            }))
        }
        if self.walks_pictures() {
            subs.push(iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(k @ (Named::ArrowRight | Named::ArrowLeft)),
                    modifiers,
                    ..
                }) if status == iced::event::Status::Ignored && modifiers.is_empty() => {
                    Some(pictures::Act::Step(k == Named::ArrowRight).into())
                }
                _ => None,
            }))
        }
        if self.git_walks() {
            subs.push(iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(k @ (Named::ArrowDown | Named::ArrowUp)),
                    modifiers,
                    ..
                }) if status == iced::event::Status::Ignored && modifiers.is_empty() => {
                    Some(crate::git::Call::Next(k == Named::ArrowDown).into())
                }
                _ => None,
            }));
        }
        if self.walks() {
            subs.push(crate::walk::keys())
        }
        subs.extend(self.due_clock());
        if self.palette_open() {
            subs.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(key),
                    ..
                }) => Some(Msg::Palette(match key {
                    Named::ArrowDown => Move::Step(true),
                    Named::ArrowUp => Move::Step(false),
                    Named::PageDown => Move::Leap(true),
                    Named::PageUp => Move::Leap(false),
                    _ => return None,
                })),
                _ => None,
            }));
        }
        if self.settings_open() && self.extra.sought.on() {
            subs.push(crate::preferences::sought_keys())
        }
        if self.toast.is_some() || self.copied.is_some() {
            subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Msg::ToastTime))
        } else if self.page == Page::Settings && self.alerts.runs() {
            // The system answers late whether it shows notes.
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::ToastTime))
        }
        if self.drag.is_some() {
            subs.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Msg::Move(position))
                }
                _ => None,
            }))
        }
        if self.remote.running {
            subs.push(
                iced::time::every(Duration::from_millis(180))
                    .map(|_| Msg::Peer(crate::remote::Ui::Poll)),
            )
        }
        if self.remote.host.is_some() {
            subs.push(iced::time::every(Duration::from_millis(225)).map(|_| Msg::Tick))
        }
        if self.page == Page::Usage
            || (self.prefs.idle_minutes > 0
                && self
                    .tabs
                    .iter()
                    .any(|t| !t.busy && t.worker.is_some() && t.worker_idle_since.is_some()))
        {
            subs.push(iced::time::every(Duration::from_secs(30)).map(|_| Msg::QuotaTime))
        }
        if self.list.active > 0
            || self.tabs.iter().any(|t| {
                t.busy
                    || t.runs_there()
                    || t.crew_works()
                    || t.makes()
                    || t.docs
                        .last()
                        .and_then(|d| d.attempt.as_ref())
                        .is_some_and(|a| a.remaining() > 0)
            })
        {
            subs.push(iced::time::every(Duration::from_millis(350)).map(|_| Msg::Tick))
        }
        subs.push(self.new_logs());
        #[cfg(feature = "visual-test")]
        subs.push(crate::visual::subscription());
        Subscription::batch(subs)
    }
}
impl App {
    pub(crate) fn slash(&mut self, line: &str) -> Task<Msg> {
        if let Some(line) = crate::composer::commands::shell(line) {
            return self.work(format!("/run {SHELL_SIGN}{line}"));
        }
        let (cmd, arg) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let arg = arg.trim();
        let name = cmd.trim_start_matches('/');
        if !crate::composer::taken(name)
            && let Some(prompt) = self.prompt(name).cloned()
        {
            return self.write_prompt(&prompt, arg);
        }
        match cmd {
            "/prompts" => self.update(crate::shelf::Act::Open.into()),
            "/guide" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Guide)),
            "/health" => self.guide_page(crate::suite::guide::Page::Health),
            "/layout" => self.guide_page(crate::suite::guide::Page::Layout),
            "/recovery" => self.guide_page(crate::suite::guide::Page::Recovery),
            "/whatsnew" => self.guide_page(crate::suite::guide::Page::News),
            "/simple" | "/expert" => self.guide_mode(cmd == "/simple"),
            "/new" => self.update(Msg::New(self.new_partner())),
            "/connect" => self.update(Msg::Menu(Menu::Providers)),
            "/api" | "/sub" | "/acp" => match Connection::slash(cmd, arg) {
                Ok(c) => self.update(Msg::New(c)),
                Err(e) => {
                    self.tab().error = e;
                    Task::none()
                }
            },
            "/model" | "/effort" | "/mode" | "/thinking" => {
                if !arg.is_empty() {
                    let arg = match cmd {
                        "/effort" => self.effort_typed(arg),
                        _ => arg.into(),
                    };
                    return self.update(Msg::Pick(cmd[1..].into(), arg));
                }
                self.update(Msg::Menu(match cmd {
                    "/model" => Menu::Model,
                    "/effort" => Menu::Effort,
                    "/mode" => Menu::Mode,
                    _ => Menu::Detail,
                }))
            }
            "/read" => {
                let open = self.find(crate::find::Ask::Open);
                if arg.is_empty() {
                    return open;
                }
                let text = crate::find::Ask::Text(arg.into());
                Task::batch([open, self.find(text)])
            }
            "/plan" => self.plan_line(arg),
            "/ask" if arg.is_empty() => self.update(crate::side::Act::Open(None).into()),
            "/load" if self.current().chat.connection.profile().is_none() => {
                self.tab().error = "Bu asistanın geçmişi zaten bilgisayarından okunuyor.".into();
                Task::none()
            }
            "/load" => self.start(Command::Open(true)),
            "/history" | "/resume" => {
                if !arg.is_empty() {
                    let dir = &self.current().chat.cwd;
                    let mut results = self.library.rows.iter().enumerate().filter(|(_, r)| {
                        self.home_of(&r.chat.cwd) == self.home_of(dir)
                            && r.chat.id.as_ref().is_some_and(|id| id.starts_with(arg))
                    });
                    if let Some((i, _)) = results.next()
                        && results.next().is_none()
                    {
                        return self.update(Msg::Open(i));
                    }
                }
                self.update(Move::Open(Level::Chats, arg.into()).into())
            }
            "/queue" => self.update(Msg::Queue(crate::follow::Action::Show)),
            "/subagents" => self.update(Msg::AgentList(0)),
            "/status" | "/activity" => self.update(crate::details::Act::Open.into()),
            "/usage" => self.update(Msg::Page(Page::Usage)),
            "/remote" => self.update(Msg::Page(Page::Remote)),
            "/options" | "/settings" => self.update(Msg::Page(Page::Settings)),
            "/doctor" => self.update(Msg::Page(Page::Connections)),
            "/remember" => self.take_note(arg),
            "/chrome" => self.turn_chrome(),
            "/hud" => {
                self.tab().show_hud = !self.current().show_hud;
                Task::none()
            }
            "/resources" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Resources))
            }
            "/timeline" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Timeline))
            }
            "/ghost" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Ghost)),
            "/continuity" => self.suite_act(crate::suite::Act::Open(
                crate::suite::DialogKind::Continuity,
            )),
            "/xray" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Xray)),
            "/release" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Release))
            }
            "/map" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Map)),
            "/conflicts" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Conflicts))
            }
            "/inbox" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Inbox)),
            "/historypoints" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::History))
            }
            "/tools" => self.launch_shortcut(arg),
            "/pipeline" => {
                if !arg.is_empty() && !self.extra.suite.pipeline.running {
                    self.extra.suite.pipeline.prompt = arg.into();
                }
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Pipeline))
            }
            "/verify" => {
                if !arg.is_empty() {
                    self.enable_verify(arg);
                }
                self.open_verify_dialog()
            }
            "/sprint" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Sprint)),
            "/issues" | "/prs" => {
                self.extra.suite.github.tab = if cmd == "/prs" { 3 } else { 0 };
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Github))
            }
            "/ci" => {
                self.extra.suite.github.tab = 1;
                let open =
                    self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Github));
                let ci = self.suite_act(crate::suite::Act::CiRefresh);
                Task::batch([open, ci])
            }
            "/logs" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Logs)),
            "/hunks" => self.suite_act(crate::suite::Act::Go(crate::suite::hub::Place::Git)),
            "/secrets" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Secrets))
            }
            "/context" => self.size_order(arg),
            "/files" => self.suite_act(crate::suite::Act::Go(crate::suite::hub::Place::Files)),
            "/fleet" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Fleet)),
            "/services" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Services))
            }
            "/db" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Db)),
            "/prune" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Prune)),
            "/tags" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Tags)),
            "/backup" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Backup)),
            "/sandbox" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Intel)),
            "/rules" | "/intel" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Rules))
            }
            "/fixes" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Fixes)),
            "/packages" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Packages))
            }
            "/bench" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Bench)),
            "/standup" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Standup))
            }
            "/clipboard" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Clipboard))
            }
            "/team" => self.panel_act(crate::panel::Act::Show(crate::panel::Tab::Team)),
            "/failover" => self.suite_act(crate::suite::Act::FailoverNow),
            "/speak" => {
                if self.extra.suite.pro.speaks() {
                    self.suite_act(crate::suite::Act::SpeakStop)
                } else if let Some(idx) = self.current().docs.iter().rposition(|d| !d.user) {
                    self.suite_act(crate::suite::Act::SpeakMessage(idx))
                } else {
                    self.toast(Toast::new("Sesli okunacak yanıt yok."))
                }
            }
            "/split" => self.suite_act(crate::suite::Act::Go(crate::suite::hub::Place::Beside)),
            "/term" => {
                if arg.is_empty() {
                    return self
                        .suite_act(crate::suite::Act::Go(crate::suite::hub::Place::Terminal));
                }
                self.console_act(crate::console::Act::Type(Ok(arg.into()), true))
            }
            "/ports" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Tunnels)),
            "/checkpoints" => self.suite_act(crate::suite::Act::Open(
                crate::suite::DialogKind::Checkpoints,
            )),
            "/profile" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Profile))
            }
            "/mcp" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Mcp)),
            "/voice" => self.suite_act(crate::suite::Act::VoiceStart),
            "/notify" => self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Webhook)),
            "/decisions" => {
                self.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Decisions))
            }
            "/ask" | "/git" | "/review" | "/undo" | "/redo" | "/diff" | "/agent" | "/agents"
            | "/output" | "/stop" | "/wait" | "/run" | "/worktree" => self.work(line.into()),
            _ => {
                self.tab().error = unknown(line);
                Task::none()
            }
        }
    }
    /// Opens or closes a part of a message. The row that was pressed has to
    /// stay under the pointer, so the list no longer follows its end.
    fn unfolds(&self, msg: &Msg) -> bool {
        match msg {
            Msg::Step(..) | Msg::WholeStep(..) | Msg::Group(..) | Msg::Expand(..) => true,
            Msg::Thought(..) => true,
            Msg::Details(_) | Msg::WholePlan(_) | Msg::Unfold(_) | Msg::DiffLines(..) => true,
            Msg::Proposal(crate::story::proposal::Act::Fold(_)) => true,
            // The task panel shows the same agents beside the list.
            Msg::AgentList(1..) | Msg::AgentChoice(..) => !self.tasks,
            _ => false,
        }
    }
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        // 60fps fast path for pure scroll/layout/cursor events: skip 25+ heavy bookkeeping scans.
        if matches!(
            msg,
            Msg::ArchiveScroll(_)
                | Msg::ComposerSize(..)
                | Msg::Panel(crate::panel::Act::Scrolled(_))
        ) || matches!(&msg, Msg::Edit(a) if !a.is_edit())
            || matches!(&msg, Msg::Extra(crate::extra::Act::Preview(act)) if act.light())
            || matches!(&msg, Msg::Extra(crate::extra::Act::Sketch(act)) if act.light())
        {
            return self.apply(msg);
        }
        if let Msg::Scrolled(_, remaining) = msg {
            let had_badge = self.current().fresh || self.current().unread;
            let task = self.apply(msg);
            self.raw_editors();
            let task = Task::batch([task, self.tab().update_previews()]);
            if had_badge && remaining <= NEAR_END && self.focused && self.page == Page::Chat {
                (self.tab().fresh, self.tab().unread) = (false, false);
                self.arrange();
            }
            return task;
        }
        crate::shortcuts::say(&self.prefs.keys);
        crate::lang::choose(self.prefs.language);
        if self.unfolds(&msg) {
            self.tab().stand()
        }
        let name = self.leave_name(&msg);
        let before = self.keep_watch(&msg);
        let task = Task::batch([name, self.apply(msg)]);
        self.restore_panel_layout();
        if !matches!(
            self.extra.card,
            Some(crate::extra::Card::Suite(crate::suite::DialogKind::Backup))
        ) {
            let backup = &mut self.extra.suite.pro;
            if !backup.backup_pass.is_empty() || backup.backup_preview.is_some() {
                backup.backup_pass.clear();
                backup.backup_preview = None;
                backup.backup_revision = backup.backup_revision.wrapping_add(1);
            }
        }
        // New tabs and a changed setting: estimates follow the clock line, and
        // old turns fold like the ones that end in this window.
        // Nobody sees a request behind something else, so no key and no press answers it.
        let covered = self.chat_covered() || self.sheet() || self.asks_stop();
        let covered = covered || self.popup.is_some() || self.projects || self.is_mini();
        let shown = self.page == Page::Chat && !covered;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if let Some((key, _)) = t.full_code
                && !t.docs.iter().any(|d| d.key == key)
            {
                t.full_code = None;
            }
            t.density(self.prefs.compact);
            t.show_clocks(self.prefs.clock);
            t.fold(self.prefs.collapse && self.prefs.show_summary(t.chat.connection));
            t.follow_card(shown && i == self.active)
        }
        if self.focused && self.page == Page::Chat && !self.is_mini() && self.current().follow {
            (self.tab().fresh, self.tab().unread) = (false, false)
        }
        let read = self.read_marked();
        self.see_chat();
        self.trail_follows();
        self.sees_place();
        self.servers_follow();
        let standing = self.standing_key();
        if self.standing != standing {
            self.standing = standing;
            self.arrange()
        }
        let task = Task::batch([
            task,
            self.pair_follows(),
            self.remind_follows(),
            self.jobs_follow(),
            self.suite_follows(),
            self.sizes_follow(),
            self.mini_follows(),
            read,
            self.settle_names(),
            self.looks_back(),
            self.looks_for_goal(),
            self.find_on(),
            self.own_on(),
            self.commands_here(),
            self.look_at_place(),
            self.panel_follows(),
            self.preview_follows(),
            self.ledger_follows(),
            self.follow_aides(),
        ]);
        self.raw_editors();
        self.tidy_follows();
        self.read_answer();
        let task = Task::batch([task, self.read_finds(), self.tab().update_previews()]);
        self.stay_awake();
        let task = if self.closing {
            task
        } else {
            self.tell_shell();
            Task::batch([
                task,
                self.rounds_follow(),
                self.go_on(),
                self.enters_now(),
                self.tell(),
                self.tell_low(),
                self.waiting_follows(),
                self.watch_cap(),
                self.cache_size_follow(),
                self.seat(),
                self.keep_up(before),
            ])
        };
        if let Some(hub) = &self.remote.live.hub {
            hub.sync(self)
        }
        task
    }
    pub(crate) fn apply(&mut self, msg: Msg) -> Task<Msg> {
        if let Msg::Mild(msg) = msg {
            self.mild = true;
            let task = self.apply(*msg);
            self.mild = false;
            return task;
        }
        if let Msg::Dropped(_) = &msg {
            // Whatever becomes of the files, nothing hangs over the window any more.
            self.held = false;
            self.load.fall()
        }
        if let Some(task) = self.keep_route(&msg) {
            return task;
        }
        if self.holds_words(&msg) || self.mini_keeps(&msg) || self.welcome_keeps(&msg) {
            return Task::none();
        }
        if self.arriving() {
            match msg {
                Msg::Escape if self.mild => return Task::none(),
                Msg::Escape | Msg::SettingsDone => return self.ssh_event(crate::ssh::Ui::Abort),
                // There is no chat yet for what is typed or dropped here.
                Msg::TypeOn(_) | Msg::Dropped(_) => return Task::none(),
                _ => {}
            }
        }
        if self.closing {
            return if matches!(msg, Msg::Closed) {
                self.servers_close();
                iced::exit()
            } else {
                Task::none()
            };
        }
        if matches!(
            &msg,
            Msg::Menu(_)
                | Msg::Page(_)
                | Msg::Preferences(_)
                | Msg::New(_)
                | Msg::Work(_)
                | Msg::Tasks
                | Msg::ToggleRight
                | Msg::Aside(crate::details::Act::Open)
                | Msg::Chore(_)
                | Msg::Mcp(_)
                | Msg::Choose
                | Msg::Free(_)
                | Msg::Select(_)
                | Msg::Copy(_)
                | Msg::CopyCode(..)
                | Msg::Wrap
                | Msg::Details(_)
                | Msg::EditAgain(_)
                | Msg::Retry(..)
                | Msg::Broken(_)
                | Msg::FullCode(_)
                | Msg::CopyLink(_)
                | Msg::OpenLink(_)
                | Msg::CopyText(_)
                | Msg::Start(_)
                | Msg::Refresh
        ) || matches!(&msg, Msg::Repo(call) if call.closes())
        {
            self.close_popup();
            self.projects = false;
        }
        if let Msg::Window(focused) = msg {
            self.focused = focused;
            self.snip_sees(focused);
            if !focused {
                let _ = self.numbers.hold(false);
                self.picked.held(Default::default());
                return Task::none();
            }
            // A chat may have been started in a terminal meanwhile.
            let archive = if !self.scanning && self.scanned.elapsed() > ARCHIVE_AGE {
                self.scan(false)
            } else {
                self.look_for_logs()
            };
            // Someone who follows the steps comes back from a terminal.
            let programs = self.apply(Msg::Rescan(self.page == Page::Connections));
            let shelf = self.look_at_shelf();
            let calm = crate::motion::ask();
            let quotas = self.ask_quotas();
            let left = self.ask_for_left();
            let greet = self.welcome_note();
            let others = Task::batch([self.look_at_others(), self.take_place(), left, greet]);
            let ssh_sync = self.ssh_sync_now();
            return Task::batch([
                archive,
                programs,
                self.glance(),
                self.reader_glance(),
                calm,
                shelf,
                quotas,
                others,
                ssh_sync,
            ]);
        }
        if self.current().ssh.is_some()
            && let Some(task) = self.ssh_route(&msg)
        {
            return task;
        }
        match msg {
            Msg::Ssh(m) => {
                let task = self.ssh_event(Arc::unwrap_or_clone(m));
                self.far_names();
                return task;
            }
            Msg::Shortcut(m) => {
                if self.heeds(&m) {
                    return self.apply(*m);
                }
            }
            Msg::Do(what) if self.is_mini() && what != crate::shortcuts::Do::Mini => {}
            Msg::Do(what) => return self.perform(what),
            Msg::Elsewhere(event) => return self.terminal_event(event),
            Msg::Others(news) => return self.others_said(*news),
            Msg::Repo(call) => return self.git(call),
            Msg::Popup(p) => {
                self.close_popup();
                self.projects = false;
                self.menu = None;
                self.popup = p;
                self.popup_at = None;
                match p {
                    None => return focus(),
                    Some(Popup::Message(i)) => return crate::story::menu::find(i),
                    Some(Popup::Waiting(id)) => return crate::composer::waiting::find(id),
                    Some(Popup::SshAccess(_)) => return crate::ssh::find_control(),
                    Some(_) => {}
                }
            }
            Msg::Further(list) => return crate::fade::further(list),
            Msg::PopupAt(at) => {
                // Dots that are out of view leave the menu under the end of the header.
                let end = self.width - self.right_width() - 18.;
                let corner = iced::Point::new(end, crate::header::HEADER_H - 8.);
                let corner = iced::Rectangle::new(corner, iced::Size::ZERO);
                let at = at.map(|at| self.in_page(at));
                self.popup_at = Some(at.unwrap_or(corner))
            }
            Msg::SettingsIndex => self.settings_index = true,
            Msg::Viewport(id, h) if id == self.current().id => self.tab().viewport = h,
            Msg::ComposerSize(id, h) if id == self.current().id => self.tab().composer_bounds = h,
            Msg::Peer(msg) => return self.peer(msg),
            Msg::Versions(act) => return self.versions_act(act),
            Msg::Cancel if self.page == Page::Remote => {
                return self.peer(crate::remote::Ui::Cancel);
            }
            Msg::Quit => {
                // This includes the time spent saving, closing the share and stopping workers.
                crate::threads::quits();
                let hide =
                    window::latest().and_then(|id| window::set_mode(id, window::Mode::Hidden));
                self.leave_place();
                self.waiting = Default::default();
                self.ssh.close();
                self.remote.live.clear();
                if self.ready {
                    self.prefs.hand_over()
                }
                let host = self.remote.host.take();
                if let Some(h) = &host {
                    h.stop()
                }
                self.closing = true;
                let keep = self.keep_last();
                let handles = self
                    .tabs
                    .iter_mut()
                    .filter_map(|t| t.worker.take().map(Handle::close))
                    .collect::<Vec<_>>();
                let work = std::mem::take(&mut self.work);
                let mut runs = self.stop_git();
                runs.extend(self.stop_copies());
                runs.extend(self.consoles_close());
                runs.extend(self.hand_overs());
                let records = self.records.clone();
                let notes = self.alerts.close();
                let icon = self.shell.close();
                let preview = self.extra.preview.close();
                let cleanup = blocking(
                    move || {
                        keep();
                        if let Some(over) = preview {
                            over()
                        }
                        let _ = crate::platform::many::save();
                        if let Some(h) = host.and_then(|h| Arc::try_unwrap(h).ok()) {
                            h.shutdown()
                        }
                        let deadline = Instant::now() + Duration::from_secs(5);
                        if let Ok(mut supervisor) = work.lock() {
                            *supervisor = Default::default();
                        }
                        let left = |until: Instant| until.saturating_duration_since(Instant::now());
                        for closed in handles {
                            let _ = closed.recv_timeout(left(deadline));
                        }
                        huddlemux_core::subscription::quits();
                        // Git gets time to take its locks away.
                        let deadline = deadline + Duration::from_secs(2);
                        for over in runs {
                            let _ = over.recv_timeout(left(deadline));
                        }
                        records.close();
                        icon();
                        notes()
                    },
                    |_| Msg::Closed,
                );
                return Task::batch([hide, cleanup]);
            }
            Msg::Keep(event) => return self.keep_event(event),
            Msg::Veil(event) => return self.veil_event(event),
            Msg::System(m) => self.system_theme(m == iced::theme::Mode::Dark),
            Msg::Init(read) => {
                let (p, notes) = *read;
                self.notes = notes;
                self.ready = true;
                self.right = false;
                self.tab().chat.thinking = p.detail;
                self.prefs = p;
                if let Some(layout) = self.prefs.layout {
                    self.workspace_layout(layout);
                } else {
                    self.prefs.tab = crate::panel::Tab::Details;
                }
                self.stand();
                self.homes_kept();
                crate::preferences::tidy();
                let auto_check = if self.prefs.auto_update && !cfg!(test) {
                    self.news(crate::preferences::News::AskSilent)
                } else {
                    Task::none()
                };
                if self.is_far() {
                    return Task::batch([
                        self.zoomed(),
                        self.listen_to_notes(),
                        self.look_at_shelf(),
                        auto_check,
                    ]);
                }
                if self.keep.unplaced(self.current()) {
                    self.first_chat()
                }
                return Task::batch([
                    self.scan(false),
                    focus(),
                    self.zoomed(),
                    self.listen_to_notes(),
                    self.look_at_shelf(),
                    self.arrived(),
                    self.welcome_begins(),
                    auto_check,
                    Task::done(Msg::Rescan(true)),
                ]);
            }
            Msg::Free(act) => return self.free_act(act),
            Msg::Choose => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(crate::lang::say("Proje klasörü seç"))
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_owned())
                    },
                    Msg::Project,
                );
            }
            Msg::Project(None) => return focus(),
            Msg::Project(Some(dir)) => {
                let t = self.current();
                let task = if t.welcome() && t.ssh.is_none() {
                    self.move_to(dir)
                } else {
                    let chat = self.fresh_chat(t.chat.connection, dir);
                    self.new_tab(chat, "Yeni sohbet".into())
                };
                if self.prefs.scope.is_some() {
                    let dir = &self.current().chat.cwd;
                    self.prefs.scope = Some(self.home_of(dir).to_owned())
                }
                self.filter();
                return Task::batch([task, self.scan(false), self.scan_programs(true)]);
            }
            Msg::Apart(act) => return self.apart_act(act),
            Msg::Returned(act) => return self.return_act(act),
            Msg::Side(act) => return self.side_act(act),
            Msg::Shelf(act) => return self.shelf_act(act),
            Msg::Along(act) => return self.along_act(act),
            Msg::Aide(act) => return self.aide_act(act),
            Msg::Team(act) => return self.team_act(act),
            Msg::Quote(act) => return self.quote_act(act),
            Msg::OutputQuestion(input) => return self.question_typed(input),
            Msg::AskOutput(id, provider) => {
                if self.current().waiting() {
                    return Task::none();
                }
                return self.ask_output(id, provider);
            }
            Msg::ReviewPreview => {
                self.tab().noting = None;
                if self.current().ssh.is_some()
                    && let Some(s) = &self.current().git.selection
                    && let Some(ticket) = &s.ticket
                {
                    let notes = s
                        .notes
                        .iter()
                        .map(|(i, n)| serde_json::json!({"line":i,"note":n}))
                        .collect::<Vec<_>>();
                    return self.ssh_work(serde_json::json!({"action":"review-preview","ticket":ticket,"notes":notes}),true);
                }
                if self.current().ssh.is_none()
                    && !self.current().waiting()
                    && let Some(s) = self.current().git.selection.clone()
                {
                    match s.preview() {
                        Ok(detail) => {
                            self.permission += 1;
                            self.tab().about = self.git_folder();
                            self.tab().approval = Some((
                                self.permission,
                                Approval {
                                    title: s.title(),
                                    detail,
                                    action: crate::work::Action::Opinion(s),
                                },
                            ))
                        }
                        Err(e) => {
                            let dir = self.git_folder().unwrap_or_default();
                            return self.git(crate::git::Call::Said(dir, Err(e)));
                        }
                    }
                }
            }
            Msg::AddFinding(finding) => {
                let words = finding
                    .lines()
                    .map(|line| format!("> {line}").trim_end().to_owned());
                let words = words.collect::<Vec<_>>().join("\n");
                let words = format!("İkinci görüşten:\n{words}");
                self.tasks = false;
                return self.add_to_message(&words);
            }
            Msg::Queue(_) if self.waits_for_files(&msg) => return Task::none(),
            Msg::Queue(action) => return self.queue_action(action),
            Msg::Switch(c) => return self.switch_provider(c),
            Msg::Relieve(c, input) => {
                let t = self.current();
                // A quota can change between drawing and pressing the button.
                if (t.ssh.is_some() && self.stand_in() != Some(c))
                    || (t.ssh.is_none()
                        && self.alternative_quota(c, huddlemux_core::time::now()) == Some(false))
                {
                    return Task::none();
                }
                if t.due.is_some() && t.followups.saved_rows().is_empty() {
                    return self.relieve(c, None, input);
                }
                if t.docs
                    .last()
                    .and_then(|d| d.attempt.as_ref())
                    .is_some_and(|a| a.input == input)
                {
                    return self.continue_with(c);
                }
            }
            Msg::Transfer(id, act) => return self.transfer_act(id, act),
            Msg::Branch(act) => return self.branch_act(act),
            Msg::RemoveContext => {
                let t = self.tab();
                let id = t.id;
                let Some(carry) = t.carry.take() else {
                    return Task::none();
                };
                let (docs, title) = if t.continuation.is_some() {
                    (Vec::new(), t.title.clone())
                } else {
                    let docs = t.docs.drain(..carry.count.min(t.docs.len())).collect();
                    (docs, std::mem::replace(&mut t.title, "Yeni sohbet".into()))
                };
                let words = format!("{} alıntı çıkarıldı.", carry.count);
                t.laid_aside = Some(Quotes { carry, docs, title });
                t.reflow();
                return self.toast(Toast::new(words).action("Geri al", Msg::BringContext(id)));
            }
            Msg::BringContext(id) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
                    && let Some(old) = t.laid_aside.take()
                {
                    t.docs.splice(..0, old.docs);
                    (t.carry, t.title) = (Some(old.carry), old.title);
                    t.reflow()
                }
            }
            Msg::New(c) => {
                let here = self.home_of(&self.current().chat.cwd);
                let here = Some(here).filter(|dir| !dir.as_os_str().is_empty());
                let dir = self.prefs.scope.as_deref().or(here);
                let dir = dir.unwrap_or(&self.prefs.dir).to_owned();
                let chat = self.fresh_chat(c, dir);
                return self.new_tab(chat, "Yeni sohbet".into());
            }
            Msg::Open(i) => {
                let Some(row) = self.library.rows.get(i) else {
                    return Task::none();
                };
                if let Some(t) = self.tabs.iter().find(|t| t.matches(&row.chat)) {
                    return self.update(Msg::Focus(t.id));
                }
                let (chat, title) = (row.chat.clone(), row.title.clone());
                if let Some(shown) = self.shown_alone(i) {
                    return shown;
                }
                let task = self.new_tab(chat, title);
                return Task::batch([task, self.load(true), self.ask_for_left()]);
            }
            Msg::ReviewRequests(id) => return self.review_requests(id),
            Msg::ReturnToDraft(id) => {
                if self.current().id == id {
                    self.tab().reply.reviewing = false;
                    self.tab().follow_card(false);
                    return focus();
                }
            }
            Msg::Focus(id) => {
                self.ssh.stay();
                let greet = self.welcome_yields();
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.active = i;
                    let activated = self.activate();
                    let woke = self.ssh_wake_tab(id);
                    return Task::batch([greet, activated, woke]);
                }
            }
            Msg::Close(id) => {
                let id = if id == 0 { self.current().id } else { id };
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.closes_log(i);
                    self.parts_with(i);
                    let _ = self.take_out(i);
                    return self.activate();
                }
            }
            // The field keeps the keyboard; Tab walks through what it found.
            Msg::NextFocus(back) if self.palette_open() => {
                return self.palette_event(Move::Step(!back));
            }
            // Only a visible composer can accept a "/" or "@" suggestion.
            Msg::NextFocus(false)
                if !self.settings_open()
                    && !self.sheet()
                    && self.menu.is_none()
                    && self.chosen().is_some() =>
            {
                return self.update(Msg::Send);
            }
            Msg::NextFocus(back) => {
                let step = if back {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                };
                return if self.settings_open()
                    || self.extra.card.is_some()
                    || self.popup.is_some()
                    || self.projects
                {
                    step.chain(crate::fade::show_focus())
                } else {
                    step
                };
            }
            Msg::Cycle(back) => {
                let space = self.current().ssh.as_ref().map(|s| &s.space);
                let count = self.tabs.len();
                self.active = (1..=count)
                    .map(|i| (self.active + if back { count - i } else { i }) % count)
                    .find(|&i| self.tabs[i].ssh.as_ref().map(|s| &s.space) == space)
                    .unwrap_or(self.active);
                return self.activate();
            }
            Msg::Escape if self.bar_shuts() => return focus(),
            Msg::Escape if self.sketches() => return self.sketch_leaves(),
            Msg::Escape if self.welcome_front() => return self.welcome_escape(self.mild),
            Msg::Escape => {
                if self.labels.take().is_some() || self.rounds.take().is_some() {
                    return focus();
                }
                if let Some(left) = self.timed_escape() {
                    return left;
                }
                if self.extra.card.take().is_some()
                    || self.naming.take().is_some()
                    || self.picked.clear()
                {
                    return focus();
                }
                if self.settings_open() {
                    // First it says no to what the page asks.
                    if self.unask() || self.mild {
                        return Task::none();
                    }
                    return self.update(Msg::SettingsDone);
                }
                if self.palette_open() {
                    return self.palette_event(Move::Leave);
                }
                if self.popup.is_some() {
                    self.close_popup();
                    return focus();
                }
                if self.tab().full_code.take().is_some() || std::mem::take(&mut self.projects) {
                    return focus();
                }
                if self.tab().viewer.take().is_some() {
                    return focus();
                }
                if let Some(task) = self.leave_note() {
                    return task;
                }
                if self.preview_shuts() {
                    return focus();
                }
                if self.saved.open.is_some() {
                    return self.shelf_act(crate::shelf::Act::Leave);
                }
                if self.apart.setup.take().is_some() || self.leave_onward() {
                    return focus();
                }
                if self.apart.leaving.take().is_some() || self.leaves_return() {
                    return focus();
                }
                if self.tab().leaves_chore() {
                    return focus();
                }
                if !self.aide_rests() && self.tab().aides.open.take().is_some() {
                    return focus();
                }
                let t = self.tab();
                if t.leave_transfer() || t.side.take().is_some() {
                    return focus();
                }
                if t.restore.take().is_some() || t.lines.take().is_some() {
                    return focus();
                }
                if self.menu.take().is_some() || self.tidy_leaves() {
                    return focus();
                }
                if self.asks_full() {
                    return self.mode_act(modes::Act::Full(false));
                }
                if std::mem::take(&mut self.panel.list) {
                    return focus();
                }
                if self.panel_whole() {
                    let back = self.panel_act(crate::panel::Act::Whole);
                    return Task::batch([back, focus()]);
                }
                // What the chat waits for is not in view here.
                if self.page == Page::Git {
                    return self.leave_git();
                }
                if self.leave_find() {
                    return focus();
                }
                if self.current().followups.editing.is_some() {
                    let _ = self.queue_action(crate::follow::Action::Leave);
                    return focus();
                }
                if self.picker().is_some() {
                    self.hushed = true;
                    return focus();
                }
                if self.clear_view() {
                    return focus();
                }
                if let Some(task) = self.leave_card() {
                    return task;
                }
                let t = self.current();
                if let Some((k, _)) = &t.approval {
                    return match self.mild {
                        true => Task::none(),
                        false => self.update(Msg::Decide(t.id, *k, false)),
                    };
                }
                if self.page != Page::Chat {
                    return match self.mild {
                        true => Task::none(),
                        false => self.activate(),
                    };
                } else if self.tasks {
                    self.tasks = false
                } else if self.right && (!self.docked() || self.panel_tab().wide()) {
                    self.step_back();
                } else if self.width < 990. {
                    self.left = false
                }
                return focus();
            }
            Msg::SettingsDone if self.settings_open() => {
                self.extra.sought.leave();
                self.unask();
                self.ssh.abort();
                self.page = self.return_page;
                self.settings_index = false;
                return focus();
            }
            Msg::Tick => {
                if self.remote.hosted()
                    && let Some(h) = self.remote.live.hub.clone()
                {
                    let answered = h.consume(self);
                    self.share_asked();
                    if answered.units() > 0 {
                        return answered;
                    }
                }
                if self.remote.host.is_some() && !self.remote.hosted() {
                    return self.share_over();
                }
                if self.list.active > 0 && !self.polling {
                    self.polling = true;
                    let work = self.work.clone();
                    return blocking(
                        move || work.lock().expect("supervisor").refresh(),
                        Msg::Updated,
                    );
                }
            }
            // The page keeps the size that the window gets back.
            Msg::Size(_) if self.is_mini() => {}
            Msg::Size(size) => {
                self.bar_shuts();
                let size = iced::Size::new(size.width, size.height - self.bar_height());
                if (self.width < 990.) != (size.width < 990.) {
                    self.left = size.width >= 990. && self.wide_left;
                }
                let same = (self.width, self.height) == (size.width, size.height);
                let docked = self.docked();
                self.width = size.width;
                self.height = size.height;
                match self.docked() {
                    true if !docked => self.stand(),
                    false if docked => self.right = false,
                    _ => {}
                }
                // A menu stands where its button was when it opened.
                if !same {
                    self.menu = None;
                    if matches!(self.popup, Some(Popup::Message(_))) {
                        self.close_popup()
                    }
                }
                return self.bar_looks();
            }
            Msg::Drag(side) => self.drag = Some(side),
            Msg::Move(p) => match self.drag {
                Some(Drag::Left) => self.prefs.left = p.x.clamp(216., self.list_most()),
                Some(Drag::Right) => self.draw_panel(p.x),
                Some(Drag::Git) => self.draw_list(p.x),
                Some(Drag::Bottom) => {
                    let y = p.y - self.bar_height();
                    self.prefs.bottom = (self.height - y).clamp(146., self.height * 0.6)
                }
                _ => {}
            },
            Msg::Release => {
                if self.drag.take().is_some() {
                    return self.save();
                }
            }
            Msg::Indexed(n, r) if n == self.epoch => {
                self.scanning = false;
                let again = self.scan_pending.take().map(|full| self.scan(full));
                match r {
                    Ok(lib) => {
                        let lively = lib.lively.clone();
                        self.renew_library(lib);
                        self.settle_levels();
                        let heard = self.hear_logs(lively);
                        let known = self.library.accounts.clone();
                        let known = known.map(|known| self.accounts_read((*known).clone()));
                        let mut updates = vec![heard, self.look_for_homes(), self.ask_quotas()];
                        updates.extend(known);
                        updates.extend(again);
                        for t in &mut self.tabs {
                            if !std::mem::take(&mut t.reload_after_share)
                                || t.busy
                                || t.worker.is_some()
                            {
                                continue;
                            }
                            if t.chat.connection.profile().is_some() {
                                t.notice="Uzak paylaşım sona erdi. Güncel geçmişi asistandan yükleyebilirsin.".into();
                                continue;
                            }
                            if let Some(row) = self.library.rows.iter().find(|r| {
                                r.chat.id == t.chat.id
                                    && r.chat.cwd == t.chat.cwd
                                    && r.chat.connection == t.chat.connection
                            }) {
                                t.chat.source = row.chat.source.clone();
                                updates.push(Self::load_history(t, true))
                            }
                        }
                        return Task::batch(updates);
                    }
                    Err(e) => {
                        if let Some(retry) = again {
                            return retry;
                        }
                        let again = Toast::error(e).action("Yeniden dene", Msg::Refresh);
                        return self.toast(again);
                    }
                }
            }
            Msg::Refresh => return self.scan(false),
            Msg::Palette(event) => return self.palette_event(event),
            Msg::Scope(all) => {
                self.all = all;
                self.filter();
                if self.page == Page::Usage {
                    return self.totals();
                }
            }
            Msg::ArchiveScroll(y) => self.archive_offset = y,
            Msg::Minute => {
                self.arrange();
                return Task::batch([
                    self.timed_look(),
                    self.remind_look(),
                    self.look_from_afar(),
                    self.storage_remind(),
                    self.eyes_open(),
                    self.alike_minute(),
                    self.update_look(),
                ]);
            }
            Msg::Act(act) => return self.act(act),
            Msg::Alerted(chat) => return self.come_to(chat),
            Msg::Noted(click) => return self.note_used(click),
            Msg::SampleNote => self.sample_note(),
            Msg::Say(toast) => return self.toast(toast),
            Msg::Seen => self.dismiss_toast(),
            Msg::ToastFocus(held) => self.focus_toast(held),
            Msg::ToastAction => return self.toast_action(),
            Msg::NextToast => self.next_toast(),
            Msg::HoldToast(held) => self.hold_toast(held),
            Msg::ToastTime => self.expire_toast(Instant::now()),
            Msg::Only(dir) => return self.only(dir),
            Msg::Calm(on) => self.calm = on,
            Msg::Held(keys) => {
                self.picked.held(keys);
                return self.numbers.hold(keys == keyboard::Modifiers::COMMAND);
            }
            Msg::Numbers(press) => self.numbers.show(press),
            Msg::Nth(n) => {
                if self.current().ssh.is_some() {
                    let open = self.far_nth(n);
                    return open.map_or_else(Task::none, |msg| self.apply(msg));
                }
                let mut chats = self.rows.iter().filter(|r| r.chat());
                return match chats.nth(n) {
                    Some(&ArchiveRow::Open(id, _)) => self.apply(Msg::Focus(id)),
                    Some(&ArchiveRow::Session(i)) => self.apply(Msg::Open(i)),
                    _ => Task::none(),
                };
            }
            Msg::MenuEnter if self.menu.is_some() => return self.update(Msg::Send),
            Msg::Navigate(down) => return self.navigate(down),
            Msg::Recall(_) | Msg::Edit(_) | Msg::Send
                if self.request_hides_composer()
                    && self.current().front().is_some_and(|r| r.ask.permission()) =>
            {
                return Task::none();
            }
            Msg::Edit(a) => {
                if let Some(task) = self.edit_answers(&a) {
                    return task;
                }
                self.cursor = None;
                let edited = a.is_edit();
                self.hushed &= !edited;
                if edited {
                    self.tab().next_leaves()
                }
                self.tab().draft.perform(a);
                return self.follow_mention(edited);
            }
            Msg::Mention(path) => return self.mention_file(&path),
            Msg::Files(dir, found) => self.files_read(dir, found),
            Msg::Dropped(paths) => return self.dropped(paths),
            Msg::Arrive(errand) => return self.called(errand),
            Msg::Shell(event) => return self.shell_event(event),
            Msg::Attach(own) => return self.attach(own),
            Msg::Over(i) => self.cursor = Some(i),
            Msg::Recall(up) => return self.recall(up),
            Msg::TypeOn(text) => return self.type_on(&text),
            Msg::Projects if self.ssh_link().is_some() => {
                let anchor = match self.left_width() > 0. {
                    true => crate::ssh::places::Anchor::List,
                    false => crate::ssh::places::Anchor::Head,
                };
                return self.open_places(anchor);
            }
            Msg::Projects => {
                self.menu = None;
                self.projects = !self.projects;
            }
            Msg::FullCode(item) => return self.open_block(item),
            Msg::LimitInput(q) => {
                if self.menu == Some(Menu::CustomLimit)
                    && q.len() <= 3
                    && q.chars().all(|c| c.is_ascii_digit())
                {
                    self.tab().limit_input = q;
                }
            }
            Msg::AgentLimit(limit) => {
                if self.can_limit_agents() {
                    self.tab().agent_limit = limit;
                }
                self.menu = None;
                self.cursor = None;
                return focus();
            }
            Msg::AgentsBy(by) => {
                self.lend(by);
                self.menu = None;
                self.cursor = None;
                return focus();
            }
            Msg::QueryModel(q) => {
                self.cursor = None;
                self.tab().model_query = q;
            }
            Msg::Picture(act) => return self.picture_act(act),
            Msg::Retry(tab, id) if tab == self.current().id => {
                if let Some((input, message)) = self.current().retry(id) {
                    return self.dispatch(Command::Send(message), Some(input));
                }
            }
            Msg::Write(words) => return self.add_to_message(&words),
            Msg::EditAgain(id) => {
                if let Some(doc) = self.current().docs.iter().find(|d| d.input == Some(id)) {
                    let (raw, pictures) = (doc.raw.clone(), crate::pictures::again(&doc.pictures));
                    let t = self.tab();
                    if t.draft.text().is_empty() && !t.laden() {
                        t.take_back(&raw);
                        t.pictures = pictures;
                        // The old words do not go out by themselves any more, and nobody
                        // has to bring them back.
                        let last = t.docs.last().and_then(|d| d.attempt.as_ref());
                        if !t.busy && last.is_some_and(|a| a.input == id) {
                            t.due = None;
                            if let Some(far) = &mut t.ssh {
                                (far.starting, far.unsure) = (false, false)
                            }
                        }
                        return focus();
                    }
                    self.tab().notice = "Taslağın korundu. Önceki metin panoya kopyalandı.".into();
                    return iced::clipboard::write(raw);
                }
            }
            Msg::AgentList(id) => {
                if let Some(a) = self
                    .tab()
                    .docs
                    .iter_mut()
                    .rev()
                    .filter_map(|d| d.attempt.as_mut())
                    .find(|a| (id == 0 || a.id == id) && !a.agents.is_empty())
                {
                    a.roster_open = !a.roster_open;
                    a.selected = None;
                    // Asked for from outside the turn, which may be folded.
                    if id == 0 && a.roster_open {
                        a.expanded = Some(true)
                    }
                } else {
                    self.tab().notice = "Bu sohbette asistanın bildirdiği alt ajan yok.".into()
                }
            }
            Msg::AgentChoice(id, n) => {
                if let Some(a) = self.tab().turn(id) {
                    a.selected = n
                }
            }
            Msg::Step(id, key) => {
                let detail = self.prefs.detail;
                if let Some(s) = self.tab().turn(id).and_then(|a| a.find(&key)) {
                    s.open = Some(!s.shown(detail))
                }
            }
            Msg::Thought(key, n) => {
                if let Some(d) = self.tab().docs.iter_mut().find(|d| d.key == key) {
                    d.turn_thought(n)
                }
            }
            Msg::DiffLines(id, step, path, count) => {
                if let Some(s) = self.tab().turn(id).and_then(|a| a.find(&step)) {
                    if count == 0 {
                        s.diff_lines.remove(&path);
                    } else {
                        s.diff_lines.insert(path, count);
                    }
                }
            }
            Msg::WholeStep(id, key) => {
                if let Some(s) = self.tab().turn(id).and_then(|a| a.find(&key)) {
                    s.open = Some(true)
                }
            }
            Msg::Group(id, key) => {
                if let Some(s) = self.tab().turn(id).and_then(|a| a.find(&key)) {
                    s.whole = !s.whole
                }
            }
            Msg::Expand(id, value) => {
                if let Some(a) = self.tab().turn(id) {
                    a.expanded = Some(value)
                }
            }
            Msg::Details(id) => {
                if let Some(a) = self.tab().turn(id) {
                    a.details = !a.details
                }
            }
            Msg::WholePlan(id) => {
                if let Some(a) = self.tab().turn(id) {
                    a.whole_plan = !a.whole_plan
                }
            }
            Msg::Unfold(i) => {
                let t = self.tab();
                match t.docs.get_mut(i) {
                    Some(d) if d.user => d.open = !d.open,
                    Some(_) => t.turn_over(i),
                    None => {}
                }
            }
            Msg::Preferences(tab) => {
                if !self.settings_open() {
                    self.return_page = self.page;
                }
                self.settings_index = false;
                self.rekey = None;
                self.extra.sought.leave();
                self.preferences = tab;
                self.menu = None;
                self.page = Page::Settings;
                if self.width < 990. {
                    self.left = false;
                }
                if tab == SettingsTab::Copies {
                    return self.all_copies(crate::apart::all::Ask::Read);
                }
                if tab == SettingsTab::General {
                    return self.shells_look();
                }
                if tab == SettingsTab::Persona {
                    return self.persona_look();
                }
                if tab == SettingsTab::Storage {
                    return self.storage_look();
                }
                if tab == SettingsTab::Sync {
                    return self.alike_look();
                }
                if tab == SettingsTab::Tools {
                    self.prime_tools();
                    return self.find_tools(crate::preferences::Finds::Read);
                }
            }
            Msg::Set(what) => {
                // It may come from a menu of the message box.
                let back = self.menu.take().map(|_| focus());
                return Task::batch(back.into_iter().chain([self.set(what)]));
            }
            Msg::Setting(goal) => return self.show_setting(goal),
            Msg::Keys(change) => return self.rekey(change),
            Msg::Alone(act) => return self.alone_event(act),
            Msg::Defaults(tab) => return self.defaults(tab),
            Msg::Send => {
                if self.page != Page::Chat || self.popup.is_some() || self.projects || self.sheet()
                {
                    return Task::none();
                }
                let t = self.current();
                let reads = t.along.reads();
                if t.loading || t.approval.is_some() || reads || self.waits_for_files(&Msg::Send) {
                    return Task::none();
                }
                if let Some(action) = self.chosen() {
                    self.cursor = None;
                    self.menu = None;
                    return self.update(action);
                }
                if self.menu.is_some() || self.mention_holds() {
                    return Task::none();
                }
                let t = self.current();
                let text = t.draft.text();
                let line = huddlemux_core::actions::submitted(&text);
                if line.is_empty() && !t.laden() {
                    return self.answer_card();
                }
                match self.judge(line) {
                    Line::Ours => return self.slash_typed(line),
                    Line::Unknown => {
                        self.tab().error = unknown(line);
                        return Task::none();
                    }
                    Line::Message => {}
                }
                if let Some((key, _)) = self.boxed() {
                    let taken = self.permit_act(key, crate::permit::Act::Box);
                    let sent = self.permit_act(key, crate::permit::Act::Go);
                    return Task::batch([taken, sent]);
                }
                if let Some(why) = self.no_pictures().filter(|_| !t.pictures.is_empty()) {
                    self.tab().error = why;
                    return Task::none();
                }
                if t.runs_there() {
                    if self.suite_check_secrets(crate::suite::SendRoute::Hold) {
                        return Task::none();
                    }
                    return self.hold();
                }
                if t.busy {
                    return self.queue_action(self.during());
                }
                // The line over the words says how much is too much.
                if t.written().text.len() > crate::composer::MOST {
                    return Task::none();
                }
                if self.asks_first() || self.suite_check_secrets(crate::suite::SendRoute::Send) {
                    return Task::none();
                }
                if let Some(task) = self.copy_first() {
                    return task;
                }
                self.maybe_suggest_rule(&text);
                return self.send_written();
            }
            Msg::Start(cmd) => return self.start(cmd),
            Msg::Touched(act) => return self.touched_act(act),
            Msg::Cancel if self.current().makes() => self.tab().stop_copy(),
            Msg::Cancel => {
                let t = self.tab();
                if let Some(worker) = t.worker.as_ref().filter(|_| t.busy) {
                    worker.cancel();
                    t.cancelled = true;
                    t.pending.clear();
                    t.notice = STOPPING.into()
                }
            }
            Msg::Wire(w) => {
                let id = w.id;
                let front = self.current().id == id && self.page == Page::Chat;
                #[cfg(feature = "visual-test")]
                if matches!(w.value, Output::Delta(_)) && id == self.current().id {
                    self.visual.deltas.push(w.arrived)
                }
                if matches!(w.value, Output::Speaks) {
                    let catalog = self.library.catalog.clone();
                    let tab = self.tabs.iter_mut().find(|t| t.id == id);
                    let begun = tab.is_some_and(|t| t.listen(&catalog) && t.follow);
                    self.filter();
                    return if begun && front {
                        bottom()
                    } else {
                        Task::none()
                    };
                }
                let done = matches!(&w.value, Output::Done(..));
                let scroll = matches!(
                    &w.value,
                    Output::Delta(_) | Output::Notice(Event::History(..))
                );
                if let Some(t) = self.tabs.iter_mut().find(|t| {
                    t.id == id
                        && (t.turn == w.turn && t.busy
                            || matches!(
                                &w.value,
                                Output::Notice(
                                    Event::Agents(_)
                                        | Event::Chores(_)
                                        | Event::Next(_)
                                        | Event::Notice(_)
                                        | Event::Servers(_)
                                ) | Output::Touched(_)
                            ))
                }) {
                    if let Output::Done(chat, _) = &w.value
                        && (chat.cwd != t.chat.cwd || chat.connection != t.chat.connection)
                    {
                        return Task::none();
                    }
                    let approval = matches!(w.value, Output::Ask(_));
                    let named = matches!(w.value, Output::Notice(Event::Session(_)));
                    t.receive(w);
                    if named {
                        // The list may have found the log before the chat had its name.
                        self.filter();
                        return Task::none();
                    }
                    if approval && front && t.waiting() {
                        return Task::none();
                    }
                    if done
                        && t.docs
                            .last()
                            .and_then(|d| d.attempt.as_ref())
                            .and_then(|a| a.failure.as_ref())
                            .is_some_and(|f| f.kind == huddlemux_core::failure::Kind::Missing)
                    {
                        if t.draft.text().is_empty()
                            && t.along.is_empty()
                            && let Some(d) = t.docs.iter().rev().find(|d| d.user)
                        {
                            let (raw, pictures) = (d.raw.clone(), d.pictures.clone());
                            if t.pictures.is_empty() {
                                t.pictures = pictures
                            }
                            t.take_back(&raw)
                        }
                        return self.scan_programs(true);
                    }
                    if front && t.follow && self.focused {
                        t.unread = false;
                    }
                    if done {
                        self.filter();
                        let after = Task::batch([
                            self.git_after(id),
                            self.reader_glance(),
                            self.forget_model(id),
                            self.copy_after(id),
                            self.follow_again(id),
                        ]);
                        if self.page == Page::Usage && self.current().ssh.is_none() {
                            return Task::batch([after, self.totals()]);
                        }
                        return after;
                    }
                    if scroll && t.follow && self.current().id == id {
                        return bottom();
                    }
                }
            }
            Msg::Permit(key, act) => return self.permit_act(key, act),
            Msg::History => return self.load(false),
            Msg::Earlier(id, serial, r) => return self.earlier_came(id, serial, r),
            Msg::Goal(id, serial, r) => self.goal_came(id, serial, r),
            Msg::Loaded(id, seq, r) => {
                self.leave_menu(id);
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.history_gen == seq)
                {
                    t.loading = false;
                    match r {
                        Err(e) => t.error = e,
                        Ok(page) => {
                            if t.worker.is_none() {
                                let detail = t.chat.thinking;
                                t.chat = page.chat;
                                t.chat.thinking = detail;
                                t.state = Snapshot::read(&huddlemux_core::hud::Hud::new(
                                    &t.chat,
                                    &self.library.catalog,
                                ));
                            }
                            if let Some(source) = page.log.filter(|_| !t.busy) {
                                t.follows(source)
                            }
                            t.end = page.end;
                            let docs = page.docs.take();
                            let none = docs.is_empty();
                            t.put_before(docs);
                            if page.homeless && t.error.is_empty() {
                                t.notice = format!(
                                    "Bu sohbetin klasörü artık yok: {}. Geçmişi okuyabilirsin. Devam etmek için klasörü geri koy.",
                                    crate::platform::tilde(&t.chat.cwd)
                                )
                            }
                            // This part of the file held nothing to show.
                            if none && t.end.is_some() {
                                return Self::load_history(t, false);
                            }
                            if t.docs.is_empty() && !t.runs_there() && !page.homeless {
                                t.notice = "Bu bölümde mesaj yok.".into()
                            }
                            let looks = t.read_pictures();
                            let looks = Task::batch([looks, self.finds_turns(id)]);
                            let here = self.current();
                            if here.follow && here.id == id {
                                return Task::batch([looks, bottom()]);
                            }
                            return looks;
                        }
                    }
                }
            }
            Msg::Measure(id, count, i, h) => {
                let t = self.tabs.iter_mut();
                let Some(t) = t.into_iter().find(|t| t.id == id && t.docs.len() == count) else {
                    return Task::none();
                };
                let words = t.seek_words(i);
                if let Some(d) = t.docs.get_mut(i)
                    && (d.height - h).abs() > 0.5
                {
                    let delta = h - d.height;
                    let first = t.heights.first(t.scroll, t.viewport);
                    d.height = h;
                    if d.tucked {
                        // Measured before it was folded away.
                        return Task::none();
                    }
                    t.heights.adjust(i, delta);
                    // The list holds the first message in view (steady.rs),
                    // so what changes from there on changes the way to the end.
                    if !t.follow && i >= first {
                        t.scroll = (t.scroll + delta).max(0.)
                    }
                    // A list that needs no scrolling never says that its end
                    // is in view.
                    if t.fits() {
                        t.follow = true;
                        t.scroll = 0.
                    }
                }
                return words;
            }
            Msg::Placed(id, key, placed) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    t.words_placed(key, placed)
                }
            }
            Msg::Wheel(up) => {
                let t = self.tab();
                t.lifted = (up && !t.fits()).then(Instant::now);
                t.follow &= t.lifted.is_none()
            }
            Msg::Scrolled(y, remaining) => {
                let t = self.tab();
                t.scroll = remaining;
                // The way up is covered in small parts, and the first ones are still at the end.
                let lifts = t.lifted.is_some_and(|at| at.elapsed() < LIFTS);
                t.follow = remaining <= NEAR_END && !(lifts && remaining > 0.);
                if y < AHEAD && remaining > 50. && !t.reads_older() && !t.busy && t.has_older() {
                    return self.load(false);
                }
            }
            Msg::Latest => {
                self.tab().unread = false;
                self.tab().scroll = 0.;
                self.tab().follow = true;
                return bottom();
            }
            Msg::Find(ask) => return self.find(ask),
            Msg::Menu(m) => {
                self.cursor = None;
                self.show_chat();
                self.mention = None;
                self.menu = if self.menu == Some(m) { None } else { Some(m) };
                if self.menu == Some(Menu::CustomLimit) {
                    self.tab().limit_input.clear();
                    return crate::layer::take("custom-agent-limit");
                }
                if matches!(self.menu, Some(Menu::Model | Menu::Effort)) {
                    self.refresh_catalog();
                }
                // Only an explicit request for effort can start a cold provider.
                let t = self.current();
                if self.menu == Some(Menu::Effort)
                    && t.chat.connection.profile().is_some()
                    && !t.options_ready
                    && t.options.effort.items.is_empty()
                    && !t.occupied()
                    && !t.makes()
                    && t.error.is_empty()
                    && if t.ssh.is_some() {
                        self.ssh_writable()
                    } else {
                        !t.chat.cwd.as_os_str().is_empty()
                    }
                {
                    let task =
                        self.start(Command::Open(t.chat.remote.is_some() && t.docs.is_empty()));
                    self.menu = Some(Menu::Effort);
                    return task;
                }
                if self.menu == Some(Menu::Place) {
                    return Task::batch([focus(), self.read_start()]);
                }
                if matches!(m, Menu::Model | Menu::Providers) && self.menu.is_some() {
                    self.tab().model_query.clear();
                    return crate::layer::take("model-search");
                }
                return focus();
            }
            Msg::Mode(act) => return self.mode_act(act),
            Msg::Proposal(act) => return self.proposal_act(act),
            Msg::Export(act) => return self.export_act(act),
            Msg::Pick(k, v) => {
                if k == "model"
                    && self
                        .current()
                        .docs
                        .iter()
                        .rev()
                        .filter_map(|d| d.attempt.as_ref())
                        .any(|a| {
                            a.model == v
                                && a.failure
                                    .as_ref()
                                    .is_some_and(|f| f.kind == huddlemux_core::failure::Kind::Model)
                        })
                {
                    return Task::none();
                }
                // One turns ultracode on and picks the level in the same menu.
                let switch =
                    |r: &Choice| r.switch && matches!(&r.msg, Msg::Pick(_, to) if *to == v);
                let stays = self.menu == Some(Menu::Effort)
                    && self.picker().is_some_and(|rows| rows.iter().any(switch));
                if !stays {
                    self.menu = None
                }
                if k == "thinking" {
                    // "on" and "off" are for this assistant, a level is for all of them.
                    let provider = self.current().chat.connection.provider();
                    let word = crate::seek::plain(&v);
                    let what = match word.as_str() {
                        "off" | "kapali" | "gizle" | "hide" => Set::Thoughts(provider, false),
                        "on" | "acik" | "goster" | "show" => {
                            Set::Several(vec![Set::Summary(true), Set::Thoughts(provider, true)])
                        }
                        "low" | "quiet" | "sade" | "dusuk" => {
                            Depth::named(Detail::Low).set(&self.prefs)
                        }
                        "medium" | "summary" | "ozet" | "orta" => {
                            Depth::named(Detail::Medium).set(&self.prefs)
                        }
                        "high" | "detailed" | "ayrintili" | "yuksek" => {
                            Depth::named(Detail::High).set(&self.prefs)
                        }
                        "full" | "all" | "tam" | "hepsi" => {
                            Depth::named(Detail::Full).set(&self.prefs)
                        }
                        _ => match Detail::parse(&v) {
                            Ok(level) => Depth::named(level).set(&self.prefs),
                            Err(e) => {
                                self.tab().error = e;
                                return focus();
                            }
                        },
                    };
                    return Task::batch([focus(), self.set(what)]);
                }
                return self.pick(k, v);
            }
            Msg::Aside(act) => return self.detail_act(act),
            Msg::ContextSize(id, act) => return self.size_act(id, act),
            Msg::Ledger(act) => return self.ledger_act(act),
            Msg::Above(act) => return self.above_act(act),
            Msg::Chore(act) => return self.chore_act(act),
            Msg::Mcp(act) => return self.servers_act(act),
            Msg::Server(act) => return self.server_act(act),
            Msg::Panel(act) => return self.panel_act(act),
            Msg::Reader(act) => return self.reader_act(act),
            Msg::Desk(act) => return self.desk(act),
            Msg::ToggleLeft if self.list_yields() => self.panel.list = !self.panel.list,
            Msg::ToggleLeft => {
                self.left = !self.left;
                if self.width >= 990. {
                    self.wide_left = self.left;
                } else if self.left {
                    self.right = false;
                }
            }
            Msg::ToggleRight => {
                let tab = self.panel_tab();
                return self.panel_act(crate::panel::Act::Toggle(tab));
            }
            Msg::Tasks => return self.toggle_tasks(),
            Msg::Big => self.big = !self.big,
            Msg::ActionText(s) => self.work_input = s,
            Msg::RunAction(cmd) => {
                let line = format!("{} {}", cmd, self.work_input);
                return self.work(line);
            }
            Msg::Work(line) => return self.work(line),
            Msg::Worked(id, Of::Here(dir), res) if !git::asks(&res) => {
                return self.git_answered(id, dir, res);
            }
            Msg::Worked(id, Of::Far, Err(why)) if self.far_left(id) => {
                return self.far_missed(id, why);
            }
            Msg::Worked(id, Of::Far, Err(why)) if self.far_lacks(id, &why) => {
                return self.far_lost(id);
            }
            Msg::Worked(id, Of::Far, Err(why))
                if why != huddlemux_core::git::status::NONE && self.far_copes(id) =>
            {
                return self.far_failed(why);
            }
            Msg::Worked(id, of, res) => {
                let git = of != Of::Chat;
                let active = self.current().id == id;
                let there = active && self.git_seen();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    if git {
                        t.git_error.clear()
                    }
                    match res {
                        Err(e) if git => {
                            let here = t.ssh.as_ref().filter(|s| s.asked_on_git());
                            // Whoever has left the page still wants to know what became of
                            // a change, but not of a look.
                            let told = here.is_some_and(|s| !there && !s.only_looks());
                            let left = here.is_some();
                            let place = if told { &mut t.error } else { &mut t.git_error };
                            *place = e;
                            if active && !left && self.page == Page::Chat {
                                self.page = Page::Git
                            }
                        }
                        Err(e) => t.error = e,
                        Ok(v) => match *v {
                            ResultView::Confirm(a) => {
                                self.permission += 1;
                                let key = self.permission;
                                let known = self.agreed(&a.action) || self.side_sure(id, &a);
                                let t = self.tabs.iter_mut().find(|t| t.id == id);
                                if let Some(t) = t {
                                    t.about = of.about(t);
                                    t.approval = Some((key, a))
                                }
                                if known {
                                    return self.update(Msg::Decide(id, key, true));
                                }
                            }
                            ResultView::Notice(s) => {
                                t.notice = s;
                                t.outdate();
                                if active && self.git_seen() {
                                    return self.changes_look();
                                }
                            }
                            ResultView::Tasks(list) => {
                                if list.revision >= self.list.revision {
                                    if list.briefs.first().map(|b| b.id)
                                        > self.list.briefs.first().map(|b| b.id)
                                    {
                                        self.task_started()
                                    }
                                    self.list = list
                                };

                                if self.current().ssh.is_none() {
                                    self.tasks = true
                                }
                            }
                            ResultView::Git(git) => return self.far_answer(id, git),
                        },
                    }
                }
            }
            Msg::Updated(list) => {
                self.polling = false;
                if list.revision < self.list.revision {
                    return Task::none();
                }
                let changed = self.list.active > list.active;
                self.list = list;
                if changed {
                    return self.check_all();
                }
            }
            Msg::Decide(id, k, yes) => {
                let shared = self.work.clone();
                let field = self.desk_field();
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.approval.as_ref().is_some_and(|(key, _)| *key == k))
                    && let Some((_, a)) = t.approval.take()
                {
                    // Back to where the question came from.
                    let back = if self.tasks {
                        operation::focus(field)
                    } else {
                        focus()
                    };
                    if !yes {
                        return back;
                    }
                    let mut chat = t.chat.clone();
                    let place = t.about.take().or_else(|| t.git_dir());
                    if let crate::work::Action::Clear(copy) = a.action {
                        return Task::batch([self.clear_now(copy), back]);
                    }
                    self.agree(&a.action);
                    let git = matches!(
                        a.action,
                        crate::work::Action::Review(..)
                            | crate::work::Action::Opinion(_)
                            | crate::work::Action::Patch(_)
                    );
                    if let Some(dir) = place.filter(|_| git) {
                        chat.cwd = dir
                    }
                    let of = Of::here(git, &chat.cwd);
                    let tree = match &a.action {
                        crate::work::Action::Worktree(tree) => Some(tree.path().to_owned()),
                        _ => None,
                    };
                    let work = blocking(
                        move || {
                            shared
                                .lock()
                                .map_err(|_| "Görevler kilitli.")?
                                .execute(&chat, a.action)
                                .map(Box::new)
                        },
                        move |r| match (&tree, r) {
                            (Some(dir), Ok(_)) => crate::tasks::Act::Tree(dir.clone()).into(),
                            (_, r) => Msg::Worked(id, of.clone(), r),
                        },
                    );
                    return Task::batch([work, back]);
                }
            }
            Msg::Jump(scope, file, line, hunk) => {
                let shared = self.work.clone();
                let id = self.current().id;
                let dir = self.git_folder().unwrap_or_default();
                let of = Of::Here(dir.clone());
                return blocking(
                    move || {
                        shared
                            .lock()
                            .map_err(|_| "Git kilitli.")?
                            .jump(&dir, &scope, &file, line, hunk)
                            .map(Box::new)
                    },
                    move |r| Msg::Worked(id, of.clone(), r),
                );
            }
            Msg::Page(page) => {
                if !self.settings_open() {
                    self.return_page = self.page;
                }
                self.extra.sought.leave();
                self.unask();
                self.settings_index = false;
                self.page = page;
                if page == Page::Settings {
                    self.preferences = SettingsTab::General;
                }
                self.menu = None;
                if self.width < 990. {
                    self.left = false
                }
                match page {
                    Page::Remote if self.ssh.access == crate::ssh::Access::Ssh => {
                        return operation::focus("ssh-title");
                    }
                    Page::Remote
                        if self.ssh.access == crate::ssh::Access::Code && !self.remote.online =>
                    {
                        return operation::focus("remote-address");
                    }
                    Page::Usage => {
                        if self.current().ssh.is_some() {
                            return self.ask_for_page(false);
                        }
                        // A program that is not here gets no card.
                        let look = self.scan_programs(false);
                        return Task::batch([look, self.totals(), self.ask_for_page(false)]);
                    }
                    Page::Connections => {
                        let versions = self.versions_look();
                        if self.current().ssh.is_some() {
                            return versions;
                        }
                        return Task::batch([versions, self.scan_programs(true)]);
                    }
                    Page::Git => return self.git(crate::git::Call::Look),
                    Page::Chat => return self.activate(),
                    _ => {}
                }
            }
            Msg::Rescan(force) => return self.scan_programs(force),
            Msg::Repair => {
                return self.probe_all(crate::probes::Probe::Repair);
            }
            Msg::CheckAll => return self.ask_programs(),
            Msg::Probe(c, action) => return self.probe(c, action),
            Msg::ProbeDetail(c) => {
                self.diagnostics.detail = (self.diagnostics.detail != Some(c)).then_some(c);
                self.diagnostics.places = false
            }
            Msg::ProbePlaces => self.diagnostics.places ^= true,
            Msg::Variables => return blocking(crate::platform::open_variables, Msg::Saved),
            Msg::News(news) => return self.news(news),
            Msg::Tools(what) => return self.find_tools(what),
            Msg::ShowPath(c) => {
                let program = self.diagnostics.program(c, &self.current().chat.cwd);
                if let Some(dir) = program.and_then(|s| s.exe.parent()) {
                    let dir = dir.to_owned();
                    return blocking(move || crate::platform::reveal(dir), Msg::Saved);
                }
            }
            Msg::PickPath(c) => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_file()
                            .await
                            .map(|h| h.path().to_owned())
                    },
                    move |p| Msg::Selected(c, p),
                );
            }
            Msg::Checked(r) => {
                let sync =
                    matches!(r.ticket.action, crate::probes::Probe::Sync(_)) && r.status.is_ok();
                let news = self.accept_probe(r);
                self.meet_partner();
                if news && sync {
                    return self.scan(false);
                }
            }
            Msg::Selected(c, Some(path)) => {
                return self.probe(c, crate::probes::Probe::Choose(path));
            }
            Msg::Saved(Err(e)) => self.settings_error = e,
            Msg::Saved(Ok(())) => self.settings_error.clear(),
            Msg::Period(days) => {
                self.usage.day = None;
                self.usage.days = days;
                return self.totals();
            }
            Msg::UsageFilter(c) => {
                self.usage.filter = c;
                return self.totals();
            }
            Msg::UsageModel(name) => {
                self.usage.model = name;
                return self.totals();
            }
            Msg::UsageMore => self.usage.more ^= true,
            Msg::UsagePart(n) => self.usage.part = n.min(2),
            Msg::Cap(act) => return self.cap_act(act),
            Msg::Labels(act) => return self.labels_act(act),
            Msg::Rounds(act) => return self.rounds_act(act),
            Msg::Timed(act) => return self.timed_act(act),
            Msg::Extra(act) => return self.extra_act(act),
            Msg::Waiting(act) => return self.waiting_act(act),
            Msg::Pair(act) => return self.pair_act(act),
            Msg::Program(c) => {
                self.diagnostics.detail = Some(c);
                self.diagnostics.places = false;
                return self.update(Msg::Page(Page::Connections));
            }
            Msg::ReleaseIdle => {
                let count = self
                    .tabs
                    .iter_mut()
                    .map(|t| usize::from(t.release_idle_worker(Duration::ZERO)))
                    .sum::<usize>();
                let words = match count {
                    0 => "Kapatılabilecek boşta asistan yok.".to_string(),
                    1 => "Bir asistan kapatılıyor. Sohbet açık kalacak.".to_string(),
                    _ => format!("{count} asistan kapatılıyor. Sohbetler açık kalacak."),
                };
                return self.toast(Toast::new(words));
            }
            Msg::QuotaRefresh if self.current().ssh.is_some() => return self.measure(true),
            Msg::QuotaRefresh => {
                let ask = self.ask_for_page(true);
                return Task::batch([ask, self.totals()]);
            }
            // The page is drawn anew, because it tells how old the numbers are.
            Msg::QuotaTime => {
                return Task::batch([self.idle_sweep(), self.ask_for_page(false)]);
            }
            Msg::Quota(provider, answer) => {
                return self.quota_told((provider, Default::default()), answer);
            }
            Msg::UsageDay(day) => self.usage.day = Some(day),
            Msg::Totals(n, owner, r) if n == self.usage_epoch && owner == self.usage_owner() => {
                self.usage.loading = false;
                match r {
                    Ok(mut report) => {
                        if owner == "local" {
                            self.asked.fill(&mut report.cards);
                            for t in &self.tabs {
                                if t.ssh.is_none() && t.chat.native.is_none() {
                                    report.merge(&t.limits)
                                }
                            }
                        }
                        let t = self.current();
                        if t.limits_known
                            && t.ssh
                                .as_ref()
                                .is_some_and(|s| !s.terminal.is_empty() && !s.released)
                        {
                            let own = crate::accounts::owner(&t.chat);
                            report.cards.retain(|c| c.owner() != own);
                            report.cards.extend(t.limits.iter().cloned());
                        }
                        self.usage.report = report
                    }
                    Err(e) => self.usage.error = e,
                }
            }
            Msg::Copy(i) => {
                if i < self.current().docs.len() {
                    self.mark_copied(Copied::Message(self.current().id, i));
                    return iced::clipboard::write(self.shown_text(i));
                }
            }
            Msg::CopyText(text) => {
                let told = self.toast(Toast::new("Kopyalandı."));
                return Task::batch([told, iced::clipboard::write(text)]);
            }
            Msg::CodePage(i, j, n) => {
                if let Some(d) = self.tab().docs.get_mut(i) {
                    d.code_offset.insert(j, n);
                }
            }
            Msg::CopyCode(i, j) => {
                if let Some((_, code)) = self.current().docs.get(i).and_then(|d| d.code(j)) {
                    let code = code.to_owned();
                    self.mark_copied(Copied::Code(self.current().id, i, j));
                    return iced::clipboard::write(code);
                }
            }
            Msg::Editor(what) => return self.open(what),
            Msg::Terminal(act) => return self.terminal(act),
            Msg::Walk(act) => return self.walk(act),
            Msg::Renewed(act) => return self.renewed(act),
            Msg::Broken(act) => return self.broken(act),
            Msg::After(act) => return self.held_act(act),
            Msg::CopyLink(url) => {
                let path = crate::paths::is_one(&url);
                let words = if path {
                    "Yol kopyalandı."
                } else {
                    "Bağlantı kopyalandı."
                };
                let mut toast = Toast::new(words);
                if crate::platform::web_address(&url) {
                    toast = toast.action("Tarayıcıda aç", Msg::OpenLink(url.clone()))
                }
                let told = self.toast(toast);
                return Task::batch([told, iced::clipboard::write(url)]);
            }
            Msg::OpenLink(url) => {
                self.toast = None;
                if crate::platform::web_address(&url) {
                    return blocking(move || crate::platform::open_target(url.into()), Msg::Saved);
                }
            }
            Msg::Wrap => self.tab().wrap = !self.current().wrap,
            Msg::Select(i) => {
                // The whole turn switches, like its one set of actions.
                // update() builds the editors of the drawn messages only.
                let t = self.tab();
                if let Some(raw) = t.docs.get(i).map(|d| !d.raw_view) {
                    let run = t.run(i);
                    for d in &mut t.docs[run] {
                        d.raw_view = raw;
                        d.selection = None;
                    }
                }
            }
            Msg::SelectEdit(i, a) if !a.is_edit() => {
                if let Some(s) = self
                    .tab()
                    .docs
                    .get_mut(i)
                    .and_then(|d| d.selection.as_mut())
                {
                    s.perform(a)
                }
            }
            Msg::Slash(s) => {
                self.menu = None;
                if s.ends_with(' ') {
                    let mut draft = text_editor::Content::new();
                    draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                        Arc::new(s),
                    )));
                    self.tab().draft = draft;
                    return focus();
                }
                if self.current().draft.text().starts_with('/') {
                    self.tab().draft = text_editor::Content::new();
                }
                return self.slash(&s);
            }
            Msg::Dismiss => {
                self.tab().error.clear();
                self.tab().notice.clear()
            }
            Msg::Graphics(event) => return self.graphics_event(event),
            #[cfg(feature = "visual-test")]
            Msg::Visual(frame) => return crate::visual::process(self, frame),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Set;
    fn app() -> App {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = PathBuf::from("/proje");
        a
    }
    #[test]
    fn quit_hides_the_window_before_cleanup_finishes() {
        use iced::futures::StreamExt;
        use iced_runtime::{Action, task::into_stream, window::Action as Act};
        let mut a = app();
        let supervisor = a.work.clone();
        let held = supervisor.lock().unwrap();
        let mut stream = into_stream(a.update(Msg::Quit)).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let hidden = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                while let Some(action) = stream.next().await {
                    match action {
                        Action::Window(Act::GetLatest(to)) => {
                            let _ = to.send(Some(window::Id::unique()));
                        }
                        Action::Window(Act::SetMode(_, window::Mode::Hidden)) => return true,
                        Action::Output(Msg::Closed) => break,
                        _ => (),
                    }
                }
                false
            })
            .await
        });
        drop(held);
        assert_eq!(hidden.ok(), Some(true));
    }
    #[test]
    fn concurrent_archive_refreshes_coalesce_and_preserve_full_request() {
        let mut a = app();
        let _ = a.scan(false);
        let epoch = a.epoch;
        for i in 0..20 {
            let _ = a.scan(i == 7);
        }
        assert_eq!(a.epoch, epoch);
        assert_eq!(a.scan_pending, Some(true));
        let _ = a.update(Msg::Indexed(epoch, Err("offline".into())));
        assert!(a.scanning);
        assert_eq!(a.epoch, epoch + 1);
        assert_eq!(a.scan_pending, None);
        let _ = a.update(Msg::Indexed(epoch + 1, Err("offline".into())));
        assert!(!a.scanning);
    }
    #[test]
    fn only_long_idle_recoverable_workers_are_released() {
        let mut a = app();
        let t = a.tab();
        let delay = Duration::from_secs(60);
        t.worker = Some(Handle::idle().0);
        t.worker_idle_since = Instant::now().checked_sub(Duration::from_secs(61));
        assert!(!t.release_idle_worker(delay));
        t.worker.as_ref().unwrap().allow_resume();
        t.busy = true;
        assert!(!t.release_idle_worker(Duration::ZERO));
        t.busy = false;
        t.worker_idle_since = Some(Instant::now());
        assert!(!t.release_idle_worker(delay));
        t.worker_idle_since = Instant::now().checked_sub(Duration::from_secs(61));
        t.followups.queue.add("Sonra".into(), 1).unwrap();
        assert!(!t.release_idle_worker(Duration::ZERO));
        t.followups.queue.remove(1);
        t.worker.as_ref().unwrap().attend();
        assert!(!t.release_idle_worker(Duration::ZERO));
    }

    #[test]
    fn memory_saver_and_release_now_keep_the_draft_and_the_chat() {
        for (minutes, manual, released) in [
            (0, false, false),
            (0, true, true),
            (1, false, true),
            (5, false, false),
            (10, true, true),
        ] {
            let mut a = app();
            a.prefs.idle_minutes = minutes;
            let t = a.tab();
            t.worker = Some(Handle::idle().0);
            t.worker.as_ref().unwrap().allow_resume();
            t.worker_idle_since = Instant::now().checked_sub(Duration::from_secs(95));
            t.chat.id = Some("s1".into());
            t.state.stats.tokens.total = 421;
            t.state.context = Some(175);
            t.state.capacity = Some(4096);
            t.draft = text_editor::Content::with_text("Kaybolmasın");
            let _ = a.update(if manual {
                Msg::ReleaseIdle
            } else {
                Msg::QuotaTime
            });
            let t = a.current();
            assert_eq!(t.worker.is_none(), released);
            assert_eq!(t.chat.id.as_deref(), Some("s1"));
            assert_eq!(t.draft.text().trim_end(), "Kaybolmasın");
            if released {
                let hud = huddlemux_core::hud::Hud::new(&t.chat, &a.library.catalog);
                assert_eq!(hud.stats.tokens.total, 421);
                assert_eq!((hud.context, hud.capacity), (Some(175), Some(4096)));
            }
        }
    }

    fn emit(a: &mut App, id: u64, turn: u64, value: Output) {
        let _ = a.update(Msg::Wire(Wire {
            id,
            turn,
            value,
            #[cfg(feature = "visual-test")]
            arrived: Instant::now(),
        }));
    }
    /// A finished answer in the tab `id`.
    fn answer(a: &mut App, id: u64) {
        let t = a.tabs.iter_mut().find(|t| t.id == id).unwrap();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Soru".into(), None);
        let (turn, chat) = (t.turn, Box::new(t.chat.clone()));
        emit(a, id, turn, Output::Delta("Yanıt".into()));
        emit(a, id, turn, Output::Done(chat, Ok(())));
    }
    #[test]
    fn an_answer_stays_marked_until_the_user_is_back_at_it() {
        let mut a = app();
        let first = a.current().id;
        answer(&mut a, first);
        let _ = a.update(Msg::New(Connection::Claude));
        answer(&mut a, first);
        let fresh = |a: &App| a.tabs.iter().find(|t| t.id == first).unwrap().fresh;
        assert!(fresh(&a), "finished in the background");
        let _ = a.update(Msg::Focus(first));
        assert!(!fresh(&a), "opened");
        // The open chat counts as seen only while the window has the keyboard.
        answer(&mut a, first);
        assert!(!fresh(&a));
        let _ = a.update(Msg::Window(false));
        answer(&mut a, first);
        assert!(fresh(&a));
        let _ = a.update(Msg::Window(true));
        assert!(!fresh(&a));
        // A settings page hides the chat.
        let _ = a.update(Msg::Page(Page::Settings));
        answer(&mut a, first);
        assert!(fresh(&a));
    }
    #[test]
    fn listing_one_project_moves_an_empty_chat_there_and_keeps_its_draft() {
        let mut a = app();
        let (home, other) = (PathBuf::from("/proje"), PathBuf::from("/baska"));
        a.tab().draft = text_editor::Content::with_text("Yarım ileti");
        let _ = a.update(Msg::Only(Some(other.clone())));
        assert_eq!(a.current().chat.cwd, other);
        assert_eq!(a.current().draft.text().trim(), "Yarım ileti");
        assert_eq!(a.prefs.scope.as_ref(), Some(&other));
        // A chat with messages stays where it is; the next one starts here.
        let id = a.current().id;
        answer(&mut a, id);
        let _ = a.update(Msg::Only(Some(home.clone())));
        assert_eq!(a.current().chat.cwd, other);
        let _ = a.update(Msg::New(Connection::Codex));
        assert_eq!(a.current().chat.cwd, home);
        // Listing everything leaves a new chat alone.
        let _ = a.update(Msg::Only(None));
        assert_eq!(a.current().chat.cwd, home);
        assert!(a.prefs.scope.is_none());
    }
    #[test]
    fn number_keys_follow_the_order_of_the_sidebar() {
        let mut a = app();
        let first = a.current().id;
        answer(&mut a, first);
        let _ = a.update(Msg::New(Connection::Claude));
        let second = a.current().id;
        let busy = a.tab();
        busy.turn += 1;
        busy.busy = true;
        busy.begin_attempt("Soru".into(), None);
        let _ = a.update(Msg::Minute);
        assert_eq!(
            a.rows,
            [
                ArchiveRow::Group("Etkin"),
                ArchiveRow::Open(second, None),
                ArchiveRow::Group("Bugün"),
                ArchiveRow::Open(first, None),
            ]
        );
        let _ = a.update(Msg::Nth(1));
        assert_eq!(a.current().id, first);
        let _ = a.update(Msg::Nth(0));
        assert_eq!(a.current().id, second);
        let _ = a.update(Msg::Nth(8));
        assert_eq!(a.current().id, second);

        // Held for a moment, the key shows them.
        let mut w = crate::testing::Window::new();
        let shown = |w: &mut crate::testing::Window, a: &App| {
            let texts = w.texts(a);
            ["1", "2", "3"].map(|n| texts.iter().any(|t| t == n))
        };
        let task = a.update(Msg::Held(keyboard::Modifiers::COMMAND));
        assert_eq!(shown(&mut w, &a), [false; 3]);
        crate::testing::run(&mut a, task, |_| true);
        assert_eq!(shown(&mut w, &a), [true, true, false]);
        let _ = a.update(Msg::Held(Default::default()));
        assert_eq!(shown(&mut w, &a), [false; 3]);
        // A quick shortcut does not.
        let task = a.update(Msg::Held(keyboard::Modifiers::COMMAND));
        let _ = a.update(Msg::Held(Default::default()));
        crate::testing::run(&mut a, task, |_| true);
        assert_eq!(shown(&mut w, &a), [false; 3]);
    }
    #[test]
    fn a_slow_wheel_leaves_the_end_while_an_answer_grows() {
        let (mut a, _) = App::new();
        let t = a.tab();
        t.add_doc(Doc::new(false, "uzun".into()));
        t.docs[0].height = 5000.;
        t.heights.adjust(0, 5000.);
        (t.viewport, t.follow) = (600., true);
        let _ = a.update(Msg::Wheel(true));
        assert!(!a.current().follow);
        // The first part of the way, before the next words come.
        let _ = a.update(Msg::Scrolled(4390., 10.));
        assert!(!a.current().follow);
        let _ = a.update(Msg::Wheel(false));
        let _ = a.update(Msg::Scrolled(4400., 0.));
        assert!(a.current().follow);
        // Without a wheel, as with the bar at the side, only the distance counts.
        let _ = a.update(Msg::Scrolled(4300., 100.));
        assert!(!a.current().follow);
    }
    #[test]
    fn older_messages_come_before_the_reader_reaches_the_first_one() {
        let mut a = app();
        let t = a.tab();
        t.add_doc(Doc::new(true, "Soru".into()));
        t.chat.source = Some("/yok/kayit.jsonl".into());
        t.end = Some(4096);
        for (y, remaining, loads) in [
            (AHEAD + 1., 900., false),
            // The end of a short chat is in view.
            (10., 20., false),
            (AHEAD - 1., 900., true),
        ] {
            let _ = a.update(Msg::Scrolled(y, remaining));
            assert_eq!(a.current().loading, loads, "{y} {remaining}");
        }
        // A part without messages leads on to the one before it.
        let t = a.tab();
        let (id, seq) = (t.id, t.history_gen);
        let page = History {
            homeless: false,
            chat: t.chat.clone(),
            docs: Default::default(),
            end: Some(2048),
            log: None,
        };
        let _ = a.update(Msg::Loaded(id, seq, Ok(Box::new(page))));
        assert!(a.current().loading);
        assert_eq!(a.current().end, Some(2048));
        let seq = a.current().history_gen;
        let page = History {
            homeless: false,
            chat: a.current().chat.clone(),
            docs: Default::default(),
            end: None,
            log: None,
        };
        let _ = a.update(Msg::Loaded(id, seq, Ok(Box::new(page))));
        assert!(!a.current().loading);
    }
    #[test]
    fn later_parts_of_a_step_keep_what_earlier_ones_brought() {
        let mut a = app();
        let t = a.tab();
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("test".into(), None);
        let part = |status: &str| Tool {
            id: "x".into(),
            status: status.into(),
            ..Default::default()
        };
        let mut started = part("Çalışıyor");
        started.input = "cargo test".into();
        let mut printed = part("Çalışıyor");
        printed.output = "running 3 tests".into();
        let mut refused = part("Reddedildi");
        refused.reason = "Neden".into();
        let mut done = part("Hata");
        done.output = "bitti".into();
        for (tool, output) in [
            (started, ""),
            (printed, "running 3 tests"),
            (refused, "running 3 tests"),
            (done, "bitti"),
        ] {
            emit(&mut a, 1, 1, Output::Notice(Event::Tool(tool)));
            let t = &a.current().tools[0];
            assert_eq!(
                (t.input.as_str(), t.output.as_str()),
                ("cargo test", output)
            );
        }
        let t = &a.current().tools;
        assert_eq!((t.len(), t[0].reason.as_str()), (1, "Neden"));
        assert_eq!(t[0].status, "Hata");
        // What only the window shows stays out of the activity line.
        let step = &a.current().open_attempt().unwrap().steps[0];
        assert_eq!((step.name.as_str(), step.detail.as_str()), ("Araç", ""));
    }
    #[test]
    fn rights_choose_real_short_and_active_group_before_other_windows() {
        use huddlemux_core::{allowance, connection::Profile, json, time};
        let mut a = app();
        let now = time::now();
        let t = a.tab();
        t.chat.connection = Connection::Claude;
        t.limits = allowance::claude_event(
            &json::parse(br#"{"rateLimitType":"five_hour","utilization":0}"#).unwrap(),
            now,
        );
        assert_eq!(a.rights()[0].used, Some(0.));
        assert!(a.rights()[0].name.contains("5 saat"));
        a.tab().state.model.clear();
        a.tab().limits=allowance::claude_report(&json::parse(br#"{"rate_limits":{"limits":[{"kind":"weekly_scoped","scope":"other","percent":35},{"kind":"weekly_all","percent":87},{"kind":"session","percent":1}]}}"#).unwrap(),now);
        let used = |a: &App| a.rights().iter().map(|r| r.used).collect::<Vec<_>>();
        assert_eq!(used(&a), [Some(87.), Some(1.), Some(35.)]);
        assert_eq!(a.rights()[1].name, "Oturum");
        // The week of another model says nothing about this chat.
        a.tab().state.model = "claude-opus-5-6".into();
        assert_eq!(used(&a), [Some(87.), Some(1.)]);
        let t = a.tab();
        t.chat.connection = Connection::LocalAcp(Profile::Antigravity);
        t.state.model = "b1".into();
        t.limits=allowance::agy(&json::parse(br#"{"groups":[{"name":"other","models":["a1"],"buckets":[{"window":"weekly","remaining_fraction":0.2}]},{"name":"active","models":["b1"],"buckets":[{"window":"5h","remaining_fraction":1},{"window":"weekly","remaining_fraction":0}]}]}"#).unwrap(),now);
        let rows = a.rights();
        assert_eq!((rows[0].used, rows[1].used), (Some(100.), Some(0.)));
        assert!(rows[..2].iter().all(|row| row.name.contains("active")));
    }
    #[test]
    fn partial_failure_survives_switch_and_late_completion() {
        use huddlemux_core::failure::{Failure, Kind};
        let mut a = app();
        a.tab().turn = 1;
        a.tab().busy = true;
        a.tab().begin_attempt("İleti".into(), None);
        let chat = a.current().chat.clone();
        let _ = a.update(Msg::New(Connection::Claude));
        let _ = a.update(Msg::Page(Page::Settings));
        emit(
            &mut a,
            1,
            1,
            Output::Hud(Box::new(Snapshot {
                summary: "Özet".into(),
                ..Default::default()
            })),
        );
        for _ in 0..12 {
            emit(&mut a, 1, 1, Output::Delta("ş".into()))
        }
        emit(
            &mut a,
            1,
            1,
            Output::Notice(Event::Failure(Failure::of(Kind::Model))),
        );
        emit(
            &mut a,
            1,
            1,
            Output::Done(Box::new(chat.clone()), Err("secret".into())),
        );
        emit(&mut a, 1, 1, Output::Done(Box::new(chat), Ok(())));
        assert!(a.toast.is_none() && a.current().docs.is_empty() && a.tabs[0].unread);
        let doc = &a.tabs[0].docs[1];
        assert_eq!(doc.raw, "ş".repeat(12));
        let attempt = doc.attempt.as_ref().unwrap();
        assert_eq!(attempt.summary, "Özet");
        assert_eq!(attempt.failure.as_ref().unwrap().kind, Kind::Model);
        assert_eq!(a.tabs[0].docs.len(), 2);
    }
    #[test]
    fn regression_late_done_keeps_live_preferences() {
        let mut a = app();
        a.tab().busy = true;
        let old = a.current().chat.clone();
        let _ = a.update(Msg::Pick("thinking".into(), "high".into()));
        emit(&mut a, 1, 0, Output::Done(Box::new(old), Ok(())));
        assert_eq!(a.current().chat.thinking, Detail::High);
    }
    #[test]
    fn the_details_stand_beside_the_chat_until_they_are_closed() {
        use crate::panel::{Act, Tab};
        let start = |prefs: Prefs| {
            let mut a = app();
            let _ = a.update(Msg::Init(Box::new((prefs, Notes::default()))));
            a
        };
        let mut prefs = Prefs::default();
        prefs.tab = Tab::Files;
        let mut a = start(prefs);
        assert!(a.right && a.panel_tab() == Tab::Details);
        // Escape is for what lies in front of the chat.
        a.page = Page::Chat;
        let _ = a.update(Msg::Escape);
        assert!(a.right);
        // A small window has no room for them, and a large one has it again.
        let _ = a.update(Msg::Size(iced::Size::new(900., 700.)));
        assert!(!a.right);
        let _ = a.update(Msg::Size(iced::Size::new(1500., 800.)));
        assert!(a.right);
        a.tab().add_doc(Doc::new(true, "Merhaba".into()));
        let _ = a.update(Act::Toggle(Tab::Details).into());
        assert!(!a.right && !a.prefs.aside);
        assert!(!start(a.prefs.clone()).right);
    }
    #[test]
    fn regression_failure_is_not_a_tab_banner() {
        let mut a = app();
        a.tab().busy = true;
        let old = a.current().chat.clone();
        emit(
            &mut a,
            1,
            0,
            Output::Done(Box::new(old), Err("model_not_found private".into())),
        );
        assert!(!a.current().error.contains("private"));
    }
    fn type_text(a: &mut App, s: &str) {
        let _ = a.update(Msg::Edit(text_editor::Action::Edit(
            text_editor::Edit::Paste(Arc::new(s.into())),
        )));
    }
    #[test]
    fn switching_after_long_reply_preserves_constraints_and_detaches_queue() {
        let mut a = app();
        a.tab().add_doc(Doc::new(true, "Sadece Türkçe".into()));
        a.tab()
            .add_doc(Doc::new(false, "Authorization: Bearer sample".into()));
        a.tab().add_doc(Doc::new(false, "Ğ".repeat(60000)));
        a.tab().followups.queue.add("Eski iş".into(), 1).unwrap();
        type_text(&mut a, "Şimdi devam");
        let _ = a.update(Msg::Switch(Connection::Claude));
        let p = &a.current().transfer.as_ref().unwrap().plan;
        assert!(p.prefix.contains("Sadece Türkçe") && p.prefix.contains("kısaltıldı"));
        assert_eq!(p.omitted, 1);
        let _ = a.update(Msg::Transfer(1, crate::transfer::Act::Toggle(1)));
        let _ = a.update(Msg::Transfer(1, crate::transfer::Act::Go(true)));
        assert_eq!(a.tabs.len(), 2);
        assert!(a.tabs[0].followups.queue.paused);
        assert!(a.current().followups.queue.rows().is_empty());
        assert_eq!(a.current().draft.text(), "Şimdi devam");
        let payload = &a.current().carry.as_ref().unwrap().prefix;
        assert!(
            payload.contains("Sadece Türkçe")
                && !payload.contains("Ğ")
                && !payload.contains("sample")
        );
        assert!(a.current().worker.is_none());
    }
    #[test]
    fn ultracode_and_the_level_are_picked_in_one_menu() {
        let mut a = app();
        a.tab().chat.connection = Connection::Claude;
        let effort = |a: &App| a.current().chat.effort.clone().unwrap_or_default();
        let press = |a: &mut App, title: &str| {
            let rows = a.picker().unwrap();
            let row = rows.into_iter().find(|r| r.title == title).unwrap();
            let _ = a.update(row.msg);
        };
        let _ = a.update(Msg::Menu(Menu::Effort));
        press(&mut a, "Ultracode");
        assert_eq!(
            (effort(&a).as_str(), a.menu),
            ("ultracode", Some(Menu::Effort))
        );
        press(&mut a, "Yüksek");
        assert_eq!((effort(&a).as_str(), a.menu), ("high+ultracode", None));
        assert_eq!(a.effort_level().as_deref(), Some("high+ultracode"));
        // The other way round, and off again. The level stays each time.
        let _ = a.update(Msg::Menu(Menu::Effort));
        press(&mut a, "En yüksek");
        assert_eq!(effort(&a), "max+ultracode");
        let _ = a.update(Msg::Menu(Menu::Effort));
        press(&mut a, "Ultracode");
        assert_eq!((effort(&a).as_str(), a.menu), ("max", Some(Menu::Effort)));
        // What is typed changes only what it names.
        for (line, then) in [
            ("/effort ultracode", "max+ultracode"),
            ("/effort low", "low+ultracode"),
            ("/effort ultracode off", "low"),
        ] {
            let _ = a.slash(line);
            assert_eq!(
                (effort(&a).as_str(), a.current().error.as_str()),
                (then, "")
            );
        }
        // During a turn the two wait together for the next message.
        a.tab().busy = true;
        let _ = a.update(Msg::Menu(Menu::Effort));
        press(&mut a, "Ultracode");
        press(&mut a, "Orta");
        assert_eq!(effort(&a), "low");
        assert_eq!(a.effort_level().as_deref(), Some("medium+ultracode"));
    }
    #[test]
    fn effort_menu_offers_ultracode_and_persistent() {
        let labels = |a: &App| -> Vec<String> {
            a.picker()
                .unwrap()
                .iter()
                .map(|r| r.id().to_owned())
                .collect()
        };
        let mut a = app();
        a.tab().chat.connection = Connection::Claude;
        let _ = a.update(Msg::Menu(Menu::Effort));
        assert!(labels(&a).contains(&"ultracode".into()), "{:?}", labels(&a));
        let _ = a.update(Msg::Pick("effort".into(), "ultracode".into()));
        assert!(a.current().error.is_empty(), "{}", a.current().error);
        assert_eq!(a.current().chat.effort.as_deref(), Some("ultracode"));

        let mut a = app();
        a.tab().chat.model = Some("gpt-6.3-astra".into());
        let _ = a.update(Msg::Menu(Menu::Effort));
        let rows = labels(&a);
        assert!(rows.contains(&"persistent".into()), "{rows:?}");
        assert!(!rows.contains(&"ultracode".into()), "{rows:?}");
    }
    #[test]
    fn switching_from_claude_needs_consent_and_never_reuses_ids() {
        let mut a = app();
        a.tab().chat.connection = Connection::Claude;
        a.tab().chat.id = Some("claude-private".into());
        a.tab().chat.source = Some("old.jsonl".into());
        a.tab().add_doc(Doc::new(true, "Nerede kaldık?".into()));
        a.tab().add_doc(Doc::new(false, "Son yanıt".into()));
        type_text(&mut a, "Şimdi devam");
        let cursor = a.current().draft.cursor();
        let _ = a.update(Msg::Switch(Connection::Codex));
        assert!(a.current().transfer.is_some());
        let _ = a.update(Msg::Send);
        assert!(a.current().worker.is_none());
        let _ = a.update(Msg::Escape);
        assert_eq!(a.current().chat.id.as_deref(), Some("claude-private"));
        let _ = a.update(Msg::Switch(Connection::Codex));
        let _ = a.update(Msg::Transfer(1, crate::transfer::Act::Go(true)));
        let t = a.current();
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(t.chat.connection, Connection::Codex);
        assert!(t.worker.is_none() && t.chat.id.is_none() && t.chat.source.is_none());
        assert_eq!(t.draft.cursor(), cursor);
        assert_eq!(t.draft.text(), "Şimdi devam");
        let prefix = &t.carry.as_ref().unwrap().prefix;
        assert!(prefix.contains("Son yanıt") && !prefix.contains("claude-private"));
        let (id, count) = (t.id, t.docs.len());
        a.tab().title = "Kargo".into();
        let _ = a.update(Msg::RemoveContext);
        assert!(a.current().carry.is_none() && a.current().docs.is_empty());
        assert_eq!(a.current().title, "Yeni sohbet");
        // The choice of messages is not lost with one press.
        let _ = a.update(Msg::BringContext(id));
        let t = a.current();
        assert!(t.carry.as_ref().unwrap().prefix.contains("Son yanıt"));
        assert_eq!((t.title.as_str(), t.docs.len()), ("Kargo", count));
        let _ = a.update(Msg::BringContext(id));
        assert_eq!(a.current().docs.len(), count);
    }
    #[test]
    fn empty_tab_switch_keeps_draft_and_busy_tab_cannot_switch() {
        let mut a = app();
        type_text(&mut a, "Merhaba");
        let _ = a.update(Msg::Switch(Connection::Claude));
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.current().draft.text(), "Merhaba");
        assert_eq!(a.current().chat.connection, Connection::Claude);
        a.tab().busy = true;
        let _ = a.update(Msg::Switch(Connection::Codex));
        assert_eq!(a.current().chat.connection, Connection::Claude);
    }
    #[test]
    fn all_themes_apply_to_buttons_too() {
        let mut a = app();
        for i in 0..crate::theme::THEMES.len() {
            a.prefs.theme = i as u8;
            let color = a.ink();
            assert_eq!(
                crate::theme::colors(&a.theme().unwrap()).active,
                color.active
            );
        }
    }
    #[test]
    fn focus_draft_scroll_and_inflight_stream_are_independent() {
        let mut a = app();
        type_text(&mut a, "İlk taslak");
        let cursor = a.current().draft.cursor();
        a.tab().busy = true;
        a.tab().turn = 3;
        let _ = a.update(Msg::Scrolled(120., 250.));
        let _ = a.update(Msg::New(Connection::Claude));
        type_text(&mut a, "İkinci taslak");
        emit(&mut a, 1, 3, Output::Delta("eski sekme".into()));
        emit(&mut a, 1, 2, Output::Delta("geçersiz".into()));
        assert!(a.current().docs.is_empty());
        assert_eq!(a.current().draft.text(), "İkinci taslak");
        let _ = a.update(Msg::Cycle(false));
        let _ = a.update(Msg::Send);
        assert_eq!(a.current().draft.cursor(), cursor);
        assert_eq!(a.current().draft.text(), "İlk taslak");
        assert_eq!(a.current().scroll, 250.);
        assert!(!a.current().follow);
        assert_eq!(a.current().docs[0].raw, "eski sekme");
    }
    #[test]
    fn stale_duplicates_and_misrouted_approvals_never_become_choices() {
        let mut a = app();
        a.tab().busy = true;
        a.tab().turn = 1;
        let r = Request::new(1, 1, 9, "edit".into(), "path".into());
        for (id, turn) in [(1, 0), (2, 1), (1, 1), (1, 1)] {
            emit(&mut a, id, turn, Output::Ask(r.clone()))
        }
        assert_eq!(a.current().pending.len(), 1);
        let _ = a.respond(1, 0, 9, huddlemux_core::stream::Answer::Allow);
        assert_eq!(a.current().pending.len(), 1);
        emit(&mut a, 1, 1, Output::Withdraw(9));
        assert!(!a.current().waiting());
        assert!(a.current().error.is_empty());
    }
    #[test]
    fn a_request_nobody_answered_says_so() {
        let mut a = app();
        a.tab().busy = true;
        a.tab().turn = 1;
        let mut ask = Request::new(1, 1, 3, "Bash".into(), r#"{"command":"ls"}"#.into());
        assert!((118..=120).contains(&ask.left()));
        ask.at -= crate::worker::PATIENCE;
        assert_eq!(ask.left(), 0);
        emit(&mut a, 1, 1, Output::Ask(ask));
        emit(&mut a, 1, 1, Output::Withdraw(3));
        assert!(!a.current().waiting());
        assert!(a.current().error.contains("yanıtsız"));
    }
    #[test]
    fn selection_keeps_full_block_and_editor_rejects_edits() {
        let mut a = app();
        let s = "Türkçe çizim\n  ┌────┐\n  └────┘\n".repeat(200);
        a.tab().add_doc(Doc::new(false, s.clone()));
        let _ = a.update(Msg::Select(0));
        let _ = a.update(Msg::SelectEdit(
            0,
            text_editor::Action::Edit(text_editor::Edit::Insert('!')),
        ));
        assert_eq!(a.current().docs[0].raw, s);
        assert!(
            !a.current().docs[0]
                .selection
                .as_ref()
                .unwrap()
                .text()
                .contains('!')
        );
    }
    #[test]
    fn stale_task_poll_cannot_replace_an_explicit_output_selection() {
        let mut a = app();
        a.list = TaskList {
            revision: 3,
            selected: Some(3),
            output: "test".into(),
            ..Default::default()
        };
        let _ = a.update(Msg::Updated(TaskList {
            revision: 2,
            selected: Some(1),
            output: "eski".into(),
            ..Default::default()
        }));
        assert_eq!(a.list.selected, Some(3));
        assert_eq!(a.list.output, "test")
    }
    #[test]
    fn options_and_toggles_never_resubmit_or_change_effort() {
        let mut a = app();
        let agy = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
        let _ = a.slash("/options");
        assert_eq!(a.page, Page::Settings);
        let _ = a.update(Set::Thoughts(agy.provider(), false).into());
        assert!(!a.prefs.show_summary(agy));
        assert!(a.prefs.show_summary(Connection::Codex));
        let _ = a.update(Msg::Page(Page::Chat));
        a.tab().turn = 7;
        a.tab().begin_attempt("bir".into(), None);
        a.tab().busy = true;
        a.tab().chat.effort = Some("high".to_owned());
        a.tab().draft = text_editor::Content::with_text("taslak");
        let _ = a.update(Msg::Expand(7, true));
        let _ = a.slash("/thinking off");
        assert!(!a.prefs.show_summary(Connection::Codex));
        assert!(!a.prefs.show_summary(Connection::OpenAI));
        assert!(a.prefs.show_summary(Connection::Claude));
        let _ = a.slash("/thinking on");
        assert!(a.prefs.show_summary(Connection::Codex));
        assert!(!a.prefs.show_summary(agy));
        assert_eq!(a.current().turn, 7);
        assert_eq!(a.current().draft.text(), "taslak");
        assert_eq!(a.current().chat.effort.as_deref(), Some("high"));
        assert_eq!(a.tab().attempt().unwrap().expanded, Some(true));
        assert!(a.current().busy);
    }
    #[test]
    fn picker_uses_arrows_and_preserves_existing_draft() {
        let mut a = app();
        a.tab().draft = text_editor::Content::with_text("Gönderilmedi");
        let _ = a.update(Msg::Menu(Menu::Detail));
        let _ = a.update(Msg::Navigate(true));
        let _ = a.update(Msg::Send);
        assert_eq!(a.current().chat.thinking.name(), "high");
        assert_eq!(a.current().draft.text(), "Gönderilmedi");
        assert!(!a.current().busy)
    }
    #[test]
    fn long_code_windows_preserve_unicode_and_line_breaks() {
        let code = "İkinci satır\n".repeat(400);
        let (first, more) = code_window(&code, 0);
        let (mid, next) = code_window(&code, CODE_LINES);
        let (end, last) = code_window(&code, 2 * CODE_LINES);
        assert!(more && next && !last);
        assert_eq!(format!("{first}{mid}{end}"), code)
    }
    #[test]
    fn a_copy_is_told_at_its_button_and_a_link_can_be_opened() {
        let mut a = app();
        let id = a.current().id;
        a.tab()
            .add_doc(Doc::new(false, "- madde\n\n  ```sh\n  ls\n  ```".into()));
        assert_eq!(a.current().docs[0].code(0), Some((Some("sh"), "ls\n")));
        let _ = a.update(Msg::CopyCode(0, 0));
        assert!(a.just_copied(Copied::Code(id, 0, 0)));
        assert!(!a.just_copied(Copied::Message(id, 0)) && a.toast.is_none());
        // A block that is not there copies nothing and says nothing.
        a.copied = None;
        let _ = a.update(Msg::CopyCode(0, 1));
        let _ = a.update(Msg::CopyCode(7, 0));
        assert!(a.copied.is_none());
        // The tick goes by itself.
        let _ = a.update(Msg::Copy(0));
        assert!(a.just_copied(Copied::Message(id, 0)));
        a.expire_toast(Instant::now());
        assert!(a.copied.is_some());
        a.expire_toast(Instant::now() + Duration::from_secs(2));
        assert!(a.copied.is_none());
        // An answer may name anything: only web addresses can be opened.
        for (url, opens) in [("https://ornek.dev", true), ("file:///etc/passwd", false)] {
            let _ = a.update(Msg::CopyLink(url.into()));
            let toast = format!("{:?}", a.toast.as_ref().unwrap());
            assert_eq!(toast.contains("Tarayıcıda aç"), opens, "{toast}");
        }
    }
    #[test]
    fn an_answer_that_ends_below_the_view_is_not_seen_yet() {
        let mut a = app();
        let t = a.tab();
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("Soru".into(), None);
        let _ = a.update(Msg::Scrolled(0., 300.));
        let chat = a.current().chat.clone();
        emit(&mut a, 1, 1, Output::Done(Box::new(chat), Ok(())));
        assert!(!a.current().follow && a.current().fresh);
        let _ = a.update(Msg::Scrolled(270., 30.));
        assert!(a.current().follow && !a.current().fresh);
    }
    #[test]
    fn narrow_layout_and_bounded_message_window() {
        let mut a = app();
        let _ = a.update(Msg::Size(iced::Size::new(900., 600.)));
        assert!(!a.left && !a.right);
        for n in 0..10000 {
            a.tab().add_doc(Doc::new(n % 2 == 0, "örnek".into()))
        }
        let (lo, hi, _, _) = a.current().visible(600.);
        assert!(hi - lo <= 16);
        assert_eq!(hi, 10000);
        let _ = a.update(Msg::Scrolled(400., 300_000.));
        let (lo, hi, _, _) = a.current().visible(600.);
        assert!(hi - lo <= 20 && lo > 0 && hi < 10000);
    }
    #[test]
    fn hundred_open_close_cycles_leave_only_the_original_tab() {
        let mut a = app();
        type_text(&mut a, "ilk taslak");
        for _ in 0..100 {
            let _ = a.update(Msg::New(Connection::OpenAI));
            let _ = a.update(Msg::Close(0));
        }
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.current().id, 1);
        assert!(a.current().worker.is_none());
    }
    #[test]
    fn busy_line_follows_turn_events() {
        use crate::busy_line::Tone;
        let mut a = app();
        a.prefs = Prefs::default();
        a.tab().turn = 1;
        a.tab().busy = true;
        a.tab().begin_attempt("Testleri çalıştır".into(), None);
        let line = a.busy_line().unwrap();
        assert_eq!(
            (line.tone, line.label.as_str()),
            (Tone::Live, "Başlatılıyor…")
        );
        let heard = |a: &App| a.current().open_attempt().unwrap().last_event;
        let base = a.current().state.clone();
        emit(&mut a, 1, 1, Output::Hud(Box::new(base.clone())));
        emit(&mut a, 1, 1, Output::Notice(Event::Limits(vec![])));
        assert_eq!(heard(&a), None);
        let mut usage = base;
        usage.stats.tokens.output += 2400;
        usage.phase = "Düşünüyor".into();
        emit(&mut a, 1, 1, Output::Hud(Box::new(usage)));
        assert!(heard(&a).is_some());
        let line = a.busy_line().unwrap();
        assert_eq!(line.label, "Düşünüyor…");
        assert!(line.meta.contains("↓ 2,4K token"), "{line:?}");
        a.tab().attempt().unwrap().start -= std::time::Duration::from_secs(6);
        assert_eq!(
            a.busy_line().unwrap().original.as_deref(),
            Some("Düşünüyor…")
        );
        a.prefs.motion = false;
        assert_eq!(a.busy_line().unwrap().label, "Düşünüyor…");
        a.prefs.motion = true;
        let tool = Tool {
            id: "x".into(),
            kind: "commandExecution".into(),
            status: "in_progress".into(),
            detail: "cargo test --locked".into(),
            ..Default::default()
        };
        emit(&mut a, 1, 1, Output::Notice(Event::Tool(tool.clone())));
        let line = a.busy_line().unwrap();
        assert_eq!(line.label, "Testler çalışıyor…");
        assert_eq!(line.detail, "cargo test --locked");
        a.prefs.steps = false;
        assert!(a.busy_line().unwrap().detail.is_empty());
        a.prefs.steps = true;
        // A re-sent identical step (SSH polls) is not progress.
        let a0 = a.tab().attempt().unwrap();
        a0.last_event = None;
        emit(&mut a, 1, 1, Output::Notice(Event::Tool(tool)));
        assert_eq!(heard(&a), None);
        let ask = Request::new(1, 1, 7, "Komut".into(), "cargo test --locked".into());
        emit(&mut a, 1, 1, Output::Ask(ask));
        let line = a.busy_line().unwrap();
        assert_eq!(
            (line.tone, line.label.as_str()),
            (Tone::Approval, "İzin bekleniyor…")
        );
        emit(&mut a, 1, 1, Output::Withdraw(7));
        assert_eq!(a.busy_line().unwrap().label, "Testler çalışıyor…");
        a.prefs.summary = false;
        let line = a.busy_line().unwrap();
        let seconds = a.current().open_attempt().unwrap().seconds();
        assert_eq!(line.label, "Çalışıyor…");
        assert!(line.detail.is_empty());
        assert!(
            line.meta
                .starts_with(&huddlemux_core::time::elapsed(seconds))
        );
        let chat = a.current().chat.clone();
        emit(&mut a, 1, 1, Output::Done(Box::new(chat), Ok(())));
        assert!(a.busy_line().is_none() && a.current().live().is_none());
    }
    #[test]
    fn resumed_thread_shows_tokens_only_after_the_provider_total() {
        let mut a = app();
        a.prefs = Prefs::default();
        // An archived Codex thread: its stats are the archive's (here a
        // preview's partial) sum, not the provider's own running total.
        a.tab().chat.id = Some("019a-thread".into());
        a.tab().state.stats.tokens.output = 900;
        let turn = |a: &mut App, n: u64, output: u64| {
            a.tab().turn = n;
            a.tab().busy = true;
            a.tab().begin_attempt("Devam et".into(), None);
            let mut usage = a.current().state.clone();
            usage.stats.tokens.output = output;
            usage.stats.tokens.total = output * 10;
            emit(a, 1, n, Output::Hud(Box::new(usage)));
            let line = a.busy_line().unwrap();
            let chat = a.current().chat.clone();
            emit(a, 1, n, Output::Done(Box::new(chat), Ok(())));
            line.meta
        };
        // Codex restores the whole thread's total on resume.
        let first = turn(&mut a, 1, 184_000);
        assert!(!first.contains("token"), "{first}");
        let second = turn(&mut a, 2, 186_400);
        assert!(second.contains("↓ 2,4K token"), "{second}");
    }
    #[test]
    fn live_turn_records_send_start_and_end_clock() {
        use huddlemux_core::time;
        let mut a = app();
        let before = time::now();
        a.tab().turn = 1;
        a.tab().busy = true;
        a.tab().begin_attempt("Saat kaç?".into(), None);
        let t = a.current();
        let sent = t.docs[0].at.unwrap();
        assert!(sent >= before && sent <= time::now());
        // The user doc's estimate includes its clock line.
        let undated = Doc::new(true, "Saat kaç?".into()).height;
        assert_eq!(t.docs[0].height, undated + crate::clock::CLOCK_H);
        let live = t.docs[1].attempt.as_ref().unwrap();
        assert_eq!((live.started, live.ended), (Some(sent), None));
        assert_eq!(crate::clock::footer(&t.docs[1]), None);
        emit(&mut a, 1, 1, Output::Delta("Şimdi.".into()));
        let chat = a.current().chat.clone();
        emit(&mut a, 1, 1, Output::Done(Box::new(chat), Ok(())));
        let d = &a.current().docs[1];
        let ended = d.attempt.as_ref().unwrap().ended.unwrap();
        assert!(ended >= sent);
        let footer = crate::clock::footer(d).unwrap();
        // It took no time that is worth a word.
        assert_eq!(footer, time::clock(ended));
        let slow = &mut a.tab().docs[1];
        let attempt = slow.attempt.as_mut().unwrap();
        attempt.end = Some(attempt.start + std::time::Duration::from_secs(65));
        let footer = crate::clock::footer(slow).unwrap();
        assert!(footer.starts_with("1dk 5sn sürdü · "), "{footer}");
        // A history answer shows its own clock.
        let history = Doc::from_message(huddlemux_core::chat::Message {
            user: false,
            text: "Eski".into(),
            at: Some(1_798_000_000),
            ..Default::default()
        });
        assert_eq!(
            crate::clock::footer(&history),
            Some(time::clock(1_798_000_000))
        );
        // A retry starts a new attempt without a new user message.
        a.tab().turn = 2;
        a.tab().busy = true;
        a.tab().begin_attempt("".into(), Some(1));
        let t = a.current();
        assert_eq!(t.docs.len(), 3);
        assert!(t.docs[2].attempt.as_ref().unwrap().started.is_some());
    }
    #[test]
    fn clock_setting_keeps_height_estimates_exact() {
        use crate::clock::CLOCK_H;
        let dated = |user| {
            Doc::from_message(huddlemux_core::chat::Message {
                user,
                text: "metin".into(),
                at: Some(1_798_000_000),
                ..Default::default()
            })
        };
        let bare = Doc::new(true, "metin".into()).height;
        let mut a = app();
        a.prefs.clock = true;
        // An undated first row, so heights.after(0) covers every dated one.
        a.tab().add_doc(Doc::new(false, "Önceki".into()));
        a.tab().add_doc(dated(true));
        a.tab().add_doc(dated(false));
        a.tab().add_doc(dated(true));
        let id = a.current().id;
        let _ = a.update(Msg::Measure(id, 4, 3, 150.));
        let total = |a: &App| a.current().heights.after(0);
        let on = total(&a);
        let _ = a.update(Set::Clock(false).into());
        assert!(!a.prefs.clock);
        assert_eq!(total(&a), on - 2. * CLOCK_H);
        // The estimate and the measured height both drop the fixed line.
        assert_eq!(a.current().docs[1].height, bare);
        assert_eq!(a.current().docs[3].height, 150. - CLOCK_H);
        // A message added while clocks are off is estimated without it.
        a.tab().add_doc(dated(true));
        assert_eq!(a.current().docs[4].height, bare);
        let off = total(&a);
        let _ = a.update(Set::Clock(true).into());
        assert_eq!(total(&a), off + 3. * CLOCK_H);
        // Re-adding a fitted doc (older SSH history) does not fit it twice.
        let _ = a.update(Set::Clock(false).into());
        let d = a.tab().docs.pop().unwrap();
        assert_eq!(d.height, bare);
        let mut t = Tab::new(9, a.current().chat.clone(), String::new());
        t.show_clocks(false);
        t.add_doc(d);
        assert_eq!(t.docs[0].height, bare);
        // Started with the setting off: the next update fits the tab.
        let mut b = app();
        b.prefs.clock = false;
        b.tab().add_doc(dated(true));
        let id = b.current().id;
        let _ = b.update(Msg::Viewport(id, 300.));
        assert_eq!(b.current().docs[0].height, bare);
    }
}
