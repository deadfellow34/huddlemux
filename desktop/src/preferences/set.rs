//! One preference and the value it gets. Every control of the settings sends
//! one of these, so no number has to be remembered for what it stands for.
use crate::{
    alert::Level,
    app::{App, Msg, SettingsTab},
    graphics,
    platform::Prefs,
    theme::Paint,
    toast::Toast,
};
use huddlemux_core::{connection::Connection, model::Provider, progress::Detail};
use iced::{Size, Task, window};

/// Sizes of the interface, in percent of what the system asks for.
pub const ZOOMS: [u16; 5] = [90, 100, 110, 125, 150];
/// The smallest window, as large as the interface is drawn at 100 %.
pub const LEAST: Size = Size::new(760., 520.);
/// How far the layout may shrink below [`LEAST`]: the size it is tried at.
const SHRINK: f32 = 1.25;

#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    Theme(u8),
    /// As the system, light or dark.
    Mode(u8),
    /// The theme of the dark or of the light half.
    Half(bool, u8),
    /// Colours of the user for one half.
    Paint(bool, Paint),
    Colors(Colors),
    Zoom(u16),
    /// Size of the text of messages.
    Font(u16),
    LineSpacing(u8),
    Compact(bool),
    ChatWidth(u8),
    BypassPolicy(u8),
    /// What a new chat begins with.
    Begin(Box<crate::composer::begin::Begin>),
    QuotaWarnAt(u8),
    AutoUpdate(bool),
    QuotaMode(crate::platform::QuotaMode),
    IdleMinutes(u8),
    Clock(bool),
    /// One of the accent colours; 0 for the one of the theme.
    Accent(u8),
    AccentFor(bool, u8),
    BoldScrollbars(bool),
    /// Only what is needed every day stands around the messages.
    Simple(bool),
    /// The faces for text and for code, by name.
    Face(String),
    CodeFace(String),
    /// How the context and the quota show under the message box.
    Gauges(u8),
    Summary(bool),
    Detail(Detail),
    Expand(bool),
    Collapse(bool),
    Steps(bool),
    Reading(super::Reading),
    WaitingWords(crate::lang::waiting::Style),
    Agents(bool),
    AgentLimit(Connection, bool, Option<std::num::NonZeroU8>),
    ContextSize(Connection, huddlemux_core::context_size::Size),
    /// No sub-agents at all: whether that is over SSH, and whether it is so.
    AgentsOff(bool, bool),
    /// Who does the sub-agents of Claude Code.
    Hands(huddlemux_core::hands::Choice),
    /// Whether the summaries of this provider show.
    Thoughts(Provider, bool),
    LowQuota(bool),
    Cap(crate::cap::Cap),
    /// Menus and dialogs slide into their place.
    Motion(bool),
    /// The computer does not go to sleep while something runs.
    Awake(bool),
    /// What goes on on other computers without this one.
    Far(crate::ssh::lasting::Far),
    /// Light work is offered a cheaper model.
    Cheaper(bool),
    /// The language of the window.
    Language(crate::lang::Language),
    /// Enter sends a message, and one that is sent during an answer goes into it.
    Enter(bool),
    Direct(bool),
    Alerts(Level),
    /// The id of the editor that opens projects; empty for the first one.
    Editor(String),
    /// Whether the next run goes on where this one ends.
    Resume(bool),
    /// Whether a new chat begins in a copy of its project.
    Apart(bool),
    Outside(crate::shell::Outside),
    Keys(crate::shortcuts::Own),
    Several(Vec<Set>),
}
/// All that a page says about colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    theme: u8,
    night: u8,
    day: u8,
    paint: [Paint; 2],
    accent: u8,
    day_accent: Option<u8>,
}
impl From<Set> for Msg {
    fn from(what: Set) -> Self {
        Msg::Set(what)
    }
}

type Read = fn(&Prefs) -> Set;
const GENERAL: &[Read] = &[
    |p| Set::Language(p.language),
    |p| Set::Resume(p.resume),
    |p| Set::Alerts(p.alerts),
    |p| Set::LowQuota(p.warn_low),
    |p| Set::QuotaWarnAt(p.quota_warn_at),
    |p| Set::AutoUpdate(p.auto_update),
    |p| Set::QuotaMode(p.quota_mode),
    |p| Set::IdleMinutes(p.idle_minutes),
    |p| Set::Cap(p.cap),
    |p| Set::Awake(p.awake),
    |p| Set::Far(p.far),
    |p| Set::Cheaper(p.cheaper),
    |p| Set::Editor(p.editor.clone()),
    |p| Set::Apart(p.apart),
    |p| Set::Outside(p.outside.chosen()),
];
const LOOK: &[Read] = &[
    |p| {
        Set::Colors(Colors {
            theme: p.theme,
            night: p.night,
            day: p.day,
            paint: p.paint,
            accent: p.accent,
            day_accent: p.day_accent,
        })
    },
    |p| Set::Face(p.face.clone()),
    |p| Set::CodeFace(p.code_face.clone()),
    |p| Set::Zoom(p.zoom),
    |p| Set::Font(p.font),
    |p| Set::LineSpacing(p.line_spacing),
    |p| Set::Compact(p.compact),
    |p| Set::ChatWidth(p.chat_width),
    |p| Set::Clock(p.clock),
    |p| Set::Motion(p.motion),
    |p| Set::BoldScrollbars(p.bold_scrollbars),
    |p| Set::Simple(p.simple),
    |p| Set::Gauges(p.gauges),
];
const CHAT: &[Read] = &[
    |p| Set::Begin(Box::new(p.begin.clone())),
    |p| Set::Enter(p.enter),
    |p| Set::Direct(p.direct),
    |p| Set::BypassPolicy(p.bypass_policy),
    |p| Set::Summary(p.summary),
    |p| Set::Detail(p.detail),
    |p| Set::Expand(p.expand),
    |p| Set::Collapse(p.collapse),
    |p| Set::Steps(p.steps),
    |p| Set::Reading(p.reading),
    |p| Set::WaitingWords(p.waiting_words),
    |p| Set::Agents(p.subagents),
];
const KEYS: &[Read] = &[|p| Set::Keys(p.keys.clone())];
/// What a page sets, as it is in `p`.
fn values(tab: SettingsTab, p: &Prefs) -> Vec<Set> {
    let mut all: Vec<Set> = match tab {
        SettingsTab::General => GENERAL,
        SettingsTab::Look => LOOK,
        SettingsTab::Chat => CHAT,
        SettingsTab::Keys => KEYS,
        SettingsTab::Persona
        | SettingsTab::Copies
        | SettingsTab::Storage
        | SettingsTab::Sync
        | SettingsTab::Tools
        | SettingsTab::About => &[],
    }
    .iter()
    .map(|read| read(p))
    .collect();
    if tab == SettingsTab::Chat {
        all.extend([false, true].map(|ssh| Set::AgentsOff(ssh, p.agent_limits.off(ssh))));
        all.push(Set::Hands(p.agent_limits.hands.clone()));
        for conn in crate::platform::limits::SUPPORTED {
            for ssh in [false, true] {
                all.push(Set::AgentLimit(conn, ssh, p.agent_limits.get(conn, ssh)));
            }
        }
        for conn in crate::platform::sizes::SUPPORTED {
            all.push(Set::ContextSize(conn, p.context_sizes.get(conn)))
        }
        all.extend(Connection::providers().map(|one| Set::Thoughts(one, p.provider_enabled(one))))
    }
    all
}

impl Prefs {
    /// The values of a page that the user changed, and what they come with.
    pub(crate) fn changed(&self, tab: SettingsTab) -> (Vec<Set>, Vec<Set>) {
        values(tab, self)
            .into_iter()
            .zip(values(tab, &Self::default()))
            .filter(|(now, first)| now != first)
            .unzip()
    }
    pub(crate) fn put(&mut self, what: Set) {
        match what {
            Set::Theme(n) => {
                self.theme = n.min(crate::theme::THEMES.len() as u8 - 1);
                if self.theme > 0 {
                    self.put(Set::Half(crate::theme::is_dark(self.theme), self.theme))
                }
            }
            Set::Mode(0) => self.theme = 0,
            Set::Mode(n) => self.theme = self.half(n > 1),
            Set::Half(dark, id) => {
                let own = (1..crate::theme::THEMES.len() as u8).contains(&id);
                if !own || crate::theme::is_dark(id) != dark {
                    return;
                }
                if self.theme > 0 && crate::theme::is_dark(self.theme) == dark {
                    self.theme = id
                }
                match dark {
                    true => self.night = id,
                    false => self.day = id,
                }
                self.paint[usize::from(!dark)] = Paint::default()
            }
            Set::Paint(dark, paint) => self.paint[usize::from(!dark)] = paint,
            Set::Colors(all) => {
                (self.theme, self.night, self.day) = (all.theme, all.night, all.day);
                (self.paint, self.accent) = (all.paint, all.accent);
                self.day_accent = all.day_accent;
            }
            Set::Accent(n) => {
                self.put(Set::AccentFor(true, n));
                self.put(Set::AccentFor(false, n));
            }
            Set::AccentFor(dark, n) => {
                let n = n.min(crate::theme::ACCENTS.len() as u8 - 1);
                let day = if dark { self.accent_for(false) } else { n };
                if dark {
                    self.accent = n;
                }
                self.day_accent = (day != self.accent).then_some(day);
                self.paint[usize::from(!dark)].accent = None;
            }
            Set::BoldScrollbars(on) => self.bold_scrollbars = on,
            Set::Simple(on) => self.simple = on,
            Set::Face(name) => self.face = name,
            Set::CodeFace(name) => self.code_face = name,
            Set::Zoom(percent) => self.zoom = percent,
            Set::Font(size) => self.font = size.clamp(13, 22),
            Set::LineSpacing(n) => self.line_spacing = n.min(2),
            Set::Compact(on) => self.compact = on,
            Set::ChatWidth(n) => self.chat_width = n.min(3),
            Set::BypassPolicy(n) => self.bypass_policy = n.min(2),
            Set::Begin(begin) => self.begin = *begin,
            Set::QuotaWarnAt(n) => {
                self.quota_warn_at = if matches!(n, 0 | 75 | 85 | 90) { n } else { 85 };
                self.warn_low = self.quota_warn_at > 0;
            }
            Set::AutoUpdate(on) => self.auto_update = on,
            Set::QuotaMode(mode) => self.quota_mode = mode,
            Set::IdleMinutes(minutes) => self.idle_minutes = minutes,
            Set::Clock(on) => self.clock = on,
            Set::Gauges(n) => self.gauges = n.min(2),
            Set::Summary(on) => self.summary = on,
            Set::Detail(detail) => self.detail = detail,
            Set::Expand(on) => self.expand = on,
            Set::Collapse(on) => self.collapse = on,
            Set::Steps(on) => self.steps = on,
            Set::Reading(reading) => self.reading = reading,
            Set::WaitingWords(style) => self.waiting_words = style,
            Set::Agents(on) => self.subagents = on,
            Set::AgentLimit(conn, ssh, limit) => self.agent_limits.set(conn, ssh, limit),
            Set::ContextSize(conn, size) => self.context_sizes.set(conn, size),
            Set::AgentsOff(ssh, off) => self.agent_limits.set_off(ssh, off),
            Set::Hands(choice) => self.agent_limits.hands = choice,
            Set::Thoughts(provider, on) => self.set_provider(provider, on),
            Set::LowQuota(on) => {
                self.warn_low = on;
                if !on {
                    self.quota_warn_at = 0;
                } else if self.quota_warn_at == 0 {
                    self.quota_warn_at = 85;
                }
            }
            Set::Cap(cap) => self.cap = cap,
            Set::Motion(on) => self.motion = on,
            Set::Awake(on) => self.awake = on,
            Set::Far(far) => self.far = far,
            Set::Cheaper(on) => self.cheaper = on,
            Set::Language(language) => self.language = language,
            Set::Enter(on) => self.enter = on,
            Set::Direct(on) => self.direct = on,
            Set::Alerts(level) => self.alerts = level,
            Set::Editor(id) => self.editor = id,
            Set::Resume(on) => self.resume = on,
            Set::Apart(on) => self.apart = on,
            Set::Outside(new) => self.outside.choose(new),
            Set::Keys(own) => self.keys = own,
            Set::Several(all) => all.into_iter().for_each(|one| self.put(one)),
        }
    }
    /// How much larger the interface is drawn.
    pub(crate) fn zoomed(&self) -> f32 {
        f32::from(self.zoom) / 100.
    }
}

impl App {
    pub(crate) fn set(&mut self, what: Set) -> Task<Msg> {
        if matches!(
            what,
            Set::Mode(_) | Set::Theme(_) | Set::Colors(_) | Set::Several(_)
        ) {
            self.extra.color_target = None;
        }
        if matches!(
            what,
            Set::AccentFor(..) | Set::Accent(_) | Set::Half(..) | Set::Mode(_) | Set::Several(_)
        ) {
            self.extra.typed = None;
        }
        let before = self.prefs.clone();
        self.extra.welcome.touched |= self.welcome_open();
        self.prefs.put(what);
        let kept = match before.bypass_policy == 2 && self.prefs.bypass_policy != 2 {
            true => self.forget_full(),
            false => Task::none(),
        };
        Task::batch([self.adapt(&before), self.save(), kept])
    }
    /// The settings are others now: what goes on follows them.
    pub(crate) fn adapt(&mut self, before: &Prefs) -> Task<Msg> {
        self.begin_changed(before);
        let now = &self.prefs;
        let mut tasks = vec![];
        if now.detail != before.detail {
            for t in &mut self.tabs {
                t.chat.thinking = self.prefs.detail
            }
        }
        tasks.push(self.ssh_deeper(before));
        // What a note has told already is taken back with the leave to tell it.
        let quiet = before.outside.content && !self.prefs.outside.content;
        if self.prefs.alerts != before.alerts || quiet {
            tasks.push(self.follow_alerts())
        }
        if self.prefs.zoom != before.zoom {
            tasks.push(self.zoom(before.zoomed()))
        }
        if self.prefs.resume != before.resume {
            tasks.push(self.keep_switched())
        }
        Task::batch(tasks)
    }
    /// Gives the values of a page back, with a way to undo that.
    pub(crate) fn defaults(&mut self, tab: SettingsTab) -> Task<Msg> {
        let (now, first) = self.prefs.changed(tab);
        if first.is_empty() {
            return Task::none();
        }
        self.rekey = None;
        let words = match tab {
            SettingsTab::Keys => "Kısayollar varsayılana döndü.".into(),
            tab => format!("{} ayarları ilk haline döndü.", super::leaf(tab).title),
        };
        let toast = Toast::new(words).action("Geri al", Set::Several(now).into());
        Task::batch([self.set(Set::Several(first)), self.toast(toast)])
    }
    /// The window has just opened at the size of the interface in `prefs`.
    pub(crate) fn zoomed(&self) -> Task<Msg> {
        let zoom = self.prefs.zoomed();
        if zoom > 1. { least(zoom) } else { Task::none() }
    }
    /// The window keeps its size, so it holds more or less of the interface
    /// now. iced tells that to nobody.
    fn zoom(&mut self, before: f32) -> Task<Msg> {
        let now = self.prefs.zoomed();
        graphics::zoom(now);
        let part = before / now;
        let size = self.window_size() * part;
        Task::batch([self.update(Msg::Size(size)), least(now)])
    }
}
/// Keeps the window large enough for an interface drawn at `zoom`.
pub(crate) fn minimum_size(zoom: f32) -> Size {
    crate::titlebar::least(LEAST) * (1. / zoom.clamp(1., SHRINK))
}

#[test]
fn minimum_size_tracks_zoom_up_to_the_layout_limit() {
    assert_eq!(minimum_size(0.9).width, 760.);
    assert_eq!(minimum_size(1.25).width, 608.);
    assert_eq!(minimum_size(1.5), minimum_size(1.25));
}

fn least(zoom: f32) -> Task<Msg> {
    let size = minimum_size(zoom);
    window::oldest().and_then(move |id| window::set_min_size(id, Some(size)))
}
