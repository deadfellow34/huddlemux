//! The menus that open over the message box: commands, models, effort and
//! mode. They all stand on its top edge, so they never cover its buttons.
use crate::{
    app::{App, Menu, Msg, Page, SettingsTab},
    busy_line::tokens,
    fit::fit,
    header::HEADER_H,
    kit::{badge, field, mark, scroll, scroll_beside, searching, switch},
    layer::pointed,
    navigation::card,
    preferences::{DEPTH, Depth},
    seek::plain,
    theme::{Ink, control, weight},
    view::{El, glyph, icon, line, pays, small},
    worker::Command,
};
use huddlemux_core::{
    catalog::{self, ULTRACODE},
    chat::Chat,
    connection::Connection,
    failure::Kind,
    model::Provider,
};
use iced::{
    Alignment::Center,
    Length::{Fill, Shrink},
    Padding, Task,
    event::Status,
    font::Weight,
    keyboard::{Event::KeyPressed, Key, key::Named},
    widget::{Column, button, column, container, operation, responsive, row, scrollable, space},
};
use std::borrow::Cow;

/// Height of a row, of one with a sentence below its title, and of the heading over a
/// group of rows.
const ROW: f32 = 32.;
const TALL: f32 = 46.;
const HEAD: f32 = 28.;
/// Room between a menu and the parts over and under it, and to the edge of
/// the window.
const GAP: f32 = 6.;
const EDGE: f32 = 12.;
/// Most of a title that has a note beside it.
const TITLE: f32 = 300.;
/// Width of the menu whose rows explain themselves.
const MODES: f32 = 500.;
/// What ultracode does.
const ABOUT: &str = "İşi ajanlara böler, daha çok kota harcar";

/// The drawing in front of a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    Mark(Provider),
    Icon(&'static str),
}
/// One row of a menu.
#[derive(Clone, Debug)]
pub struct Choice {
    pub title: String,
    /// Beside the title, and at the end of the row.
    pub note: String,
    pub hint: String,
    /// Below the title, on one line.
    pub about: Cow<'static, str>,
    pub msg: Msg,
    /// In use now.
    pub on: bool,
    /// Turned on and off beside the other rows. The menu stays open for it.
    pub switch: bool,
    /// Cannot be chosen; the hint says why.
    pub off: bool,
    pub sign: Option<Sign>,
    /// Heading over this row.
    pub head: String,
}
impl Choice {
    pub fn new(title: impl Into<String>, msg: Msg) -> Self {
        Self {
            title: title.into(),
            note: String::new(),
            hint: String::new(),
            about: Cow::Borrowed(""),
            msg,
            on: false,
            switch: false,
            off: false,
            sign: None,
            head: String::new(),
        }
    }
    /// A model by the name people use, and what tells it from the others.
    pub(crate) fn model(id: &str) -> Self {
        let title = crate::titles::model(id);
        let hint = match () {
            _ if catalog::newest(id) => "Her zaman en yenisi",
            // The complete name finds the model too, and a command takes it.
            _ if title.to_lowercase() != id => id,
            _ => "",
        };
        Self::new(title, Msg::Pick("model".into(), id.into())).hint(hint)
    }
    /// The model is left to the assistant.
    pub(crate) fn no_model() -> Self {
        Self::new("Otomatik", Msg::Pick("model".into(), "auto".into()))
            .hint("Asistanın varsayılanı")
    }
    /// An effort level, with the provider's own word for it when that differs.
    pub fn effort(level: &str) -> Self {
        let name = effort_name(level);
        let hint = match level {
            "auto" => "Modelin varsayılanı",
            _ if name.eq_ignore_ascii_case(level)
                || crate::lang::say(&name).eq_ignore_ascii_case(level) =>
            {
                ""
            }
            _ => level,
        }
        .to_owned();
        Self::new(name, Msg::Pick("effort".into(), level.into())).hint(hint)
    }
    /// The rows of an effort menu: the levels, and ultracode beside them. `both` says
    /// that they go together, an older SSH host takes only one of them.
    pub(crate) fn efforts<'a>(
        levels: impl Iterator<Item = &'a str>,
        now: Option<&str>,
        both: bool,
    ) -> Vec<Self> {
        let (level, ultra) = match both {
            true => now.map_or((None, false), catalog::parts),
            false => (now, false),
        };
        fn word(level: Option<&str>, ultra: bool) -> String {
            catalog::join(level, ultra).unwrap_or_else(|| "auto".into())
        }
        let mut rows = vec![Self::effort("auto").on(level.is_none())];
        let mut offered = false;
        for one in levels {
            if both && one == ULTRACODE {
                offered = true;
                continue;
            }
            rows.push(Self::effort(one).on(level == Some(one)))
        }
        for row in &mut rows {
            let Msg::Pick(_, value) = &mut row.msg else {
                continue;
            };
            let own = std::mem::take(value);
            *value = word(Some(own.as_str()).filter(|v| *v != "auto"), ultra)
        }
        if offered {
            let msg = Msg::Pick("effort".into(), word(level, !ultra));
            let mut row = Self::new(effort_name(ULTRACODE), msg)
                .about(ABOUT)
                .on(ultra);
            (row.switch, row.head) = (true, "Her düzeyle birlikte".into());
            rows.push(row)
        }
        rows
    }
    /// The id a row picks.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn id(&self) -> &str {
        match &self.msg {
            Msg::Pick(_, id) => id,
            _ => "",
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    pub(crate) fn about(mut self, about: impl Into<Cow<'static, str>>) -> Self {
        self.about = about.into();
        self
    }
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub(crate) fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
    pub(crate) fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    fn row(&self) -> f32 {
        if self.about.is_empty() { ROW } else { TALL }
    }
    fn height(&self) -> f32 {
        self.row() + if self.head.is_empty() { 0. } else { HEAD }
    }
}
/// Puts a heading over the first row.
pub(crate) fn under(head: impl Into<String>, mut rows: Vec<Choice>) -> Vec<Choice> {
    if let Some(first) = rows.first_mut() {
        first.head = head.into()
    }
    rows
}

/// What an effort level is called. A level without a Turkish name is the name
/// of a product feature and stays as it is.
pub fn effort_name(level: &str) -> String {
    if let (Some(level), true) = catalog::parts(level) {
        return format!("{} + {ULTRACODE}", effort_name(level));
    }
    match level {
        "" | "auto" => "Otomatik",
        "none" => "Kapalı",
        "minimal" => "En düşük",
        "low" => "Düşük",
        "medium" => "Orta",
        "high" => "Yüksek",
        "xhigh" => "Çok yüksek",
        "max" => "En yüksek",
        other => {
            let mut rest = other.chars();
            let first = rest.next().map(|c| c.to_ascii_uppercase());
            return first.into_iter().chain(rest).collect();
        }
    }
    .into()
}

impl App {
    /// The rows of the open menu, or of the list a typed "/" opens.
    pub(crate) fn picker(&self) -> Option<Vec<Choice>> {
        let t = self.current();
        if t.approval.is_some() || self.page != Page::Chat || self.request_hides_composer() {
            return None;
        }
        let mut rows = match self.menu {
            Some(Menu::Add) => self.additions(),
            Some(Menu::Commands) => self.commands("/"),
            None if self.hushed => return None,
            None if self.mention.is_some() => return self.mentions(),
            None => {
                let typed = t.draft.line(0).filter(|_| t.draft.line_count() == 1)?;
                if !t.slash() {
                    return None;
                }
                let rows = self.commands(&typed.text);
                if rows.is_empty() {
                    return None;
                }
                rows
            }
            Some(Menu::Providers) => Connection::ALL
                .iter()
                .map(|&conn| provider(conn).on(conn == t.chat.connection))
                .collect(),
            Some(Menu::Detail) => self.details(),
            Some(Menu::Place) => self.place_rows(),
            Some(Menu::Drafts) => self.draft_rows(),
            Some(Menu::AgentLimit | Menu::CustomLimit) => self.limit_rows(),
            Some(m @ (Menu::Model | Menu::Effort | Menu::Mode)) => self.options(m),
        };
        if t.ssh.is_some() {
            rows.retain(|r| !matches!(r.msg, Msg::Switch(conn) if !self.ssh_installed(conn)))
        }
        if matches!(self.menu, Some(Menu::Model | Menu::Providers)) {
            let blocker = self.switch_blocker();
            for row in &mut rows {
                if let Msg::Switch(to) = row.msg {
                    if to != t.chat.connection
                        && let Some(reason) = blocker
                    {
                        row.off = true;
                        row.about = Cow::Borrowed(reason);
                        row.hint.clear();
                    }
                    if !t.docs.is_empty() || !t.followups.saved_rows().is_empty() {
                        row.msg = Msg::Transfer(t.id, crate::transfer::Act::Continue(to));
                    }
                }
            }
            let q = plain(&t.model_query);
            let own = plain(t.chat.connection.label()).contains(&q);
            rows.retain(|r| {
                plain(&r.title).contains(&q)
                    || plain(&crate::lang::say(&r.title)).contains(&q)
                    || plain(&r.hint).contains(&q)
                    || own && matches!(r.msg, Msg::Pick(..))
            });
        }
        Some(rows)
    }
    fn details(&self) -> Vec<Choice> {
        let t = self.current();
        let conn = t.chat.connection;
        let p = &self.prefs;
        let now = Depth::of(p);
        let level = |one: Depth| {
            let row = Choice::new(one.title(), one.set(p).into());
            row.about(one.hint()).on(one == now)
        };
        let mut rows: Vec<_> = Depth::ALL.map(level).into();
        if now != Depth::Off {
            let (word, value) = match p.provider_enabled(conn.provider()) {
                true => ("gizle", "off"),
                false => ("göster", "on"),
            };
            let title = format!("{} özetini {word}", short(conn));
            rows.push(Choice::new(
                title,
                Msg::Pick("thinking".into(), value.into()),
            ));
        }
        let page = Msg::Preferences(SettingsTab::Chat);
        rows.push(Choice::new("Tüm görünüm ayarları", page));
        rows
    }
    fn options(&self, menu: Menu) -> Vec<Choice> {
        let t = self.current();
        let conn = t.chat.connection;
        let chat = t.next_chat();
        let mut rows = if menu == Menu::Mode && t.governed() {
            let mut rows = self.mode_rows();
            if conn.profile().is_some() {
                let head = format!("{} çalışma modu", short(conn));
                rows.extend(under(head, self.reported(menu)))
            }
            rows
        } else if conn.profile().is_some() {
            self.reported(menu)
        } else if t.ssh.is_some() && menu != Menu::Mode {
            self.ssh_models()
        } else {
            match menu {
                Menu::Model => self.models(&chat),
                Menu::Effort => self.levels(&chat),
                _ => vec![],
            }
        };
        if menu == Menu::Effort
            && conn.profile().is_none()
            && let Some(auto) = rows.first_mut()
        {
            let level = if auto.on {
                self.effort_level()
            } else if t.ssh.is_some() {
                self.ssh_default_effort(t)
            } else {
                let mut default_chat = chat.clone();
                default_chat.effort = None;
                Some(self.library.catalog.current(&default_chat).default)
            };
            auto.hint = match level.as_deref().and_then(|v| catalog::parts(v).0) {
                Some(value) if auto.on => format!("Şu an {}", effort_name(value).to_lowercase()),
                Some(value) => effort_name(value),
                None => "Düzey bildirilmedi".into(),
            };
        }
        if menu == Menu::Model {
            rows = under(format!("{} modelleri", short(conn)), rows);
            for row in &mut rows {
                row.sign = Some(Sign::Mark(conn.provider()))
            }
            rows.extend(self.account_rows());
            let others = Connection::ALL.iter().filter(|&&v| v != conn);
            let head = if t.docs.is_empty() {
                "Diğer asistanlar"
            } else {
                "Sohbeti başka asistanla sürdür"
            };
            rows.extend(under(head, others.map(|&v| provider(v)).collect()));
        }
        rows
    }
    pub(super) fn models(&self, chat: &Chat) -> Vec<Choice> {
        let t = self.current();
        let catalog = &self.library.catalog;
        // Attempts do not identify an account. Never turn a historical
        // refusal into a ban on the current account.
        let denied = |id: &str| {
            let Some(last) = t
                .docs
                .iter()
                .rev()
                .filter_map(|d| d.attempt.as_ref())
                .find(|a| a.connection == chat.connection && a.model == id)
            else {
                return false;
            };
            let Some(failure) = last.failure.as_ref().filter(|f| f.kind == Kind::Model) else {
                return false;
            };
            let age = last.end.unwrap_or(last.start).elapsed().as_secs();
            let now = huddlemux_core::time::now();
            age < failure.retry_after.unwrap_or(300)
                && !self.usage.report.cards.iter().any(|card| {
                    card.provider == chat.connection.provider()
                        && (card.models.is_empty() || card.models.iter().any(|model| model == id))
                        && last.ended.is_some_and(|end| {
                            card.at > end
                                || card
                                    .windows
                                    .iter()
                                    .any(|w| w.reset.is_some_and(|r| r > end && r <= now))
                        })
                })
        };
        let auto = Choice::no_model().on(chat.model.is_none());
        let models = catalog.models(chat).into_iter().map(|m| {
            let off = denied(&m.id);
            let window = m.window.map(|n| format!("{} bağlam", tokens(n)));
            let row = Choice::model(&m.id);
            let about = Some(row.hint.clone()).filter(|hint| !hint.is_empty());
            let hint = match off {
                true => "Son denemede erişim yoktu · yeniden dene".into(),
                false => about
                    .into_iter()
                    .chain(window)
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            row.hint(hint).on(chat.model.as_ref() == Some(&m.id))
        });
        std::iter::once(auto).chain(models).collect()
    }
    /// Automatic, then what the model of `chat` offers.
    fn levels(&self, chat: &Chat) -> Vec<Choice> {
        let model = self.library.catalog.current(chat);
        // A model without levels has nothing to choose.
        if model.levels.is_empty() {
            return vec![];
        }
        let levels = model.levels.iter().map(String::as_str);
        Choice::efforts(levels, chat.effort.as_deref(), true)
    }
    /// The options an ACP agent reports about itself.
    fn reported(&self, menu: Menu) -> Vec<Choice> {
        let t = self.current();
        let (key, list) = match menu {
            Menu::Model => ("model", &t.options.model),
            Menu::Mode => ("mode", &t.options.mode),
            _ => ("effort", &t.options.effort),
        };
        let cold = !t.options_ready || (t.ssh.is_none() && t.worker.is_none());
        let load = (cold && !t.busy).then(|| {
            let msg = Msg::Start(Command::Open(t.chat.remote.is_some() && t.docs.is_empty()));
            let label = if list.items.is_empty() {
                "Seçenekleri asistandan yükle"
            } else {
                "Seçenekleri yenile"
            };
            Choice::new(label, msg)
        });
        let current = t.picked(key).unwrap_or(&list.current);
        let items = list.items.iter().map(|(id, title)| {
            Choice::new(title.clone(), Msg::Pick(key.into(), id.clone()))
                .hint(if id == title { "" } else { id })
                .on(id == current)
        });
        items.chain(load).collect()
    }
    /// The row Enter takes, unless a whole command was typed.
    pub(crate) fn chosen(&self) -> Option<Msg> {
        let rows = self.picker()?;
        if self.menu.is_none() && self.cursor.is_none() {
            let typed = self.current().draft.text();
            if self.mention.is_none() && self.whole(&typed) {
                return None;
            }
        }
        let row = rows.get(self.highlighted(&rows))?;
        (!row.off).then(|| row.msg.clone())
    }
    fn highlighted(&self, rows: &[Choice]) -> usize {
        let on = || rows.iter().position(|r| r.on && !r.switch && !r.off);
        // A row above may only say why something is missing.
        let first = || rows.iter().position(|r| !r.off);
        self.cursor
            .filter(|&i| {
                rows.get(i)
                    .is_some_and(|r| self.mention.is_some() || !r.off)
            })
            .or_else(on)
            .or_else(first)
            .unwrap_or(0)
    }
    /// Moves the highlight and keeps it in view.
    pub(crate) fn navigate(&mut self, down: bool) -> Task<Msg> {
        let Some(rows) = self.picker().filter(|rows| !rows.is_empty()) else {
            return Task::none();
        };
        let (n, i) = (rows.len(), self.highlighted(&rows));
        let Some(index) = (1..=n)
            .map(|step| {
                if down {
                    (i + step) % n
                } else {
                    (i + n - step) % n
                }
            })
            .find(|&index| self.mention.is_some() || !rows[index].off)
        else {
            self.cursor = None;
            return Task::none();
        };
        self.cursor = Some(index);
        let above: f32 = rows[..index].iter().map(Choice::height).sum();
        let y = (above - 2. * ROW).max(0.);
        operation::scroll_to("choices", scrollable::AbsoluteOffset { x: 0., y })
    }

    pub fn choices(&self, c: Ink) -> Option<El<'_>> {
        let rows = self.picker()?;
        // After a monitor or DPI change, the last resize event may describe
        // a different page than the one containing the measured composer.
        Some(responsive(move |area| self.choice_menu(c, &rows, area)).into())
    }

    fn choice_menu(&self, c: Ink, rows: &[Choice], area: iced::Size) -> El<'_> {
        let t = self.current();
        let search = matches!(self.menu, Some(Menu::Model | Menu::Providers));
        let custom = self.menu == Some(Menu::CustomLimit);
        let title = match self.menu {
            // Two questions, and each row that begins one says it.
            Some(Menu::AgentLimit) if self.can_lend() => "",
            Some(Menu::AgentLimit | Menu::CustomLimit) => super::limits::MOST,
            Some(Menu::Effort) => "Çaba düzeyi",
            Some(Menu::Mode) => t.mode_name(),
            Some(Menu::Detail) => DEPTH,
            Some(Menu::Place) => "Nerede çalışsın?",
            Some(Menu::Drafts) => "Kenardaki taslaklar",
            _ => "",
        };
        let at = self.highlighted(rows);
        let tall: f32 = rows.iter().map(Choice::height).sum();
        let mut list = Column::new().width(Fill);
        if rows.is_empty() {
            let words = match self.menu {
                Some(Menu::Effort) if t.busy => "Çaba seçenekleri bekleniyor…",
                Some(Menu::Effort) if t.options_ready => {
                    "Asistan bu model için çaba düzeyi bildirmedi."
                }
                Some(Menu::Mode) if t.ssh.is_some() => {
                    "İzinleri uzak bilgisayardaki ayarlar belirler."
                }
                Some(Menu::Mode) => "Bu sohbette araç çalışmaz, izin de gerekmez.",
                _ => "Eşleşen seçenek yok.",
            };
            list = list.push(container(small(words, c.muted)).padding(12))
        }
        for (i, choice) in rows.iter().cloned().enumerate() {
            if !choice.head.is_empty() {
                if i > 0 {
                    list = list.push(line(c))
                }
                list = list.push(
                    container(small(choice.head.clone(), c.muted))
                        .padding([0, 8])
                        .center_y(HEAD - if i > 0 { 1. } else { 0. }),
                )
            }
            let on = i == at;
            let over = (!on && !choice.off).then_some(Msg::Over(i));
            list = list.push(pointed(choice_row(choice, on, c), over))
        }
        // Without its bounds yet, the box is somewhere near the bottom.
        let b = self.in_page(t.composer_bounds);
        let top = if b.height > 0. {
            b.y.min(area.height)
        } else {
            area.height - 150.
        };
        let rest = self.menu.is_none() && self.some_files_missing();
        let chrome = 16.
            + if search || custom { 46. } else { 0. }
            + if title.is_empty() { 0. } else { HEAD }
            + if rest { HEAD } else { 0. };
        // The title of the chat stays free.
        let above = top - 2. * GAP - HEADER_H - chrome;
        // On the page of a new chat the box stands in the middle, with more room below.
        let foot = match self.menu {
            Some(Menu::Place) => super::foot::FOOT_H,
            _ => GAP,
        };
        let under = b.y + b.height + foot;
        let below = area.height - under - EDGE - chrome;
        // A list of modes is short, and one wants to see them all beside each other.
        let least = match self.menu {
            Some(Menu::Mode) => tall.min(area.height - 2. * EDGE - chrome),
            _ => 3. * ROW,
        };
        // A short window has too little room on both sides of the box; cover it instead.
        let (room, side) = if b.height > 0. && below > above && below >= least {
            (below, Side::Below(under))
        } else if above >= least {
            (above, Side::Above(area.height - top + GAP))
        } else {
            (area.height - 2. * EDGE - chrome, Side::Above(EDGE))
        };
        let most = match self.menu {
            Some(Menu::Mode | Menu::Place) => room,
            _ => 10.5 * ROW,
        };
        let height = tall.max(ROW + 8.).min(room).min(most).max(0.);
        let mut body = Column::new();
        if !title.is_empty() {
            body = body.push(
                container(small(title, c.muted))
                    .padding([0, 8])
                    .center_y(HEAD),
            )
        }
        if custom {
            let input = field("Özel sayı (1–255)", &t.limit_input)
                .id("custom-agent-limit")
                .on_input(Msg::LimitInput)
                .on_submit_maybe(self.chosen());
            body = body.push(container(input).padding(Padding::ZERO.bottom(8)));
        }
        if search {
            body = body.push(
                container(searching(
                    field("Model veya asistan ara", &t.model_query)
                        .id("model-search")
                        .on_input(Msg::QueryModel),
                    c,
                ))
                .padding(Padding::ZERO.bottom(8)),
            )
        }
        let list = if tall > height {
            scroll_beside(list, 4.)
        } else {
            scroll(list)
        };
        let mut body = body.push(list.id("choices").height(height));
        if rest {
            let words = "Proje çok büyük, listede her dosya yok.";
            body = body.push(
                container(small(words, c.muted))
                    .padding([0, 8])
                    .center_y(HEAD),
            )
        }
        let wide = match self.menu {
            Some(Menu::Model | Menu::Providers) => 400.,
            Some(Menu::Mode) if t.governed() => MODES,
            Some(Menu::Place | Menu::Detail) => MODES,
            Some(Menu::Add) => 360.,
            Some(Menu::Effort | Menu::Mode | Menu::AgentLimit | Menu::CustomLimit) => 300.,
            _ => 480.,
        };
        let width = f32::min(wide, area.width - 2. * EDGE).max(0.);
        let left = b.x.clamp(EDGE, (area.width - width - EDGE).max(EDGE));
        let place = Padding::ZERO.left(left);
        let from = match side {
            Side::Above(_) => 10.,
            Side::Below(_) => -10.,
        };
        let card =
            container(self.arrives(card(body, width, c), from, crate::motion::Veil::card(c)));
        match side {
            Side::Above(bottom) => card.align_bottom(Fill).padding(place.bottom(bottom)).into(),
            Side::Below(top) => card.align_top(Fill).padding(place.top(top)).into(),
        }
    }
}
/// Where a menu stands, by its distance from the lower or the upper edge of the window.
enum Side {
    Above(f32),
    Below(f32),
}
fn short(conn: Connection) -> &'static str {
    crate::view::short_name(conn)
}
fn provider(conn: Connection) -> Choice {
    Choice::new(conn.label(), Msg::Switch(conn))
        .hint(pays(conn))
        .sign(Sign::Mark(conn.provider()))
}
fn choice_row<'a>(choice: Choice, active: bool, c: Ink) -> El<'a> {
    let height = choice.row();
    let hint: El = if choice.off && !choice.hint.is_empty() {
        badge(choice.hint, c.red)
    } else {
        small(choice.hint, c.muted)
    };
    let alone = choice.note.is_empty();
    let title = fit(choice.title)
        .size(13.5)
        .color(if choice.off { c.muted } else { c.fg })
        .font(weight(if choice.on {
            Weight::Medium
        } else {
            Weight::Normal
        }))
        .width(if alone { Fill } else { Shrink });
    let title: El = if alone {
        title.into()
    } else {
        container(title).max_width(TITLE).into()
    };
    let note = (!alone).then(|| fit(choice.note).size(12.5).color(c.muted).width(Fill));
    let about =
        (!choice.about.is_empty()).then(|| fit(choice.about).size(12.5).color(c.muted).width(Fill));
    let check: El = if choice.switch {
        switch(choice.on, choice.msg.clone(), c)
    } else if choice.on {
        icon("check", c.fg)
    } else {
        space().into()
    };
    let sign = choice.sign.map(|sign| match sign {
        Sign::Mark(provider) => mark(provider, 15., c),
        Sign::Icon(name) => glyph(name, if active { c.fg } else { c.muted }, 15.),
    });
    // It belongs to the title, also when there is a sentence below that.
    let sign = sign.map(|sign| match about {
        Some(_) => container(sign)
            .height(Fill)
            .padding(Padding::ZERO.top(6.5))
            .into(),
        None => sign,
    });
    let line = row![title, note, hint].spacing(9).align_y(Center);
    let body = row![sign, column![line, about].spacing(2).width(Fill), check]
        .spacing(9)
        .align_y(Center)
        .height(Fill)
        .width(Fill);
    button(body)
        .padding([0, 9])
        .height(height)
        .width(Fill)
        .style(move |t, s| control(t, s, active))
        .on_press_maybe((!choice.off).then_some(choice.msg))
        .into()
}

/// The keys of an open menu, wherever the keyboard is. Enter counts only where nothing took
/// it: a field or a button that has the keyboard does its own work with it.
pub(crate) fn key(event: &iced::Event, status: Status) -> Option<Msg> {
    match event {
        iced::Event::Keyboard(KeyPressed {
            key: Key::Named(k @ (Named::ArrowDown | Named::ArrowUp)),
            ..
        }) => Some(Msg::Navigate(*k == Named::ArrowDown)),
        iced::Event::Keyboard(KeyPressed {
            key: Key::Named(Named::Enter),
            repeat: false,
            ..
        }) => (status == Status::Ignored).then_some(Msg::MenuEnter),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Enter as the window hears it: first the fields, then the open menu.
    fn enter(a: &mut App, w: &mut crate::testing::Window) {
        use iced::keyboard::{Location, Modifiers, key::NativeCode, key::Physical};
        let listens = a.menu.is_some();
        for msg in w.key(a, Named::Enter, Modifiers::empty()) {
            let _ = a.update(msg);
        }
        let status = match w.taken {
            true => Status::Captured,
            false => Status::Ignored,
        };
        let press = KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat: false,
        };
        let heard = key(&iced::Event::Keyboard(press), status).filter(|_| listens);
        if let Some(msg) = heard {
            let _ = a.update(msg);
        }
    }
    #[test]
    fn enter_chooses_once_wherever_the_keyboard_is() {
        use crate::{testing::Window, toast::Toast};
        // The list over the message box, which has the keyboard, and the menu of its button.
        for typed in [true, false] {
            let mut a = App::new().0;
            let mut w = Window::new();
            w.texts(&a);
            match typed {
                true => a.tab().draft = iced::widget::text_editor::Content::with_text("/mod"),
                false => drop(a.update(Msg::Menu(Menu::Commands))),
            }
            let rows = a.picker().unwrap();
            a.cursor = rows.iter().position(|row| row.title == "/model");
            w.texts(&a);
            w.focus(&a);
            w.settle(&mut a);
            enter(&mut a, &mut w);
            assert_eq!((w.taken, a.menu), (typed, Some(Menu::Model)));
            // The field that searches the models leaves Enter to the menu.
            let _ = a.update(Msg::QueryModel("o".into()));
            w.texts(&a);
            w.settle(&mut a);
            w.carry(&a, crate::layer::take("model-search"));
            assert!(a.chosen().is_some());
            enter(&mut a, &mut w);
            assert!(!w.taken && a.menu != Some(Menu::Model));
        }
        // The button of a message over the page has the keyboard. Nothing is chosen behind it.
        let mut a = App::new().0;
        let mut w = Window::new();
        let _ = a.toast(Toast::new("Silindi").action("Geri al", Msg::Release));
        let _ = a.update(Msg::Menu(Menu::Commands));
        w.texts(&a);
        w.settle(&mut a);
        let on = |w: &mut Window| {
            w.next(&a);
            let heard = w.key(&a, Named::Enter, Default::default());
            matches!(heard[..], [Msg::ToastAction])
        };
        assert!((0..5).any(|_| on(&mut w)));
        enter(&mut a, &mut w);
        assert!(a.toast.is_none());
        assert_eq!(a.menu, Some(Menu::Commands));
    }
    #[test]
    fn only_available_option_wins_over_an_inactive_selection() {
        let mut app = App::new().0;
        app.cursor = Some(2);
        let rows = [
            Choice::model("first").off(true).on(true),
            Choice::model("available"),
            Choice::model("last").off(true),
        ];
        assert_eq!(app.highlighted(&rows), 1);
    }

    #[test]
    fn effort_levels_have_turkish_names_and_products_keep_theirs() {
        for (level, name) in [
            ("", "Otomatik"),
            ("auto", "Otomatik"),
            ("low", "Düşük"),
            ("xhigh", "Çok yüksek"),
            ("max", "En yüksek"),
            ("persistent", "Persistent"),
            ("ultracode", "Ultracode"),
            ("high+ultracode", "Yüksek + ultracode"),
        ] {
            assert_eq!(effort_name(level), name);
        }
    }

    /// What the rows pick, and which of them are in use.
    fn efforts(now: Option<&str>, both: bool) -> (String, String) {
        let levels = "low high max ultracode".split(' ');
        let rows = Choice::efforts(levels, now, both);
        let ids = |rows: Vec<&Choice>| {
            let ids: Vec<_> = rows.iter().map(|r| r.id()).collect();
            ids.join(" ")
        };
        let on = ids(rows.iter().filter(|r| r.on).collect());
        (ids(rows.iter().collect()), on)
    }
    #[test]
    fn ultracode_stands_beside_the_levels_and_keeps_the_one_that_is_picked() {
        let said = |all: &str, on: &str| (all.to_owned(), on.to_owned());
        assert_eq!(
            efforts(Some("high"), true),
            said("auto low high max high+ultracode", "high")
        );
        let all = "ultracode low+ultracode high+ultracode max+ultracode high";
        assert_eq!(
            efforts(Some("high+ultracode"), true),
            said(all, "high+ultracode high")
        );
        let all = "ultracode low+ultracode high+ultracode max+ultracode auto";
        assert_eq!(
            efforts(Some("ultracode"), true),
            said(all, "ultracode auto")
        );
        // An older host has it as one of the levels.
        assert_eq!(
            efforts(Some("ultracode"), false),
            said("auto low high max ultracode", "ultracode")
        );
    }

    #[test]
    fn a_heading_stands_over_the_first_row_only() {
        let rows = under(
            "Baş",
            vec![Choice::new("a", Msg::Escape), Choice::new("b", Msg::Escape)],
        );
        assert_eq!((rows[0].height(), rows[1].height()), (ROW + HEAD, ROW));
        assert!(under("Baş", vec![]).is_empty());
    }
}
