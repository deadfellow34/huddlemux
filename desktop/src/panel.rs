//! The panel at the right of the chat: its tabs, how much room it takes, and what makes
//! room for it. What the tabs show is in details.rs, git/panel.rs and reader.rs.
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
mod turn;

use crate::lang::text;
use crate::{
    app::{App, Msg, Page},
    free::NO_GIT,
    header::HEADER_H,
    kit::tip,
    layer::focusable,
    navigation::{small_tool, tool},
    shortcuts::Do,
    theme::{Ink, control, surface, weight},
    toast::Toast,
    view::{El, line, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{button, column, container, row, space, tooltip},
};
use std::path::PathBuf;

/// From this width of the window on the details stand beside the chat.
const DOCKS: f32 = 1180.;
/// A wide tab leaves at least this much to the chat, and has itself at least that.
const CHAT: f32 = 430.;
const LEAST: f32 = 400.;
/// Its part of the room until somebody draws it wider or narrower.
const SHARE: f32 = 0.48;
/// With less room than this for both the list of chats steps aside.
const ROOM: f32 = 1200.;
/// A wide tab that lies over the chat, and what is left of the chat then.
const OVER: f32 = 620.;
const REST: f32 = 48.;
/// The edge to draw it by.
pub(crate) const HANDLE: f32 = 12.;
/// From this width on the tabs have room for numbers.
const ROOMY: f32 = 400.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Details,
    /// What is not committed in the project of the chat.
    Changes,
    /// The files of it, to read.
    Files,
    /// Another chat.
    Pair,
    /// Commands in the folder of the project.
    Console,
    /// Shared-repo 2-person Team chat & live Git activity.
    Team,
}
impl Tab {
    pub const ALL: [Self; 6] = [
        Self::Details,
        Self::Changes,
        Self::Files,
        Self::Team,
        Self::Console,
        Self::Pair,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Details => "Ayrıntılar",
            Self::Changes => "Değişiklikler",
            Self::Files => "Dosyalar",
            Self::Pair => "Yan sohbet",
            Self::Console => crate::console::TITLE,
            Self::Team => "Ekip",
        }
    }
    /// How the settings call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Details => "details",
            Self::Changes => "changes",
            Self::Files => "files",
            Self::Pair => "pair",
            Self::Console => "console",
            Self::Team => "team",
        }
    }
    pub fn named(name: &str) -> Self {
        let known = Self::ALL.into_iter().find(|tab| tab.name() == name);
        known.unwrap_or_default()
    }
    /// `words` with the keys that open it.
    pub fn hint(self, words: &str) -> String {
        match self {
            Self::Details => Do::Details.hint(words),
            Self::Changes => Do::Changes.hint(words),
            Self::Files | Self::Pair | Self::Console | Self::Team => words.to_owned(),
        }
    }
    /// It has lines to read, so it takes half of the room.
    pub(crate) fn wide(self) -> bool {
        self != Self::Details
    }
    /// Why it cannot be opened.
    fn lacks(self) -> &'static str {
        match self {
            Self::Details => "Sohbet henüz boş.",
            Self::Changes | Self::Files | Self::Console | Self::Team => "Önce klasör aç.",
            Self::Pair => "Önce ikinci bir sohbet aç.",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Act {
    /// Opens this tab.
    Show(Tab),
    /// Opens it, or closes the panel when it is in view already.
    Toggle(Tab),
    /// Opens the changes at this file, by its path as an assistant wrote it.
    File(String),
    /// The whole page, or its place beside the chat again.
    Whole,
    /// The same, with the places to which its lists were scrolled.
    Turn(Vec<(&'static str, f32)>),
    /// Reads again what changed.
    Look,
    /// Old and new lines beside each other, or in one column.
    Split(bool),
    /// The other one of these. Says so, because no lines have to be in view.
    Turnover,
    Scrolled(f32),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Panel(act)
    }
}

/// What the window knows about its panel. The tab and the widths are settings.
#[derive(Default)]
pub struct Panel {
    /// It has the whole page. The chat stays below it.
    pub whole: bool,
    /// The list of chats lies over the page, because it had to step aside.
    pub list: bool,
    /// The tab in view that has something to read, its chat and the folder of it.
    seen: Option<(Tab, u64, PathBuf)>,
    /// Somebody has opened the changes, so Git may be asked about a new folder too.
    asked: bool,
    /// A file to open as soon as Git has told what changed. Only while the tab for it stays
    /// in view.
    pub(crate) seek: Option<String>,
    /// The chat in view and its newest request, for which everything has made room.
    asks: Option<(u64, u64)>,
    /// How far the list of changed files is scrolled.
    pub(crate) offset: f32,
}

impl App {
    fn has_project(&self) -> bool {
        let t = self.current();
        t.ssh.is_some() || !t.chat.cwd.as_os_str().is_empty()
    }
    /// There is something this tab can be about.
    fn has_tab(&self, tab: Tab) -> bool {
        match tab {
            Tab::Details => !self.current().welcome(),
            Tab::Changes => self.has_project() && !self.current().free(),
            Tab::Files | Tab::Console | Tab::Team => self.has_project(),
            Tab::Pair => self.can_pair(),
        }
    }
    /// The simple window names the tabs with words only, and the one that is open.
    fn names_tab(&self, tab: Tab) -> bool {
        let sign = matches!(tab, Tab::Pair | Tab::Console | Tab::Team);
        !self.prefs.simple || !sign || self.panel_tab() == tab
    }
    /// The tab that the panel shows, or would show.
    pub(crate) fn panel_tab(&self) -> Tab {
        match self.prefs.tab {
            Tab::Details => Tab::Details,
            tab if self.has_tab(tab) => tab,
            _ => Tab::Details,
        }
    }
    pub(crate) fn panel_open(&self) -> bool {
        self.right && self.has_tab(self.panel_tab())
    }
    /// The tab is in view beside the chat, or behind the settings.
    pub(crate) fn panel_shows(&self, tab: Tab) -> bool {
        self.panel_open() && self.panel_tab() == tab && !self.git_there()
    }
    /// The chat is covered. The panel gives way to a request of the assistant.
    pub(crate) fn panel_whole(&self) -> bool {
        self.panel.whole
            && self.panel_open()
            && self.panel_tab().wide()
            && self.page == Page::Chat
            && self.current().pending.is_empty()
    }

    /// The list of chats makes room for a wide tab. It is still open, and comes back by
    /// itself.
    pub(crate) fn list_yields(&self) -> bool {
        self.panel_open()
            && self.panel_tab().wide()
            && !self.git_there()
            && self.left
            && self.width >= 990.
            && self.width - self.prefs.left < ROOM
    }
    /// The list lies over the page.
    pub(crate) fn list_over(&self) -> bool {
        match self.list_yields() {
            true => self.panel.list,
            false => self.left && self.width < 990.,
        }
    }
    /// Room that the list takes beside the page.
    pub(crate) fn left_width(&self) -> f32 {
        match self.left && self.width >= 990. && !self.list_yields() {
            true => self.prefs.left,
            false => 0.,
        }
    }
    /// The panel stands beside the chat, and does not lie over it.
    pub fn docked(&self) -> bool {
        let room = self.width - self.left_width();
        match self.panel_tab().wide() {
            true => room >= LEAST + CHAT,
            false => self.width >= DOCKS && room - self.prefs.right > 640.,
        }
    }
    /// The panel stands beside the chat as long as there is room for it and nobody has
    /// closed it.
    pub(crate) fn stand(&mut self) {
        self.right |= self.ready && self.prefs.aside && self.docked()
    }
    /// Leaves a wide tab for the details, which stand there unless somebody closed them.
    pub(crate) fn step_back(&mut self) {
        self.right = false;
        let left = self.prefs.tab;
        if self.panel_tab().wide() {
            self.prefs.tab = Tab::Details;
            self.stand();
            if !self.right {
                self.prefs.tab = left
            }
        }
    }
    /// The list or the panel lies over the chat and its requests.
    pub(crate) fn chat_covered(&self) -> bool {
        self.page == Page::Chat && (self.list_over() || self.panel_open() && !self.docked())
    }
    /// Takes one of them away, before a key can mean a request that nobody sees.
    pub(crate) fn clear_view(&mut self) -> bool {
        if self.current().pending.is_empty() || !self.chat_covered() {
            return false;
        }
        match self.list_over() {
            true => (self.panel.list, self.left) = (false, self.left && self.width >= 990.),
            false => self.right = false,
        }
        true
    }
    fn panel_width(&self) -> f32 {
        if !self.panel_tab().wide() {
            return self.prefs.right;
        }
        let room = self.width - self.left_width();
        let wanted = match self.prefs.beside {
            0. => room * SHARE,
            drawn => drawn,
        };
        match self.docked() {
            true => wanted.clamp(LEAST, room - CHAT),
            false => wanted.max(OVER).min(self.width - REST),
        }
    }
    /// Room that the panel takes from the chat.
    pub fn right_width(&self) -> f32 {
        match self.panel_open() && self.docked() {
            true => self.panel_width() + HANDLE,
            false => 0.,
        }
    }
    /// Its edge was drawn to this place.
    pub(crate) fn draw_panel(&mut self, x: f32) {
        let width = self.width - x;
        if self.panel_tab().wide() {
            let room = self.width - self.left_width();
            self.prefs.beside = width.clamp(LEAST, (room - CHAT).max(LEAST))
        } else {
            self.prefs.right = width.clamp(300., 520.)
        }
    }

    pub(crate) fn panel_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Show(tab) => self.show_tab(tab),
            Act::Toggle(tab) if self.panel_shows(tab) && self.page == Page::Chat => {
                self.panel.whole = false;
                if tab.wide() {
                    self.step_back()
                } else {
                    self.right = false
                }
                self.panel_kept()
            }
            Act::Toggle(tab) => self.show_tab(tab),
            Act::File(path) => self.show_changed(path),
            Act::Whole => turn::places().map(|places| Act::Turn(places).into()),
            Act::Turn(places) => {
                self.panel.whole = !self.panel.whole;
                turn::back(places)
            }
            Act::Look => self.changes_look(),
            Act::Split(on) => {
                self.prefs.split = on;
                self.save()
            }
            Act::Turnover => {
                self.prefs.split = !self.prefs.split;
                let words = match self.prefs.split {
                    true => "Farklar yan yana duruyor. Yer dar olunca alt alta kalırlar.",
                    false => "Farklar alt alta duruyor.",
                };
                Task::batch([self.save(), self.toast(Toast::new(words))])
            }
            Act::Scrolled(y) => {
                self.panel.offset = y;
                Task::none()
            }
        }
    }
    fn show_tab(&mut self, tab: Tab) -> Task<Msg> {
        if !self.has_tab(tab) {
            let free = tab == Tab::Changes && self.current().free();
            let free = free.then(|| format!("{NO_GIT}."));
            let why = free.unwrap_or_else(|| tab.lacks().into());
            return self.toast(Toast::error(why));
        }
        self.close_popup();
        self.projects = false;
        self.menu = None;
        self.page = Page::Chat;
        self.panel.list = false;
        if self.width < 990. {
            self.left = false
        }
        self.right = true;
        self.prefs.tab = tab;
        self.panel.asked = tab == Tab::Changes;
        self.panel.seen = None;
        let shells = (tab == Tab::Console).then(|| self.shells_look());
        let shells = shells.unwrap_or_else(Task::none);
        Task::batch([shells, self.panel_kept()])
    }
    fn panel_kept(&mut self) -> Task<Msg> {
        if self.width >= DOCKS {
            // Only who closes the details wants to be without them.
            self.prefs.aside = match self.panel_tab() {
                Tab::Details => self.right,
                _ => self.prefs.aside,
            }
        }
        self.save()
    }
    /// Takes a panel from over the chat, for something that opens there. False when none lay
    /// over it.
    pub(crate) fn lift_panel(&mut self) -> bool {
        let shown = self.page == Page::Chat && self.panel_open();
        let over = shown && (self.panel_whole() || !self.docked());
        if over {
            self.panel.whole = false;
            self.right = self.docked()
        }
        over
    }
    /// A request of the assistant is new: nothing stays in front of its chat. What somebody
    /// opens after that stands over it.
    fn make_way(&mut self) {
        if self.page != Page::Chat {
            return;
        }
        let t = self.current();
        let (id, newest) = (t.id, t.pending.iter().map(|ask| ask.key).max());
        let old = std::mem::replace(&mut self.panel.asks, newest.map(|key| (id, key)));
        let known = old.is_some_and(|(of, key)| of == id && newest <= Some(key));
        if newest.is_none() || known {
            return;
        }
        self.menu = None;
        // Somebody may be typing in the palette, and the rest of a word would go elsewhere.
        if !self.palette_open() {
            self.close_popup()
        }
        // So do the windows in which nothing is written.
        let t = self.tab();
        (t.aides.open, t.full_code, t.viewer) = (None, None, None);
        self.projects = false;
        self.panel.list = false;
        if self.width < 990. {
            self.left = false
        }
        self.right &= self.docked()
    }
    /// After every message: another tab, or that of another chat or folder, has come into
    /// view.
    pub(crate) fn panel_follows(&mut self) -> Task<Msg> {
        self.make_way();
        let tab = self.panel_tab();
        let shown = tab.wide() && self.panel_shows(tab);
        let t = self.current();
        let same = match &self.panel.seen {
            Some((of, id, dir)) => shown && *of == tab && *id == t.id && *dir == t.chat.cwd,
            None => !shown,
        };
        if same {
            return self.team_follows(shown && tab == Tab::Team);
        }
        self.panel.seen = shown.then(|| (tab, t.id, t.chat.cwd.clone()));
        let team = self.team_follows(shown && tab == Tab::Team);
        self.panel.seek = None;
        let asked = std::mem::take(&mut self.panel.asked);
        match tab {
            Tab::Changes if shown => self.changes_arrive(asked),
            Tab::Files if shown => self.reader_arrive(),
            _ => team,
        }
    }
    /// Width of the panel where it stands.
    pub(crate) fn panel_room(&self) -> f32 {
        match self.panel_whole() {
            true => self.width - self.left_width(),
            false => self.panel_width(),
        }
    }

    /// The panel in its place, or over the whole page.
    pub(crate) fn panel_view(&self, c: Ink) -> El<'_> {
        let (whole, width) = (self.panel_whole(), self.panel_room());
        let body = match self.panel_tab() {
            Tab::Details => self.details_panel(c),
            Tab::Changes => self.changes_tab(width, c),
            Tab::Files => self.files_tab(width, c),
            Tab::Pair => self.pair_tab(width, c),
            Tab::Console => self.console_tab(c),
            Tab::Team => self.team_tab(c),
        };
        let body = crate::smooth::smooth(body, self.moves());
        container(column![self.panel_head(width, whole, c), line(c), body])
            .width(if whole { Fill } else { width.into() })
            .height(Fill)
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }
    fn panel_head(&self, width: f32, whole: bool, c: Ink) -> El<'_> {
        let mut bar = row![].spacing(2).align_y(Center).height(HEADER_H);
        if whole && self.left_width() == 0. {
            let hint = Do::Sidebar.hint("Sohbetleri göster");
            bar = bar.push(tool("panel", hint, Msg::ToggleLeft, c))
        }
        for tab in self
            .panel_tools()
            .into_iter()
            .filter(|tab| self.has_tab(*tab) && self.names_tab(*tab))
        {
            bar = bar.push(self.tab_button(tab, width >= ROOMY, c))
        }
        bar = bar.push(space().width(Fill));
        if self.panel_tab().wide() {
            let (sign, hint) = match whole {
                true => ("shrink", "Sohbetin yanına al (Esc)"),
                false => ("expand", "Bütün sayfaya aç"),
            };
            bar = bar.push(tool(sign, hint, Act::Whole.into(), c))
        }
        let close = self.panel_tab().hint("Paneli kapat");
        let bar = bar.push(tool("close", close, Msg::ToggleRight, c));
        container(bar)
            .padding(Padding::ZERO.left(6).right(10))
            .into()
    }
    fn tab_button(&self, tab: Tab, roomy: bool, c: Ink) -> El<'_> {
        let on = self.panel_tab() == tab;
        if matches!(tab, Tab::Pair | Tab::Console | Tab::Team) {
            // The names of the others need the room.
            let sign = match tab {
                Tab::Pair => "chat",
                Tab::Console => "shell",
                _ => "person",
            };
            return small_tool(sign, tab.title(), Act::Show(tab).into(), on, c);
        }
        let words = text(tab.title())
            .size(13)
            .font(weight(if on { Weight::Semibold } else { Weight::Medium }))
            .color(if on { c.fg } else { c.muted })
            .wrapping(text::Wrapping::None);
        let count = match tab {
            Tab::Changes if roomy => self.changes_known(),
            _ => 0,
        };
        let count = (count > 0).then(|| {
            container(small(count.min(999).to_string(), c.muted))
                .padding([0, 6])
                .style(move |_| surface(c.active, Color::TRANSPARENT, 7.))
        });
        let msg = Msg::from(Act::Show(tab));
        let face = button(row![words, count].spacing(7).align_y(Center).height(Fill))
            .height(30)
            .padding([0, 10])
            .style(move |t, s| control(t, s, on))
            .on_press(msg.clone());
        let hint = tab.hint(tab.title());
        tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
    }
}
