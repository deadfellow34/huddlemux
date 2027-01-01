//! Local walkthrough and workspace controls. Lessons never submit a draft.
use super::{Act, App, DialogKind, Msg, Tab, Task};
use crate::{lang::say, panel::Tab as Panel, seek::plain, turn::Phase};

mod lessons;
mod workspace;
pub(super) use lessons::{LESSONS, results};
pub(crate) use workspace::{Active, Preferences};
#[cfg(test)]
mod tests;

pub(crate) const TITLE: &str = "Etkileşimli rehber";
const EDITION: &str = concat!(env!("CARGO_PKG_VERSION"), "-guide2");

pub(super) fn release(version: &str) -> &str {
    version
        .split_once('+')
        .map_or(version, |(number, _)| number)
}

#[derive(Default)]
pub struct State {
    pub(super) page: Page,
    pub(super) filter: String,
    pub(super) lesson: usize,
    /// The lesson is in view and not the list of them.
    pub(super) reads: bool,
    pub(super) choice: Option<usize>,
    pub(super) checking: bool,
    pub(super) order: Option<[Panel; Panel::ALL.len()]>,
    pub(super) local_cli: Option<Option<String>>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[default]
    Learn,
    Layout,
    Recovery,
    Health,
    News,
}

impl Page {
    pub(crate) fn message(self) -> Msg {
        event(Action::Page(self))
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Learn => "İlk adımlar",
            Self::Layout => "Pencere düzeni",
            Self::Recovery => "Yarım kalanlar",
            Self::Health => "Sürüm ve bağlantı",
            Self::News => "Yenilikler",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Code,
    Review,
    Ssh,
    Agents,
}

impl Layout {
    pub(super) const ALL: [Self; 4] = [Self::Code, Self::Review, Self::Ssh, Self::Agents];
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Review => "review",
            Self::Ssh => "ssh",
            Self::Agents => "agents",
        }
    }
    pub(crate) fn read(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == key)
    }
    pub(super) fn info(self) -> (&'static str, &'static str) {
        match self {
            Self::Code => ("Kodlama", "Solda sohbetler, sağda proje dosyaları."),
            Self::Review => ("İnceleme", "Sohbet listesi kapalı, sağda değişiklikler."),
            Self::Ssh => ("SSH", "Geniş sohbet listesi, tam boy sohbet."),
            Self::Agents => (
                "Birkaç asistan",
                "Sağda alt ajanlar ve ayrıntılar, altta arka plan işleri.",
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Page(Page),
    Search(String),
    /// Back to the list of lessons.
    Topics,
    Delivery,
    SaveLayout,
    ResetLayout,
    First(Panel),
    Lesson(usize),
    Choose(usize),
    Show(&'static str),
    Arrange(Layout),
    Simple(bool),
    Focus(u64),
    CheckCli,
    Cli(Option<String>),
    Runs,
}
pub(crate) fn delivery_lesson() -> Msg {
    event(Action::Delivery)
}
pub(super) fn event(a: Action) -> Msg {
    Act::Guide(a).into()
}
fn top() -> Task<Msg> {
    iced::widget::operation::snap_to(
        crate::dialog::BODY,
        iced::widget::scrollable::RelativeOffset::START,
    )
}

impl App {
    pub(super) fn guide_home(&mut self) -> Task<Msg> {
        self.extra.suite.guide = State {
            lesson: self.prefs.guide.lesson,
            ..State::default()
        };
        top()
    }
    pub(crate) fn guide_page(&mut self, page: Page) -> Task<Msg> {
        self.close_popup();
        self.extra.suite.hub_filter.clear();
        self.extra.suite.launcher.manage = false;
        let shown = self.tool_shown(DialogKind::Guide);
        self.extra.suite.guide.page = page;
        self.extra.suite.guide.order = None;
        if page == Page::News && self.prefs.read_news != EDITION {
            self.prefs.guide.since = std::mem::replace(&mut self.prefs.read_news, EDITION.into());
            return Task::batch([self.save(), top(), shown]);
        }
        let versions = (page == Page::Health).then(|| self.guide_act(Action::CheckCli));
        Task::batch([Some(top()), Some(shown), versions].into_iter().flatten())
    }
    pub(crate) fn guide_mode(&mut self, simple: bool) -> Task<Msg> {
        self.prefs.simple = simple;
        self.save()
    }
    pub(crate) fn workspace_layout(&mut self, l: Layout) {
        self.prefs.layout = Some(l);
        self.prefs.tab = match l {
            Layout::Code => Panel::Files,
            Layout::Review => Panel::Changes,
            _ => Panel::Details,
        };
        self.wide_left = matches!(l, Layout::Ssh | Layout::Code);
        self.left = self.width >= 990. && self.wide_left;
        self.prefs.left = if l == Layout::Ssh { 320. } else { 256. };
        self.prefs.aside = l != Layout::Ssh;
        self.right = self.prefs.aside && self.docked();
        self.panel.whole = false;
        self.panel.list = false;
        self.big = false;
        self.tasks = l == Layout::Agents;
    }
    pub(super) fn guide_act(&mut self, a: Action) -> Task<Msg> {
        let state = &mut self.extra.suite.guide;
        match a {
            Action::CheckCli if !state.checking => {
                state.checking = true;
                let dir = if self.current().ssh.is_some() {
                    Default::default()
                } else {
                    self.current().chat.cwd.clone()
                };
                super::blocking(
                    move || huddlemux_core::discovery::cli_version(&dir),
                    |v| event(Action::Cli(v)),
                )
            }
            Action::Cli(v) => {
                state.checking = false;
                state.local_cli = Some(v);
                Task::none()
            }
            Action::Page(page) => self.guide_page(page),
            Action::Topics => {
                state.reads = false;
                top()
            }
            Action::Search(s) => {
                state.filter = s;
                if !LESSONS[state.lesson].matches(&state.filter)
                    && let Some(i) = LESSONS.iter().position(|l| l.matches(&state.filter))
                {
                    state.lesson = i;
                    state.choice = None;
                }
                Task::none()
            }
            Action::Delivery => {
                state.filter.clear();
                state.reads = true;
                state.lesson = LESSONS
                    .iter()
                    .position(|l| l.command == "/recovery")
                    .unwrap_or_default();
                state.choice = None;
                self.guide_page(Page::Learn)
            }
            Action::Lesson(i) if LESSONS.get(i).is_some_and(|l| l.matches(&state.filter)) => {
                state.lesson = i;
                state.reads = true;
                state.choice = None;
                self.prefs.guide.lesson = i;
                Task::batch([self.save(), top()])
            }
            Action::Choose(i) if i < LESSONS[state.lesson].answers.len() => {
                state.choice = Some(i);
                self.prefs.guide.lesson = state.lesson;
                self.prefs.guide.done[state.lesson] = true;
                self.save()
            }
            Action::Simple(simple) => self.guide_mode(simple),
            Action::SaveLayout => self.save_workspace(),
            Action::ResetLayout => self.reset_workspace(),
            Action::First(tool) => {
                self.move_tool_first(tool);
                Task::none()
            }
            Action::Arrange(layout) => {
                self.extra.card = None;
                self.page = crate::app::Page::Chat;
                self.standard_workspace(layout);
                self.save()
            }
            Action::Focus(id) if self.tabs.iter().any(|t| t.id == id) => {
                self.extra.card = None;
                if self
                    .tabs
                    .iter()
                    .any(|t| t.id == id && !t.pending.is_empty())
                {
                    self.update(Msg::ReviewRequests(id))
                } else {
                    self.update(Msg::Focus(id))
                }
            }
            Action::Show(command) => {
                self.extra.card = None;
                self.show_chat();
                if command == "/queue" && self.current().followups.show {
                    return Task::none();
                }
                self.slash(command)
            }
            Action::Runs if self.can_open_runs() => {
                self.extra.card = None;
                self.show_chat();
                self.update(crate::ssh::remote_runs())
            }
            _ => Task::none(),
        }
    }
}

pub(super) fn reasons(t: &Tab) -> Vec<&'static str> {
    let mut found = Vec::new();
    if let Some(s) = &t.ssh {
        if s.unsure || s.uncertain || s.delivery.queue_uncertain() || s.delivery.needs_recovery() {
            found.push("Mesajın ulaştığı belli değil");
        } else if s.delivery.awaiting_receipt() || s.delivery.queue_pending() {
            found.push("Mesajın ulaşması bekleniyor");
        }
        if s.lost {
            found.push("Bağlantı kesildi");
        }
    }
    if t.waiting() {
        found.push("Onay bekliyor");
    }
    if t.held.is_some() {
        found.push("Bekleyen bir işlem var");
    }
    if !t.followups.saved_rows().is_empty() {
        found.push("Sırada mesaj var");
    }
    if !t.draft.is_empty() || t.laden() {
        found.push("Gönderilmemiş mesaj");
    }
    if !t.busy {
        match t
            .docs
            .last()
            .and_then(|d| d.attempt.as_ref())
            .map(|a| a.status)
        {
            Some(Phase::Interrupted | Phase::Stopped) => found.push("Yanıt yarım kaldı"),
            Some(Phase::Failed) => found.push("Yanıt hata verdi"),
            _ if !t.error.is_empty() => found.push("Hata var"),
            _ => {}
        }
    }
    found
}

impl App {
    pub(super) fn can_open_runs(&self) -> bool {
        self.current().ssh.as_ref().is_some_and(|s| !s.lost)
            && self
                .ssh_link()
                .is_some_and(|l| l.write && !l.pipe.closed() && l.knows("persistent-v1"))
    }
}

pub(super) fn skipped(
    since: &str,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let base = since.split(['-', '+']).next().unwrap_or_default();
    let seen = super::release::version(base);
    [
        (
            "0.21.0",
            "Sıradaki mesajı düzenlerken görsel ekleyebilirsin.",
            "Yanıta mesaj ve ek iletmek iyileştirildi.",
        ),
        (
            "0.18.0",
            "Ortak artık Huddlemux. Eski ortak komutu çalışmaya devam eder.",
            "Uzak kotalar salt okunur bağlantıda da görünür. Dosyalı mesajlar sıraya girer.",
        ),
        (
            "0.17.0",
            "Sohbetleri sabitleyebilir, terminal kabuğunu ve uygulama dilini seçebilirsin.",
            "Uzak sohbetlerin sabitleme ve arşiv bilgilerini uzak bilgisayar saklar.",
        ),
        (
            "0.16.1",
            "Başka bir pencerede yazınca boşta kalan pencere sohbeti bırakır.",
            "Terminalde açık bir oturumu Burada devam et ile devralabilirsin.",
        ),
        (
            "0.16.0",
            "Ayarlar üzerinden sohbet ve günlük harcama sınırlarını seçebilirsin.",
            "Uzak projeler harcama sınırına dahildir.",
        ),
    ]
    .into_iter()
    .filter(move |(version, _, _)| super::release::version(version) > seen)
}
