pub(crate) mod limits;
pub(crate) mod many;
pub(crate) mod sizes;
use crate::{
    alert::Level,
    composer::{begin::Begin, usual::Usual},
    preferences::ZOOMS,
};
use huddlemux_core::{
    connection::Connection,
    http::Transport,
    json::{self, quote},
    model::Provider,
    progress::Detail,
    system,
};
use std::{
    env,
    path::{MAIN_SEPARATOR, Path, PathBuf},
};
/// When external quota checks may start a provider process. Native quota
/// events from an existing conversation are always used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum QuotaMode {
    Manual,
    #[default]
    Usage,
    Background,
}

#[derive(Clone, Debug)]
pub struct Prefs {
    /// The panel stands beside the chat, until somebody closes it.
    pub aside: bool,
    pub recent: Vec<PathBuf>,
    /// Commands the user kept for a project: its folder and what was typed.
    pub commands: Vec<(String, String)>,
    /// The command that makes a new copy of a project ready.
    pub setup: Vec<(PathBuf, String)>,
    pub subagents: bool,
    pub agent_limits: limits::AgentLimits,
    pub context_sizes: sizes::Sizes,
    pub warn_low: bool,
    /// How much may be spent before somebody hears of it.
    pub cap: crate::cap::Cap,
    pub gauges: u8,
    pub summary: bool,
    hidden_summaries: Vec<Provider>,
    pub expand: bool,
    pub collapse: bool,
    pub steps: bool,
    /// Message clocks, day headings and turn lengths in the chat.
    pub clock: bool,
    pub waiting_words: crate::lang::waiting::Style,
    pub reading: crate::preferences::Reading,
    pub detail: Detail,
    pub dir: PathBuf,
    pub theme: u8,
    /// The dark and the light one that the system, or a change of the mode, leads to.
    pub night: u8,
    pub day: u8,
    /// Colours of the user, for the dark and for the light half.
    pub paint: [crate::theme::Paint; 2],
    /// Size of the interface, in percent.
    pub zoom: u16,
    pub font: u16,
    /// Line spacing in chat prose: 0 tight, 1 normal, 2 relaxed.
    pub line_spacing: u8,
    /// Compact message spacing in the conversation list.
    pub compact: bool,
    pub simple: bool,
    pub layout: Option<crate::suite::guide::Layout>,
    pub read_news: String,
    pub(crate) guide: crate::suite::guide::Preferences,
    /// Maximum chat column width: 0 narrow, 1 normal, 2 wide, 3 full.
    pub chat_width: u8,
    /// Bypass permissions memory: 0 reset each chat, 1 session, 2 per project.
    pub bypass_policy: u8,
    /// Quota usage warning threshold in percent: 0 off, or 75/85/90.
    pub quota_warn_at: u8,
    /// Check for new Huddlemux releases automatically on startup.
    pub auto_update: bool,
    /// Keep the files of the project before every message.
    pub auto_checkpoint: bool,
    pub quota_mode: QuotaMode,
    /// Zero keeps the worker until the user releases it or closes the tab.
    pub idle_minutes: u8,
    pub left: f32,
    pub right: f32,
    /// Width of the panel when it shows lines; 0 until somebody draws it.
    pub beside: f32,
    /// Old and new lines of a file stand beside each other. None: where there is much room.
    pub split: Option<bool>,
    /// Width of the list on the Git page; 0 until somebody draws it.
    pub git_list: f32,
    /// What the panel shows.
    pub tab: crate::panel::Tab,
    pub bottom: f32,
    pub pinned: Vec<String>,
    /// The only project the sidebar lists; None lists all of them.
    pub scope: Option<PathBuf>,
    /// The list stands by project, not by time.
    pub grouped: bool,
    /// The faces for text and for code; empty for the ones of the system.
    pub face: String,
    pub code_face: String,
    /// One of [`crate::theme::ACCENTS`].
    pub accent: u8,
    /// Legacy settings apply the same preset to both halves.
    pub day_accent: Option<u8>,
    pub bold_scrollbars: bool,
    /// Projects whose chats are folded there.
    pub folded: Vec<PathBuf>,
    /// Folders of the user that are closed there.
    pub closed: Vec<String>,
    /// Collapsed sections in the right details sidebar (e.g. "hotspots", "tools").
    pub details_folded: Vec<String>,
    /// Computers for which it was told that Claude Code deletes old chats. Empty is this one.
    pub old_chats: Vec<String>,
    /// The id of the editor that opens projects; empty for the first one.
    pub editor: String,
    /// What reaches the notifications of the system.
    pub alerts: Level,
    /// The next run starts with the chats and the drafts of this one (keep.rs).
    pub resume: bool,
    /// What a new chat starts with.
    pub usual: Usual,
    /// What the user has fixed for new chats.
    pub begin: Begin,
    /// How far the welcome page got.
    pub welcome: crate::welcome::Mark,
    /// A new chat begins in a copy of its project.
    pub apart: bool,
    /// Menus and dialogs slide into their place.
    pub motion: bool,
    /// The computer does not go to sleep while something runs.
    pub awake: bool,
    /// What goes on on other computers without this one.
    pub far: crate::ssh::lasting::Far,
    /// Enter sends a message. Otherwise it begins a new line, and Ctrl+Enter sends.
    pub enter: bool,
    /// The language of the window.
    pub language: crate::lang::Language,
    /// An assistant reads the changes before they become a commit.
    pub checks: bool,
    /// A line over the message box offers a cheaper model for light work.
    pub cheaper: bool,
    /// What is sent during an answer goes into it. Otherwise it waits.
    pub direct: bool,
    /// What Huddlemux does outside its window (shell/wishes.rs).
    pub outside: crate::shell::Outside,
    /// Keys that the user gave to commands.
    pub keys: crate::shortcuts::Own,
    /// Copies of projects, each with the folder it stands for. The last one is the newest.
    pub copies: Vec<(PathBuf, PathBuf)>,
    /// Projects in no repository, each with the one below it that the user looks at.
    pub nested: Vec<(String, String)>,
    /// Local files that new copies of a project get, as the user picked them.
    pub along: Vec<(PathBuf, Vec<String>)>,
    /// What stands in the file as far as this window knows (many.rs).
    seen: Option<serde_json::Map<String, serde_json::Value>>,
}
/// So many folded projects are remembered.
pub const FOLDED: usize = 200;
impl Default for Prefs {
    fn default() -> Self {
        Self {
            aside: true,
            recent: Vec::new(),
            commands: Vec::new(),
            setup: Vec::new(),
            nested: Vec::new(),
            along: Vec::new(),
            summary: true,
            subagents: true,
            agent_limits: Default::default(),
            context_sizes: Default::default(),
            warn_low: true,
            cap: Default::default(),
            gauges: 0,
            hidden_summaries: Vec::new(),
            expand: true,
            collapse: true,
            steps: true,
            clock: true,
            waiting_words: Default::default(),
            reading: Default::default(),
            motion: true,
            awake: true,
            far: Default::default(),
            enter: true,
            language: Default::default(),
            checks: false,
            cheaper: true,
            direct: false,
            detail: Default::default(),
            dir: PathBuf::new(),
            theme: 0,
            night: 1,
            day: 2,
            paint: Default::default(),
            zoom: 100,
            font: 16,
            line_spacing: 1,
            compact: false,
            simple: false,
            layout: None,
            read_news: String::new(),
            guide: Default::default(),
            chat_width: 1,
            bypass_policy: 0,
            quota_warn_at: 85,
            auto_update: true,
            auto_checkpoint: false,
            quota_mode: QuotaMode::Usage,
            idle_minutes: 1,
            left: 256.,
            right: 340.,
            beside: 0.,
            split: None,
            git_list: 0.,
            tab: Default::default(),
            bottom: 248.,
            pinned: vec![],
            scope: None,
            grouped: false,
            face: String::new(),
            code_face: String::new(),
            accent: 0,
            day_accent: None,
            bold_scrollbars: false,
            folded: Vec::new(),
            closed: Vec::new(),
            details_folded: Vec::new(),
            old_chats: vec![],
            editor: String::new(),
            alerts: Level::default(),
            resume: true,
            usual: Usual::default(),
            begin: Begin::default(),
            welcome: Default::default(),
            apart: false,
            outside: Default::default(),
            keys: Default::default(),
            copies: Vec::new(),
            seen: None,
        }
    }
}
#[cfg(test)]
thread_local! {
    static IN_MEMORY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keep UI fixtures independent even if the runner supplies a shared writable home.
/// File tests call store_in directly with their own directories.
#[cfg(test)]
pub(crate) fn memory_profile() -> impl Drop {
    struct Scope(bool);
    impl Drop for Scope {
        fn drop(&mut self) {
            IN_MEMORY.set(self.0);
        }
    }
    Scope(IN_MEMORY.replace(true))
}

/// Whether this run may write into the home folder of Huddlemux. A test would write
/// over the settings of whoever runs it, unless it was given a home of its own.
pub fn keeps() -> bool {
    #[cfg(test)]
    if IN_MEMORY.get() {
        return false;
    }
    !cfg!(test)
        || std::env::var_os("HUDDLEMUX_HOME").is_some()
        || std::env::var_os("ORTAK_HOME").is_some()
}
/// Where the sizes that were picked for chats are kept.
pub(crate) fn size_shelf() -> huddlemux_core::context_size::Shelf {
    use huddlemux_core::context_size::Shelf;
    if keeps() {
        Shelf::home()
    } else {
        Shelf::default()
    }
}
impl Prefs {
    pub fn leading(&self) -> f32 {
        match self.line_spacing {
            0 => 1.4,
            2 => 1.85,
            _ => 1.6,
        }
    }
    pub fn provider_enabled(&self, provider: Provider) -> bool {
        !self.hidden_summaries.contains(&provider)
    }
    pub fn show_summary(&self, connection: Connection) -> bool {
        self.summary && self.provider_enabled(connection.provider())
    }
    pub fn set_provider(&mut self, provider: Provider, show: bool) {
        self.hidden_summaries.retain(|&p| p != provider);
        if !show {
            self.hidden_summaries.push(provider)
        }
    }
    /// desktop.json contents. Keys an older Huddlemux did not write keep their
    /// defaults; a file that does not parse gives the defaults.
    pub fn parse(data: &[u8]) -> Self {
        let mut p = Self::default();
        if let Some(v) = json::parse(data) {
            p.dir = v["project"].text().into();
            p.aside = !v["aside"].exists() || v["aside"].yes();
            p.gauges = v["gauges"].number::<u8>().unwrap_or(0).min(2);
            p.warn_low = !v["low"].exists() || v["low"].yes();
            p.line_spacing = v["line_spacing"].number::<u8>().unwrap_or(1).min(2);
            p.compact = v["compact"].yes();
            p.simple = v["simple"].yes();
            p.layout = crate::suite::guide::Layout::read(v["layout"].text());
            p.read_news = v["read_news"].text().into();
            p.guide = crate::suite::guide::Preferences::parse(&v["guide"]);
            p.chat_width = v["chat_width"].number::<u8>().unwrap_or(1).min(3);
            p.bypass_policy = v["bypass_policy"].number::<u8>().unwrap_or(0).min(2);
            p.quota_warn_at = if v["quota_warn_at"].exists() {
                v["quota_warn_at"]
                    .number::<u8>()
                    .filter(|n| matches!(n, 0 | 75 | 85 | 90))
                    .unwrap_or(85)
            } else if !p.warn_low {
                0
            } else {
                85
            };
            p.warn_low = p.quota_warn_at > 0;
            p.quota_mode = if v["auto_quota"].exists() && !v["auto_quota"].yes() {
                QuotaMode::Manual
            } else if v["background_quota"].yes() {
                QuotaMode::Background
            } else {
                QuotaMode::Usage
            };
            p.idle_minutes = if v["release_idle"].exists() && !v["release_idle"].yes() {
                0
            } else {
                v["idle_minutes"]
                    .number::<u8>()
                    .filter(|n| matches!(n, 0 | 1 | 5 | 10 | 251..=254))
                    .unwrap_or(1)
            };
            p.auto_update = !v["auto_update"].exists() || v["auto_update"].yes();
            p.auto_checkpoint = v["auto_checkpoint"].yes();
            p.cap = crate::cap::Cap::read(&v["cap"]);
            p.subagents = !v["subagents"].exists() || v["subagents"].yes();
            p.agent_limits = limits::AgentLimits::parse(&v["agent_limits"]);
            p.context_sizes = sizes::Sizes::parse(&v["context_sizes"]);
            p.summary = !v["summary"].exists() || v["summary"].yes();
            p.hidden_summaries = Connection::providers()
                .filter(|p| {
                    v["hidden_summaries"]
                        .items()
                        .iter()
                        .any(|s| s.text() == p.bin())
                })
                .collect();
            p.expand = !v["expand"].exists() || v["expand"].yes();
            p.collapse = !v["collapse"].exists() || v["collapse"].yes();
            p.steps = !v["steps"].exists() || v["steps"].yes();
            p.clock = !v["clock"].exists() || v["clock"].yes();
            p.waiting_words = crate::lang::waiting::Style::read(v["waiting_words"].text());
            p.reading = crate::preferences::Reading::read(&v["reading"]);
            p.motion = !v["motion"].exists() || v["motion"].yes();
            p.awake = !v["awake"].exists() || v["awake"].yes();
            p.far = crate::ssh::lasting::Far::read(&v["far"]);
            p.language = crate::lang::Language::read(v["language"].text());
            p.enter = !v["enter"].exists() || v["enter"].yes();
            p.checks = v["checks"].yes();
            p.cheaper = !v["cheaper"].exists() || v["cheaper"].yes();
            p.direct = v["direct"].yes();
            p.detail = Detail::parse(v["detail"].text()).unwrap_or_default();
            if p.detail == Detail::Low {
                // What an older Huddlemux called "low" is the same as no summary now.
                (p.summary, p.detail) = (false, Detail::default())
            }
            p.recent = v["recent"]
                .items()
                .iter()
                .map(|v| PathBuf::from(v.text()))
                .filter(|p| p.is_absolute())
                .take(6)
                .collect();
            p.commands = v["commands"]
                .items()
                .iter()
                .filter_map(|v| {
                    let pair = v.items();
                    Some((pair.first()?.text().into(), pair.get(1)?.text().into()))
                })
                .filter(|(dir, line): &(String, String)| !dir.is_empty() && !line.is_empty())
                .take(crate::tasks::KEPT)
                .collect();
            p.setup = v["setup"]
                .items()
                .iter()
                .filter_map(|v| {
                    let pair = v.items();
                    Some((
                        PathBuf::from(pair.first()?.text()),
                        pair.get(1)?.text().into(),
                    ))
                })
                .filter(|(dir, line): &(PathBuf, String)| {
                    let far = crate::reader::space_of(dir).is_some();
                    (far || dir.is_absolute()) && !line.is_empty()
                })
                .take(crate::apart::setup::KEPT)
                .collect();
            p.along = crate::apart::along::read(&v["along"]);
            p.nested = v["nested"]
                .items()
                .iter()
                .filter_map(|v| {
                    let pair = v.items();
                    Some((pair.first()?.text().into(), pair.get(1)?.text().into()))
                })
                .filter(|(home, name): &(String, String)| {
                    !home.is_empty() && huddlemux_core::git::nested::below(name).is_some()
                })
                .take(crate::git::below::KEPT)
                .collect();
            let half = |name: &str, dark: bool, usual: u8| {
                let id = v[name].number::<u8>().filter(|id| *id > 0);
                let id = id.filter(|id| (*id as usize) < crate::theme::THEMES.len());
                id.filter(|id| crate::theme::is_dark(*id) == dark)
                    .unwrap_or(usual)
            };
            (p.night, p.day) = (half("night", true, 1), half("day", false, 2));
            p.paint = [0, 1].map(|at| {
                let paint = v["paint"].items().get(at);
                paint.map(crate::theme::Paint::decode).unwrap_or_default()
            });
            p.theme = v["theme"]
                .number::<u8>()
                .filter(|i| (*i as usize) < crate::theme::THEMES.len())
                .unwrap_or(0);
            p.zoom = v["zoom"]
                .number::<u16>()
                .filter(|n| ZOOMS.contains(n))
                .unwrap_or(p.zoom);
            p.font = v["font"].number::<u16>().unwrap_or(16).clamp(13, 22);
            p.left = v["left"]
                .number::<f32>()
                .unwrap_or(p.left)
                .clamp(216., 480.);
            p.right = v["right"]
                .number::<f32>()
                .unwrap_or(p.right)
                .clamp(300., 520.);
            p.beside = v["beside"]
                .number::<f32>()
                .unwrap_or(p.beside)
                .clamp(0., 4000.);
            p.tab = crate::panel::Tab::named(v["panel"].text());
            // Versions before this one always wrote whether it is on.
            p.split = match v["split"].text() {
                "off" => Some(false),
                _ => v["split"].yes().then_some(true),
            };
            let list = v["git_list"].number::<f32>().unwrap_or(p.git_list);
            p.git_list = if list.is_finite() {
                list.clamp(0., 4000.)
            } else {
                0.
            };
            p.bottom = v["bottom"]
                .number::<f32>()
                .unwrap_or(p.bottom)
                .clamp(146., 500.);
            p.scope = Some(PathBuf::from(v["scope"].text())).filter(|dir| dir.is_absolute());
            p.grouped = v["grouped"].yes();
            p.face = v["face"].text().into();
            p.code_face = v["code_face"].text().into();
            p.accent = v["accent"]
                .number::<u8>()
                .filter(|i| (*i as usize) < crate::theme::ACCENTS.len())
                .unwrap_or(0);
            p.day_accent = v["day_accent"]
                .number::<u8>()
                .filter(|i| (*i as usize) < crate::theme::ACCENTS.len() && *i != p.accent);
            p.bold_scrollbars = v["bold_scrollbars"].yes();
            p.folded = v["folded"]
                .items()
                .iter()
                .map(|v| PathBuf::from(v.text()))
                // A project of another computer stands under a name of its own.
                .filter(|dir| dir.is_absolute() || crate::ssh::folds(dir))
                .take(FOLDED)
                .collect();
            let closed = v["closed"].items().iter().take(FOLDED);
            p.closed = closed.map(|v| v.text().into()).collect();
            let details_folded = v["details_folded"].items().iter().take(32);
            p.details_folded = details_folded.map(|v| v.text().into()).collect();
            let old_chats = v["old_chats"].items().iter().take(256);
            p.old_chats = old_chats.map(|v| v.text().into()).collect();
            p.editor = v["editor"].text().into();
            p.alerts = v["alerts"]
                .number::<u8>()
                .map_or(Level::default(), Level::read);
            p.resume = !v["resume"].exists() || v["resume"].yes();
            p.usual = Usual::read(&v["usual"]);
            p.begin = Begin::read(&v["begin"]);
            p.welcome = crate::welcome::Mark::read(v["welcome"].text());
            p.apart = v["apart"].yes();
            p.outside = crate::shell::Outside::read(&v["outside"]);
            p.keys = crate::shortcuts::Own::read(&v["keys"]);
            p.copies = v["copies"]
                .items()
                .iter()
                .filter_map(|v| {
                    let pair = v.items();
                    Some((pair.first()?.text().into(), pair.get(1)?.text().into()))
                })
                .filter(|(copy, home): &(PathBuf, PathBuf)| {
                    copy.is_absolute() && home.is_absolute() && copy != home
                })
                .take(crate::apart::KEPT)
                .collect();
            p.pinned = v["pins"]
                .items()
                .iter()
                .map(|id| id.text().into())
                .collect();
            p.seen = Some(many::seen(data, &p))
        }
        p
    }
    /// desktop.json contents; `parse` reads them back.
    pub fn encode(&self) -> String {
        let pins = self
            .pinned
            .iter()
            .map(|s| quote(s))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"project":{},"theme":{},"night":{},"day":{},"paint":[{},{}],"zoom":{},"font":{},"line_spacing":{},"compact":{},"simple":{},"layout":{},"read_news":{},"guide":{},"chat_width":{},"bypass_policy":{},"quota_warn_at":{},"auto_update":{},"auto_checkpoint":{},"auto_quota":{},"background_quota":{},"release_idle":{},"idle_minutes":{},"left":{},"right":{},"beside":{},"split":{},"git_list":{},"panel":{},"bottom":{},"pins":[{}],"summary":{},"subagents":{},"agent_limits":{},"context_sizes":{},"low":{},"cap":{},"gauges":{},"hidden_summaries":[{}],"aside":{},"expand":{},"collapse":{},"steps":{},"clock":{},"waiting_words":{},"reading":{},"motion":{},"awake":{},"enter":{},"language":{},"checks":{},"cheaper":{},"direct":{},"detail":{},"scope":{},"grouped":{},"face":{},"code_face":{},"accent":{},"day_accent":{},"bold_scrollbars":{},"folded":[{}],"closed":[{}],"details_folded":[{}],"old_chats":[{}],"editor":{},"alerts":{},"resume":{},"usual":{},"begin":{},"welcome":{},"apart":{},"outside":{},"keys":{},"recent":[{}],"commands":[{}],"setup":[{}],"copies":[{}],"along":{},"nested":[{}]}}"#,
            quote(&self.dir.to_string_lossy()),
            self.theme,
            self.night,
            self.day,
            self.paint[0].encode(),
            self.paint[1].encode(),
            self.zoom,
            self.font,
            self.line_spacing,
            self.compact,
            self.simple,
            quote(self.layout.map_or("", |l| l.key())),
            quote(&self.read_news),
            self.guide.encode(),
            self.chat_width,
            self.bypass_policy,
            self.quota_warn_at,
            self.auto_update,
            self.auto_checkpoint,
            self.quota_mode != QuotaMode::Manual,
            self.quota_mode == QuotaMode::Background,
            self.idle_minutes != 0,
            self.idle_minutes,
            self.left,
            self.right,
            self.beside,
            match self.split {
                Some(false) => r#""off""#,
                Some(true) => "true",
                None => "false",
            },
            self.git_list,
            quote(self.tab.name()),
            self.bottom,
            pins,
            self.summary,
            self.subagents,
            self.agent_limits.encode(),
            self.context_sizes.encode(),
            self.warn_low,
            self.cap.write(),
            self.gauges,
            self.hidden_summaries
                .iter()
                .map(|p| quote(p.bin()))
                .collect::<Vec<_>>()
                .join(","),
            self.aside,
            self.expand,
            self.collapse,
            self.steps,
            self.clock,
            quote(self.waiting_words.key()),
            self.reading.write(),
            self.motion,
            format_args!(r#"{},"far":{}"#, self.awake, self.far.write()),
            self.enter,
            quote(self.language.code()),
            self.checks,
            self.cheaper,
            self.direct,
            quote(self.detail.name()),
            quote(
                &self
                    .scope
                    .as_deref()
                    .unwrap_or("".as_ref())
                    .to_string_lossy()
            ),
            self.grouped,
            quote(&self.face),
            quote(&self.code_face),
            self.accent,
            self.day_accent.unwrap_or(self.accent),
            self.bold_scrollbars,
            self.folded
                .iter()
                .map(|dir| quote(&dir.to_string_lossy()))
                .collect::<Vec<_>>()
                .join(","),
            self.closed
                .iter()
                .map(|name| quote(name))
                .collect::<Vec<_>>()
                .join(","),
            self.details_folded
                .iter()
                .map(|name| quote(name))
                .collect::<Vec<_>>()
                .join(","),
            self.old_chats
                .iter()
                .map(|place| quote(place))
                .collect::<Vec<_>>()
                .join(","),
            quote(&self.editor),
            self.alerts as u8,
            self.resume,
            self.usual.write(),
            self.begin.write(),
            quote(&self.welcome.write()),
            self.apart,
            self.outside.write(),
            self.keys.write(),
            self.recent
                .iter()
                .map(|p| quote(&p.to_string_lossy()))
                .collect::<Vec<_>>()
                .join(","),
            self.commands
                .iter()
                .map(|(dir, line)| format!("[{},{}]", quote(dir), quote(line)))
                .collect::<Vec<_>>()
                .join(","),
            self.setup
                .iter()
                .map(|(dir, line)| format!("[{},{}]", quote(&dir.to_string_lossy()), quote(line)))
                .collect::<Vec<_>>()
                .join(","),
            self.copies
                .iter()
                .map(|(copy, home)| {
                    let word = |dir: &PathBuf| quote(&dir.to_string_lossy());
                    format!("[{},{}]", word(copy), word(home))
                })
                .collect::<Vec<_>>()
                .join(","),
            crate::apart::along::write(&self.along),
            self.nested
                .iter()
                .map(|(home, name)| format!("[{},{}]", quote(home), quote(name)))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}
pub fn transport() -> Option<fn() -> Box<dyn Transport>> {
    #[cfg(windows)]
    {
        Some(|| Box::new(Tls))
    }
    #[cfg(not(windows))]
    {
        None
    }
}
#[cfg(windows)]
struct Tls;
#[cfg(windows)]
fn https_only(url: &std::ffi::CStr) -> bool {
    #[cfg(test)]
    if url.to_bytes().starts_with(b"http://127.0.0.1:") {
        return false;
    }
    let _ = url;
    true
}
#[cfg(windows)]
impl Transport for Tls {
    fn post(
        &mut self,
        url: &std::ffi::CStr,
        headers: &[String],
        body: &str,
        receive: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        Self::send(
            url,
            headers,
            Some(body),
            huddlemux_core::http::SILENCE,
            receive,
        )
    }
}
#[cfg(windows)]
impl Tls {
    /// A POST with a body, or a GET without one. An answer counts as lost after
    /// so many seconds without a byte.
    fn send(
        url: &std::ffi::CStr,
        headers: &[String],
        body: Option<&str>,
        silence: u64,
        receive: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        use std::time::Duration;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            let mut builder = reqwest::Client::builder();
            if url.to_bytes().ends_with(b"/rpc") {
                builder = builder.no_proxy();
            }
            let client = builder
                .https_only(https_only(url))
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(silence))
                .build()
                .map_err(|e| e.to_string())?;
            let url = url.to_str().map_err(|_| "Geçersiz URL.")?;
            let mut request = match body {
                Some(body) => client.post(url).body(body.to_owned()),
                None => client.get(url),
            };
            for h in headers {
                let (k, v) = h.split_once(':').ok_or("HTTP başlığı geçersiz.")?;
                request = request.header(k, v.trim());
            }
            let mut future = Box::pin(request.send());
            let mut res = loop {
                if !receive(&[]) {
                    return Err("Durduruldu.".into());
                }
                if let Ok(r) = tokio::time::timeout(Duration::from_millis(40), &mut future).await {
                    break r.map_err(
                        |_| "HTTPS bağlantısı kurulamadı. TLS sertifikasını ve ağı denetle.",
                    )?;
                }
            };
            if !res.status().is_success() {
                return Err(huddlemux_core::http::status_message(res.status().as_u16()));
            }
            loop {
                let mut next = Box::pin(res.chunk());
                loop {
                    if !receive(&[]) {
                        return Err("Durduruldu.".into());
                    }
                    if let Ok(chunk) =
                        tokio::time::timeout(Duration::from_millis(40), &mut next).await
                    {
                        match chunk.map_err(|_| "API akışı kesildi.")? {
                            Some(bytes) if receive(&bytes) => break,
                            Some(_) => return Err("Durduruldu.".into()),
                            None => return Ok(()),
                        }
                    }
                }
            }
        })
    }
}

/// Reads a page of so many bytes at most. It is only asked for when the user
/// wants it, and nothing about the user goes with it.
pub fn fetch(url: &str, most: usize) -> Result<Vec<u8>, String> {
    /// Seconds without a byte.
    const SILENCE: u64 = 15;
    let url = std::ffi::CString::new(url).map_err(|_| "Geçersiz URL.")?;
    let headers = ["User-Agent: huddlemux".to_owned()];
    let mut page = Vec::new();
    let mut keep = |bytes: &[u8]| {
        page.extend_from_slice(bytes);
        page.len() <= most
    };
    #[cfg(windows)]
    Tls::send(&url, &headers, None, SILENCE, &mut keep)?;
    #[cfg(not(windows))]
    huddlemux_core::http::Client::new()?.get(&url, &headers, SILENCE, &mut keep)?;
    Ok(page)
}

#[cfg(all(windows, test))]
mod windows_tests {
    use super::*;
    use std::{
        ffi::CString,
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    #[test]
    fn fragmented_sse_and_cancellation_while_waiting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url =
            CString::new(format!("http://{}/events", listener.local_addr().unwrap())).unwrap();
        let (notify, progress) = std::sync::mpsc::channel();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let _ = peer.read(&mut buf).unwrap();
            peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: \xc5").unwrap();
            progress.recv_timeout(Duration::from_secs(3)).unwrap();
            peer.write_all(b"\x9f\n\n").unwrap();
            drop(peer);
            let (_waiting, _) = listener.accept().unwrap();
            thread::sleep(Duration::from_secs(2))
        });
        let mut bytes = vec![];
        Tls.post(&url, &[], "{}", &mut |data| {
            bytes.extend_from_slice(data);
            if bytes.len() == 7 {
                let _ = notify.send(());
            }
            true
        })
        .unwrap();
        assert_eq!(bytes, "data: ş\n\n".as_bytes());
        let time = Instant::now();
        let error = Tls
            .post(&url, &[], "{}", &mut |_| {
                time.elapsed() < Duration::from_millis(300)
            })
            .unwrap_err();
        assert!(error.contains("Durduruldu") && time.elapsed() < Duration::from_secs(1));
        server.join().unwrap();
    }
    #[test]
    fn a_page_is_read_without_a_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/page", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let read = peer.read(&mut buf).unwrap();
            peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
            String::from_utf8_lossy(&buf[..read]).into_owned()
        });
        assert_eq!(fetch(&url, 100).unwrap(), b"ok");
        let asked = server.join().unwrap().to_lowercase();
        assert!(asked.starts_with("get /page ") && asked.contains("user-agent: huddlemux\r\n"));
    }
    #[test]
    fn no_https_downgrade_on_invalid_tls() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = CString::new(format!("https://{}/", listener.local_addr().unwrap())).unwrap();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let _ = peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
        });
        assert!(
            Tls.post(&url, &[], "{}", &mut |_| true)
                .unwrap_err()
                .contains("TLS")
        );
        server.join().unwrap();
    }
}

pub fn reveal(dir: PathBuf) -> Result<(), String> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("Klasör bulunamadı.".into());
    }
    // Explorer opens another folder when it is given a "/".
    let dir: PathBuf = dir.components().collect();
    open_target(dir.into_os_string())
}
/// The folder of the user on this computer.
pub fn home() -> Option<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.map(PathBuf::from).filter(|home| home.is_absolute())
}
/// The client's Downloads folder, including a location moved in Explorer.
#[cfg(windows)]
pub(crate) fn downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    };
    // SAFETY: The shell returns a NUL-terminated string. Copy it before
    // freeing the shell allocation exactly once.
    let path = unsafe {
        let ptr = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = std::ffi::OsString::from_wide(ptr.as_wide());
        CoTaskMemFree(Some(ptr.0.cast()));
        PathBuf::from(path)
    };
    path.is_absolute().then_some(path)
}
#[cfg(unix)]
pub(crate) fn downloads() -> Option<PathBuf> {
    let home = home()?;
    #[cfg(not(target_os = "macos"))]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Ok(out) = std::process::Command::new("/usr/bin/xdg-user-dir")
            .arg("DOWNLOAD")
            .output()
            && out.status.success()
        {
            let bytes = out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout);
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
            // xdg-user-dir reports HOME when this directory is disabled.
            if path.is_absolute() && path != home {
                return Some(path);
            }
        }
    }
    Some(home.join("Downloads"))
}
/// Opens a file in the program that the system has for it. The caller knows
/// that its kind cannot run anything.
pub fn open_file(path: &Path) -> Result<(), String> {
    explorer(path, "")
}
/// Shows a text where there is no editor. The Notepad of Windows runs nothing; elsewhere the
/// file is shown in its folder.
pub fn read_text(path: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return point_at(path);
    }
    let root = env::var_os("SystemRoot").ok_or("Windows yolu bulunamadı.")?;
    let shown = std::process::Command::new(PathBuf::from(root).join("notepad.exe"))
        .arg(path)
        .spawn();
    shown.map(|_| ()).map_err(|_| "Hedef açılamadı.".into())
}
/// Shows a file in its folder.
pub fn point_at(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Hedef açılamadı.".into());
    }
    #[cfg(windows)]
    {
        let path: PathBuf = path.components().collect();
        let path = match path.to_str() {
            Some(name) => PathBuf::from(huddlemux_core::editors::plain(name)),
            None => path,
        };
        if !path.is_absolute() || path.as_os_str().as_encoded_bytes().contains(&b'"') {
            return Err("Hedef açılamadı.".into());
        }
        explorer(&path, "/select,")
    }
    #[cfg(target_os = "macos")]
    {
        match std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .status()
        {
            Ok(status) if status.success() => Ok(()),
            _ => Err("Hedef açılamadı.".into()),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    reveal(path.parent().unwrap_or(path).to_owned())
}
/// The Explorer ends a name at its first comma unless it stands in quotes. No
/// name on Windows has a quote in it.
#[cfg(windows)]
fn explorer(path: &Path, order: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if path.to_string_lossy().contains('"') {
        return Err("Hedef açılamadı.".into());
    }
    let mut line = std::ffi::OsString::from(format!("{order}\""));
    line.push(path);
    line.push("\"");
    let root = env::var_os("SystemRoot").ok_or("Windows yolu bulunamadı.")?;
    let bin = PathBuf::from(root).join("explorer.exe");
    let shown = system::background(&mut std::process::Command::new(bin))
        .raw_arg(line)
        .status();
    // It ends with an error also when it did what it was asked.
    shown.map(|_| ()).map_err(|_| "Hedef açılamadı.".into())
}
#[cfg(not(windows))]
fn explorer(path: &Path, _: &str) -> Result<(), String> {
    open_target(path.into())
}
/// An address the system may open: a plain web address, nothing that starts a
/// program or reads a file. Addresses in an answer are not ours.
pub fn web_address(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|r| r.starts_with(|c: char| c.is_alphanumeric() || c == '['))
        && !url.contains(|c: char| c.is_control() || c.is_whitespace() || "\"<>\\^`{|}".contains(c))
}
#[cfg(windows)]
pub fn open_target(value: std::ffi::OsString) -> Result<(), String> {
    explorer(Path::new(&value), "")
}
#[cfg(not(windows))]
pub fn open_target(value: std::ffi::OsString) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let bin = PathBuf::from("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let bin = PathBuf::from("/usr/bin/xdg-open");
    system::background(&mut std::process::Command::new(bin))
        .arg(value)
        .status()
        .map(|_| ())
        .map_err(|_| "Hedef açılamadı.".to_owned())
}
/// Opens the window of Windows in which people set environment variables.
pub fn open_variables() -> Result<(), String> {
    let root = env::var_os("SystemRoot").filter(|_| cfg!(windows));
    let root = PathBuf::from(root.ok_or("Bu pencere yalnızca Windows’ta var.")?);
    let bin = root.join("System32").join("rundll32.exe");
    let mut window = std::process::Command::new(bin);
    window.arg("sysdm.cpl,EditEnvironmentVariables");
    // It stays open for as long as the user likes, so nobody waits for it.
    let opened = system::background(&mut window).spawn();
    opened.map(|_| ()).map_err(|_| "Pencere açılamadı.".into())
}
/// A folder as people write it: "~/projeler/kargo-takip".
pub fn tilde(path: &Path) -> String {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    under(path, home.map(PathBuf::from).unwrap_or_default().as_path())
}
fn under(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() => {
            if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~{MAIN_SEPARATOR}{}", rest.display())
            }
        }
        _ => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_preferences_keep_opt_out_and_round_trip() {
        let fresh = Prefs::parse(b"{}");
        assert_eq!(fresh.quota_mode, QuotaMode::Usage);
        assert_eq!(fresh.idle_minutes, 1);
        let mut prefs = Prefs::parse(br#"{"auto_quota":false,"release_idle":false}"#);
        assert_eq!(prefs.quota_mode, QuotaMode::Manual);
        assert_eq!(prefs.idle_minutes, 0);
        for minutes in [0, 1, 5, 10, 251, 252, 253, 254] {
            for mode in [QuotaMode::Manual, QuotaMode::Usage, QuotaMode::Background] {
                prefs.idle_minutes = minutes;
                prefs.quota_mode = mode;
                let again = Prefs::parse(prefs.encode().as_bytes());
                assert_eq!((again.quota_mode, again.idle_minutes), (mode, minutes));
            }
        }
    }
    /// desktop.json as Ortak 0.9.2 writes it: no "clock".
    const OLD: &str = r#"{"project":"/proje","theme":2,"font":17,"left":256,"right":340,"bottom":214,"pins":["a"],"summary":true,"subagents":false,"warn_low":true,"gauges":1,"hidden_summaries":["claude"],"drawer":true,"expand":true,"collapse":false,"steps":true,"detail":"high","recent":["/proje"]}"#;
    #[test]
    fn only_plain_web_addresses_are_opened() {
        for good in [
            "https://ornek.dev/havuz?a=1&b=%20#son",
            "http://localhost:3000/",
            "http://[::1]:8080/",
            "https://örnek.com.tr",
        ] {
            assert!(web_address(good), "{good}")
        }
        for bad in [
            "",
            "https://",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ornek.dev",
            "HTTPS//ornek.dev",
            "https://-a",
            "https:// ornek.dev",
            "https://ornek.dev/a b",
            "https://ornek.dev/\"&calc",
            "https://ornek.dev\\..",
            "https://ornek.dev/\n",
            "-a Terminal",
        ] {
            assert!(!web_address(bad), "{bad}")
        }
    }
    #[test]
    fn waiting_word_preferences_round_trip() {
        use crate::lang::waiting::Style;
        let mut p = Prefs::parse(b"{}");
        assert_eq!(p.waiting_words, Style::Window);
        // An older Huddlemux wrote its first choice for everybody. The other ones were made.
        let kept = |old: &str| {
            let file = format!(r#"{{"waiting_words":"{old}"}}"#);
            Prefs::parse(file.as_bytes()).waiting_words
        };
        let old = ["mix", "tr", "en", "whimsy", "classic"].map(kept);
        use Style::*;
        assert_eq!(old, [Window, Turkish, English, Whimsy, Classic]);
        for style in Style::ALL {
            p.waiting_words = style;
            assert_eq!(Prefs::parse(p.encode().as_bytes()).waiting_words, style);
        }
    }

    #[test]
    fn old_desktop_json_keeps_clock_on() {
        let old = Prefs::parse(OLD.as_bytes());
        assert!(old.clock);
        assert_eq!((old.theme, old.font, old.gauges), (2, 17, 1));
        assert!(!old.subagents && old.warn_low && old.aside && !old.collapse);
        assert!(!old.provider_enabled(Provider::Claude));
        assert!(!Prefs::parse(br#"{"aside":false}"#).aside);
        assert!(!Prefs::parse(br#"{"clock":false}"#).clock);
        assert!(Prefs::parse(br#"{"clock":true}"#).clock);
        assert!(!Prefs::parse(br#"{"motion":false}"#).motion && Prefs::parse(b"{}").motion);
        assert!(Prefs::parse(b"bozuk").clock);
        // Saving writes the new key and keeps every old one.
        let mut off = old.clone();
        off.clock = false;
        let saved = Prefs::parse(off.encode().as_bytes());
        assert!(!saved.clock);
        assert_eq!(saved.encode(), off.encode());
        assert_eq!(Prefs::parse(old.encode().as_bytes()).encode(), old.encode());
    }

    #[test]
    fn the_old_level_low_means_that_the_work_is_off() {
        use crate::preferences::Depth;
        let old = Prefs::parse(br#"{"summary":true,"detail":"low"}"#);
        assert_eq!((Depth::of(&old), old.detail), (Depth::Off, Detail::Medium));
        assert_eq!(
            Depth::of(&Prefs::parse(old.encode().as_bytes())),
            Depth::Off
        );
        for (text, depth) in [
            (r#"{"detail":"high"}"#, Depth::High),
            (r#"{"detail":"full"}"#, Depth::Full),
            (r#"{"summary":false,"detail":"high"}"#, Depth::Off),
            ("{}", Depth::Medium),
        ] {
            assert_eq!(Depth::of(&Prefs::parse(text.as_bytes())), depth, "{text}");
        }
    }

    #[test]
    fn what_the_system_is_told_survives_a_restart() {
        // Files of older versions do not know the setting.
        assert_eq!(Prefs::parse(OLD.as_bytes()).alerts, Level::All);
        for (alerts, _) in Level::EACH {
            let prefs = Prefs {
                alerts,
                ..Prefs::default()
            };
            assert_eq!(Prefs::parse(prefs.encode().as_bytes()).alerts, alerts);
        }
        for odd in ["9", "-1", "\"kapalı\"", "null"] {
            let text = format!(r#"{{"alerts":{odd}}}"#);
            assert_eq!(Prefs::parse(text.as_bytes()).alerts, Level::All, "{odd}");
        }
    }
    #[test]
    fn the_faces_and_the_accent_survive_a_restart() {
        let old = Prefs::parse(OLD.as_bytes());
        assert!(old.face.is_empty() && old.code_face.is_empty() && old.accent == 0);
        let prefs = Prefs {
            face: "Verdana".into(),
            code_face: "Cascadia Mono".into(),
            accent: 3,
            ..Prefs::default()
        };
        let read = Prefs::parse(prefs.encode().as_bytes());
        assert_eq!((read.face, read.code_face), (prefs.face, prefs.code_face));
        assert_eq!(read.accent, 3);
        assert_eq!(Prefs::parse(br#"{"accent":99}"#).accent, 0);
    }
    #[test]
    fn the_order_of_the_list_survives_a_restart() {
        let old = Prefs::parse(OLD.as_bytes());
        assert!(!old.grouped && old.folded.is_empty());
        let dir = std::env::temp_dir().join("iş \"1\"");
        let prefs = Prefs {
            grouped: true,
            folded: vec![dir.clone(), "göreli".into()],
            ..Prefs::default()
        };
        let read = Prefs::parse(prefs.encode().as_bytes());
        assert_eq!((read.grouped, read.folded), (true, vec![dir]));
    }
    #[test]
    fn the_size_of_the_interface_survives_a_restart() {
        assert_eq!(Prefs::parse(OLD.as_bytes()).zoom, 100);
        for zoom in ZOOMS {
            let prefs = Prefs {
                zoom,
                ..Prefs::default()
            };
            assert_eq!(Prefs::parse(prefs.encode().as_bytes()).zoom, zoom);
        }
        // A size that is not offered could leave a window nobody can use.
        for odd in ["0", "5000", "-1", "1.5", "null"] {
            let text = format!(r#"{{"zoom":{odd}}}"#);
            assert_eq!(Prefs::parse(text.as_bytes()).zoom, 100, "{odd}");
        }
    }
    #[test]
    fn the_listed_project_survives_a_restart() {
        // Files of older versions list every project.
        assert!(Prefs::parse(OLD.as_bytes()).scope.is_none());
        let dir = std::env::temp_dir().join("kargo \"takip\"");
        let prefs = Prefs {
            scope: Some(dir.clone()),
            ..Prefs::default()
        };
        assert_eq!(Prefs::parse(prefs.encode().as_bytes()).scope, Some(dir));
        assert!(Prefs::parse(br#"{"scope":"kargo"}"#).scope.is_none());
    }
    #[test]
    fn a_path_in_the_home_folder_is_shortened_and_others_stay() {
        let home = Path::new("/Users/deniz");
        let shown = |path: &str| under(Path::new(path), home);
        assert_eq!(
            shown("/Users/deniz/projeler/kargo"),
            format!("~{MAIN_SEPARATOR}projeler/kargo")
        );
        assert_eq!(shown("/Users/deniz"), "~");
        assert_eq!(shown("/Users/denizhan/x"), "/Users/denizhan/x");
        assert_eq!(under(Path::new("/srv/x"), Path::new("")), "/srv/x");
    }
}
