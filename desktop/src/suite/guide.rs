//! Local walkthrough and workspace controls. Lessons never submit a draft.
use super::{
    Act, App, Card, Dialog, DialogKind, El, Ink, Look, Msg, Tab, Task, extra, field, glyph, press,
    press_small, searching, small,
};
use crate::{kit::heading, lang::say, panel::Tab as Panel, seek::plain, turn::Phase, view::cut};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, column, row, space},
};

mod lessons;
mod workspace;
use lessons::LESSONS;
pub(crate) use workspace::{Active, Preferences};
#[cfg(test)]
mod tests;

pub(crate) const TITLE: &str = "Etkileşimli rehber";
const EDITION: &str = concat!(env!("CARGO_PKG_VERSION"), "-guide2");

fn release(version: &str) -> &str {
    version
        .split_once('+')
        .map_or(version, |(number, _)| number)
}

#[derive(Default)]
pub struct State {
    page: Page,
    filter: String,
    lesson: usize,
    topics: bool,
    choice: Option<usize>,
    checking: bool,
    order: Option<[Panel; Panel::ALL.len()]>,
    local_cli: Option<Option<String>>,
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
    fn title(self) -> &'static str {
        match self {
            Self::Learn => "Rehber",
            Self::Layout => "Düzen",
            Self::Recovery => "Kurtarma",
            Self::Health => "Bağlantı",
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
    const ALL: [Self; 4] = [Self::Code, Self::Review, Self::Ssh, Self::Agents];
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
    fn info(self) -> (&'static str, &'static str) {
        match self {
            Self::Code => ("Kodlama", "Solda sohbetler, sağda proje dosyaları."),
            Self::Review => (
                "İnceleme",
                "Sohbet listesini kapatıp değişikliklere yer açar.",
            ),
            Self::Ssh => (
                "SSH",
                "Bağlantıları görmek için geniş sohbet listesi ve tam boy sohbet.",
            ),
            Self::Agents => ("Çoklu ajan", "Sağda ajan ayrıntıları, altta görevler."),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Page(Page),
    Search(String),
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
fn event(a: Action) -> Msg {
    Act::Guide(a).into()
}
fn button<'a>(title: impl Into<String>, on: bool, msg: Msg) -> El<'a> {
    press_small(
        title,
        if on { Look::Primary } else { Look::Outline },
        Some(msg),
    )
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
        self.extra.card = Some(Card::Suite(DialogKind::Guide));
        self.extra.suite.guide.page = page;
        self.extra.suite.guide.order = None;
        if page == Page::News && self.prefs.read_news != EDITION {
            self.prefs.guide.since = std::mem::replace(&mut self.prefs.read_news, EDITION.into());
            return Task::batch([self.save(), top()]);
        }
        top()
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
                state.topics = !state.topics;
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
                state.topics = false;
                state.lesson = LESSONS
                    .iter()
                    .position(|l| l.command == "/recovery")
                    .unwrap_or_default();
                state.choice = None;
                self.guide_page(Page::Learn)
            }
            Action::Lesson(i) if LESSONS.get(i).is_some_and(|l| l.matches(&state.filter)) => {
                state.lesson = i;
                state.topics = false;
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
                self.update(Msg::Focus(id))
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
    pub(super) fn guide_card(&self, c: Ink) -> El<'_> {
        let page = self.extra.suite.guide.page;
        let mut tabs = row![].spacing(5);
        for p in [
            Page::Learn,
            Page::Layout,
            Page::Recovery,
            Page::Health,
            Page::News,
        ] {
            let caption = if p == Page::News && self.prefs.read_news != EDITION {
                format!("{} •", say(p.title()))
            } else {
                say(p.title()).into_owned()
            };
            tabs = tabs.push(button(caption, p == page, p.message()));
        }
        let body = match page {
            Page::Learn => self.lessons(c),
            Page::Layout => self.layouts(c),
            Page::Recovery => self.recovery(c),
            Page::Health => self.health(c),
            Page::News => self.changes_guide(c),
        };
        let leave = extra::Act::Leave;
        self.dialog(
            Dialog {
                sign: glyph("info", c.fg, 18.),
                title: super::DialogKind::Guide.title().into(),
                body: column![tabs.wrap(), body].spacing(16),
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(leave.into()))
                ],
                width: 700.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    fn layouts(&self, c: Ink) -> Column<'_, Msg> {
        let simple = self.prefs.simple;
        let mut body=column![
            heading("Çalışma alanı düzeni",c),
            row![button("Sade arayüz",simple,event(Action::Simple(true))),button("Uzman arayüzü",!simple,event(Action::Simple(false)))].spacing(6).wrap(),
            small("Sade görünümde çaba, dikte ve plan için /effort, /voice ve /plan kullan. Etkin izinler her zaman görünür." ,c.muted),
            small("Düzeni seçtiğinde uygulanır ve hatırlanır. Dar pencerelerde panelleri elle açabilirsin. Proje yoksa ayrıntılar gösterilir." ,c.muted)
        ].spacing(12);
        for layout in Layout::ALL {
            let (title, detail) = layout.info();
            body = body.push(
                row![
                    button(
                        title,
                        self.prefs.layout == Some(layout),
                        event(Action::Arrange(layout))
                    ),
                    small(detail, c.fg)
                ]
                .align_y(Center)
                .spacing(12),
            );
        }
        self.custom_layout(body, c)
    }
}

fn reasons(t: &Tab) -> Vec<&'static str> {
    let mut found = Vec::new();
    if let Some(s) = &t.ssh {
        if s.unsure || s.uncertain || s.delivery.queue_uncertain() || s.delivery.needs_recovery() {
            found.push("Teslimi kontrol et");
        } else if s.delivery.awaiting_receipt() || s.delivery.queue_pending() {
            found.push("Teslim onayı bekleniyor");
        }
        if s.lost {
            found.push("Bağlantı kesildi");
        }
    }
    if t.waiting() {
        found.push("Onay bekliyor");
    }
    if t.held.is_some() {
        found.push("Bekleyen işlem");
    }
    if !t.followups.saved_rows().is_empty() {
        found.push("Sırada mesaj var");
    }
    if !t.draft.is_empty() || t.laden() {
        found.push("Taslak");
    }
    if !t.busy {
        match t
            .docs
            .last()
            .and_then(|d| d.attempt.as_ref())
            .map(|a| a.status)
        {
            Some(Phase::Interrupted | Phase::Stopped) => found.push("Yarım kalan yanıt"),
            Some(Phase::Failed) => found.push("Başarısız yanıt"),
            _ if !t.error.is_empty() => found.push("Sohbet hatası"),
            _ => {}
        }
    }
    found
}

impl App {
    fn recovery(&self, c: Ink) -> Column<'_, Msg> {
        let mut body=column![
            heading("Oturum kurtarma merkezi",c),
            small("Açık ve geri yüklenen sohbetleri denetler. Tekrar göndermeden önce uzak geçmişi ve sırayı karşılaştır.",c.muted)
        ].spacing(12);
        let mut any = false;
        for t in &self.tabs {
            let issues = reasons(t);
            if issues.is_empty() {
                continue;
            }
            any = true;
            let flags = issues
                .into_iter()
                .map(|s| say(s))
                .collect::<Vec<_>>()
                .join(" · ");
            let name = format!(
                "{} · {} · {}",
                if t.ssh.is_some() { "SSH" } else { "⌂" },
                t.chat.connection.label(),
                cut(&t.title, 44)
            );
            body = body.push(
                row![
                    column![small(name, c.fg), small(flags, c.gold)]
                        .spacing(3)
                        .width(Fill),
                    button("Sohbete git", false, event(Action::Focus(t.id)))
                ]
                .spacing(10)
                .align_y(Center),
            );
        }
        if !any {
            body = body.push(small("Açık sohbetlerde bekleyen bir işlem yok.", c.muted));
        }
        body = body.push(
            row![
                button("Gelen kutusu", false, event(Action::Show("/inbox"))),
                button(
                    DialogKind::Pipeline.title(),
                    false,
                    event(Action::Show("/pipeline"))
                ),
                button(
                    "Cihazlar arası devam",
                    false,
                    event(Action::Show("/continuity"))
                )
            ]
            .spacing(6)
            .wrap(),
        );
        if self.can_open_runs() {
            body = body.push(button("Uzak görevler", false, event(Action::Runs)));
        }
        body
    }

    fn can_open_runs(&self) -> bool {
        self.current().ssh.as_ref().is_some_and(|s| !s.lost)
            && self
                .ssh_link()
                .is_some_and(|l| l.write && !l.pipe.closed() && l.knows("persistent-v1"))
    }

    fn health(&self, c: Ink) -> Column<'_, Msg> {
        let state = &self.extra.suite.guide;
        let local = state.local_cli.as_ref().and_then(|v| v.as_deref());
        let status = match &state.local_cli {
            Some(None) => say("Sürüm doğrulanamadı").into_owned(),
            Some(Some(v)) => v.clone(),
            None => "—".into(),
        };
        let mut body = column![
            heading("Bağlantı sağlığı", c),
            small(
                format!(
                    "{} · {}",
                    say("Yerel Huddlemux motoru"),
                    huddlemux_core::BUILD_VERSION
                ),
                c.fg
            ),
            small(
                "Son bağlantı bilgileri kullanılır. Yeni bir SSH oturumu açılmaz.",
                c.muted
            ),
            row![
                small(format!("{} · {status}", say("Yerel CLI")), c.fg),
                press_small(
                    if state.checking {
                        "Denetleniyor…"
                    } else {
                        "Yerel CLI sürümünü denetle"
                    },
                    Look::Outline,
                    (!state.checking).then(|| event(Action::CheckCli))
                )
            ]
            .spacing(10)
            .align_y(Center)
            .wrap()
        ]
        .spacing(10);
        let Some(link) = self.ssh_link() else {
            return body
                .push(small(
                    if self.current().ssh.is_some() {
                        "SSH bağlantısı kapalı."
                    } else {
                        "Uzak sürümü karşılaştırmak için bir SSH sohbeti aç."
                    },
                    c.gold,
                ))
                .push(button("Bağlantılar", false, event(Action::Show("/doctor"))));
        };
        let stale = link.pipe.closed() || self.current().ssh.as_ref().is_some_and(|s| s.lost);
        let status = if stale {
            "Çevrimdışı · son bilgiler"
        } else if link.write {
            "Yazma açık"
        } else {
            "Salt okunur"
        };
        body = body
            .push(heading(cut(&link.profile.name, 60), c))
            .push(small(status, if stale { c.gold } else { c.fg }));
        let ver = if link.version.is_empty() {
            say("Bilinmiyor").into_owned()
        } else {
            link.version.clone()
        };
        body = body.push(small(format!("{} · {ver}", say("Uzak CLI")), c.fg));
        if !link.version.is_empty()
            && (release(&link.version) != release(huddlemux_core::BUILD_VERSION)
                || local.is_some_and(|v| release(v) != release(&link.version)))
        {
            body=body.push(small("Sürümler farklı. Kullanacağın özelliğin iki tarafta da desteklendiğini kontrol et.",c.gold));
        }
        let latency = self
            .ssh_latency_ms()
            .map(|ms| format!("{ms} ms"))
            .unwrap_or_else(|| "—".into());
        body = body.push(small(
            format!("{} · {latency}", say("Son yanıt süresi")),
            c.muted,
        ));
        if let Some((queue, response, at)) = link.pipe.timing() {
            body = body.push(small(
                format!(
                    "{} {queue} ms · {} {response} ms · {} {}",
                    say("İstemci sırası"),
                    say("Uzak yanıt"),
                    say("Son örnek"),
                    huddlemux_core::time::clock(at)
                ),
                c.muted,
            ));
        }
        for (flag, title) in [
            ("delivery-v1", "Teslim takibi"),
            ("queue-claims-v1", "Korumalı sıra"),
            ("queue-handoff-v1", "Sıra aktarımı"),
            ("persistent-v1", "Kalıcı oturumlar"),
            ("steer", "Canlı yönlendirme"),
            (
                huddlemux_core::remote::bridge::STEER_IMAGES,
                "Görselle yönlendirme",
            ),
            ("history-v1", DialogKind::History.title()),
            ("continuity-v1", DialogKind::Continuity.title()),
        ] {
            let ok = link.knows(flag);
            body = body.push(row![
                small(title, c.fg),
                space().width(Fill),
                small(
                    if ok { "Destekleniyor" } else { "Bildirilmedi" },
                    if ok { c.mint } else { c.gold }
                )
            ]);
        }
        body.push(button("Bağlantılar", false, event(Action::Show("/doctor"))))
    }
    fn changes_guide(&self, c: Ink) -> Column<'_, Msg> {
        let mut body = column![heading(
            format!("Huddlemux · {}", env!("CARGO_PKG_VERSION")),
            c
        )]
        .spacing(12);
        for (command, summary) in [
            (
                "/recovery",
                "Yarım kalan yanıtlar, bekleyen taslaklar ve teslim sorunları tek listede.",
            ),
            (
                "/layout",
                "Dört çalışma düzeni ile sade ve uzman görünümü arasında geçiş yap.",
            ),
            (
                "/xray",
                "Göndermeden önce hangi metinlerin yer kapladığını gör.",
            ),
            (
                "/connect",
                "Asistan değiştirirken bekleyen sırayı nereye bırakacağını seç.",
            ),
            (
                "/status",
                "Alt ajanları takip et ve olağan dışı token hızını incele.",
            ),
            ("/guide", "Yeni komutları keşfet ve örnekler üzerinde dene."),
        ] {
            body = body.push(
                row![
                    button(command, false, event(Action::Show(command))),
                    small(summary, c.fg)
                ]
                .spacing(12)
                .align_y(Center),
            );
        }
        body = body.push(small(
            "Varsayılan veri klasörü ~/.huddlemux oldu. Eski ~/.ortak verileri korunur.",
            c.fg,
        ));
        let since = &self.prefs.guide.since;
        for (version, summary, _) in skipped(since) {
            body = body.push(small(format!("{version} · {}", say(summary)), c.fg));
        }
        body = body
            .push(heading("Yalnızca SSH", c))
            .push(small(
                "Teslim belirsizse gönderim durur. Yeni özellikler için uzak CLI’yi de güncelle.",
                c.fg,
            ))
            .push(
                row![
                    button("/health", false, event(Action::Show("/health"))),
                    small(
                        "SSH desteğini ve iki taraftaki sürümleri karşılaştır.",
                        c.fg
                    )
                ]
                .spacing(12)
                .align_y(Center),
            );
        for (version, _, summary) in skipped(since) {
            body = body.push(small(format!("{version} · {}", say(summary)), c.fg));
        }
        body
    }
}

fn skipped(since: &str) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let base = since.split(['-', '+']).next().unwrap_or_default();
    let seen = super::release::version(base);
    [
        (
            "0.21.0",
            "Sıradaki mesajı düzenlerken görsel ekleyebilirsin.",
            "Canlı yönlendirme ve ek iletimi iyileştirildi.",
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
