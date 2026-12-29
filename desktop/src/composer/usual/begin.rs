//! What a new chat begins with when the user has fixed that: the assistant, the model and
//! the effort, here and over SSH. The mode is always a choice of its own.
//!
//! A chat that has begun is never touched. What another computer or an assistant does not
//! have is left out there, and the line below the message box says so.
use super::{FIRST, Usual};
use crate::{
    app::{App, Msg, Tab},
    composer::{effort_name, modes::computer_of},
    platform::Prefs,
    preferences::Set,
    toast::Toast,
    view::short_name,
};
use huddlemux_core::{
    catalog::{ULTRACODE, parts},
    chat::Chat,
    connection::Connection,
    json,
    mode::{Mode, offered},
};
use iced::Task;
use std::path::PathBuf;

/// The two whose models can be told before a chat is there. The others bring a list of their
/// own with the first answer.
pub(crate) const FIXABLE: [Connection; 2] = [Connection::Claude, Connection::Codex];
/// Meant for a single message, so nobody starts every chat with them.
const ONCE: [&str; 2] = [ULTRACODE, "persistent"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Begin {
    /// Off: what was used last, as [`Usual`] knows it.
    pub fixed: bool,
    pub(super) with: Usual,
    /// How freely the assistant may work in a new chat. This one is read back from the file,
    /// also when it is a free one: without that the choice would not outlive the window.
    /// Full access is asked about again in every run, see `asks_first`.
    pub mode: Mode,
}
impl Begin {
    pub(crate) fn read(v: &json::Value) -> Self {
        let mut with = Usual::read(&v["with"]);
        with.rows.retain(|r| FIXABLE.contains(&r.connection));
        with.partner = with.partner.filter(|c| !c.api());
        Self {
            fixed: v["fixed"].yes(),
            with,
            mode: Mode::picked(v["mode"].text()).unwrap_or_default(),
        }
    }
    pub(crate) fn write(&self) -> String {
        format!(
            r#"{{"fixed":{},"with":{},"mode":"{}"}}"#,
            self.fixed,
            self.with.write(),
            self.mode.name()
        )
    }
    pub fn partner(&self) -> Option<Connection> {
        self.with.partner
    }
    /// The model and the effort for this assistant. None: it decides itself.
    pub fn choice(&self, connection: Connection) -> (Option<&str>, Option<&str>) {
        let row = self.with.row(connection);
        row.map_or((None, None), |r| (r.model.as_deref(), r.effort.as_deref()))
    }
    pub(crate) fn with_partner(mut self, partner: Connection) -> Self {
        self.with.partner = Some(partner);
        self
    }
    pub(crate) fn with_choice(
        mut self,
        connection: Connection,
        model: Option<String>,
        effort: Option<String>,
    ) -> Self {
        self.with.rows.retain(|r| r.connection != connection);
        self.with.rows.push(super::Row {
            connection,
            account: Default::default(),
            model,
            effort,
        });
        self
    }
    pub(crate) fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
}
impl Prefs {
    /// Where a new chat of this assistant has its model and effort from.
    pub(super) fn begins(&self, connection: Connection) -> &Usual {
        match self.begin.fixed && FIXABLE.contains(&connection) {
            true => &self.begin.with,
            false => &self.usual,
        }
    }
    /// A chat that has not begun. What is always the same at the start says nothing of the
    /// account, so that one stays the last that was picked.
    pub(super) fn new_chat(&self, connection: Connection, dir: PathBuf) -> Chat {
        let mut chat = self.begins(connection).chat(connection, dir);
        chat.account = self.usual.account(connection);
        chat
    }
    pub(crate) fn fixed_partner(&self) -> Option<Connection> {
        self.begin.with.partner.filter(|_| self.begin.fixed)
    }
    /// The assistant of the first chat.
    pub(crate) fn first_partner(&self) -> Option<Connection> {
        self.fixed_partner().or(self.usual.partner)
    }
    /// Fixed or not. What is fixed for the first time is what counts today.
    pub(crate) fn fix(&self, fixed: bool) -> Begin {
        let mut begin = self.begin.clone();
        begin.fixed = fixed;
        if fixed {
            begin.with.partner = begin
                .with
                .partner
                .or(self.usual.partner.filter(|c| !c.api()));
            for conn in FIXABLE {
                if begin.with.row(conn).is_none()
                    && let Some(row) = self.usual.row(conn)
                {
                    begin.with.rows.push(super::Row {
                        account: Default::default(),
                        ..row.clone()
                    })
                }
            }
        }
        begin
    }
}

/// What a chat got from the settings when it was made, and what was done about it since.
#[derive(Clone, Debug, Default)]
pub struct Part {
    /// The mode that it began with.
    gave: Mode,
    /// The user has picked a mode in this chat.
    pub(super) picked: bool,
    /// What the user had picked before the chat got another folder or assistant.
    wish: Option<Mode>,
    /// The user has picked a model or an effort in it.
    chosen: bool,
    /// Full access stands in the settings, and nobody has said yes to it in this run.
    pub(super) due: bool,
    /// A message waits for that yes.
    pub(super) held: bool,
    /// What the settings ask for and this chat cannot have.
    lacks: Option<String>,
}
impl Part {
    pub(in crate::composer) fn pick(&mut self) {
        *self = Self {
            picked: true,
            chosen: self.chosen,
            ..Self::default()
        }
    }
}
impl Tab {
    /// Nothing was sent in it yet, here or on the other computer. A message that waits for
    /// the copy of the project is on its way.
    fn unbegun(&self) -> bool {
        self.welcome()
            && !self.makes()
            && self.chat.source.is_none()
            && self.ssh.as_ref().is_none_or(|s| s.key == 0)
    }
    /// The mode that the user has picked for this chat.
    pub(crate) fn own_pick(&self) -> Option<Mode> {
        let r = &self.rights;
        (r.begin.picked || r.mode != r.begin.gave).then_some(r.mode)
    }
    /// The same, also where the assistant that the chat has now does not know it.
    pub(crate) fn picked_mode(&self) -> Option<Mode> {
        self.own_pick().or(self.rights.begin.wish)
    }
    /// Full access came from the settings and still needs a yes.
    pub(in crate::composer) fn awaits_yes(&self) -> bool {
        self.rights.begin.due && self.rights.mode == Mode::Full
    }
    /// What the line below the box says about a choice that does not count here.
    pub(in crate::composer) fn lacks(&self) -> Option<String> {
        self.rights.begin.lacks.clone().filter(|_| self.welcome())
    }
    /// The model or the effort is picked in the chat itself now.
    pub(in crate::composer) fn chosen_here(&mut self) {
        self.rights.begin.lacks = None;
        self.rights.begin.chosen = true
    }
}

impl App {
    /// The assistant of a new chat where the button names none.
    pub(crate) fn new_partner(&self) -> Connection {
        let t = self.current();
        let here = |c: &Connection| match t.ssh.is_some() {
            true => self.ssh_installed(*c),
            false => self.diagnostics.installed(*c),
        };
        let fixed = self.prefs.fixed_partner().filter(here);
        fixed.unwrap_or(t.chat.connection)
    }
    /// A chat that begins now gets the mode of the settings.
    pub(crate) fn begin_mode(&self, tab: &mut Tab) {
        if !tab.unbegun() || tab.chat.connection.api() || tab.own_pick().is_some() {
            return;
        }
        let (mode, mut part) = self.mode_with(tab, tab.rights.begin.wish);
        part.chosen = tab.rights.begin.chosen;
        let model = tab.rights.begin.lacks.take();
        part.lacks = match (model, part.lacks) {
            (Some(a), Some(b)) => Some(format!("{a}. {b}")),
            (a, b) => a.or(b),
        };
        (tab.rights.mode, tab.rights.begin) = (mode, part)
    }
    fn mode_for(&self, tab: &Tab) -> (Mode, Part) {
        let mode = self.prefs.begin.mode;
        let conn = tab.chat.connection;
        let mut part = Part::default();
        if mode == Mode::Provider {
            return (mode, part);
        }
        if !tab.governed() || !offered(conn).contains(&mode) {
            part.lacks = Some(unknown(tab, mode));
            return (Mode::Provider, part);
        }
        part.gave = mode;
        part.due = mode == Mode::Full && !self.extra.begin_full.contains(&computer_of(tab));
        (mode, part)
    }
    /// The chat in view has not begun and is another one now: in another folder, or of
    /// another assistant. What the user had picked for it goes along, see `mode_with`.
    pub(crate) fn begin_over(&mut self, picked: Option<Mode>) {
        let t = self.current();
        if !t.unbegun() {
            return;
        }
        let (mode, part) = self.mode_with(t, picked);
        let part = Part {
            lacks: part.lacks.or(t.rights.begin.lacks.clone()),
            chosen: t.rights.begin.chosen,
            ..part
        };
        let t = self.tab();
        (t.rights.mode, t.rights.begin) = (mode, part)
    }
    /// The mode of the settings beside one that the user picked before the chat became another
    /// one. It stays where it holds the assistant back. A freer one was meant for the chat as
    /// it was, and the settings may not be freer than it either.
    fn mode_with(&self, tab: &Tab, picked: Option<Mode>) -> (Mode, Part) {
        let (mode, mut part) = self.mode_for(tab);
        part.wish = picked;
        let own = |mode| {
            let part = Part {
                picked: true,
                wish: picked,
                ..Part::default()
            };
            (mode, part)
        };
        match picked {
            Some(was @ (Mode::Ask | Mode::Edits)) => {
                if tab.governed() && offered(tab.chat.connection).contains(&was) {
                    return own(was);
                }
                (part.gave, part.due) = (Mode::Provider, false);
                part.lacks = Some(unknown(tab, was));
                (Mode::Provider, part)
            }
            Some(was) if mode.exceeds(was) => own(Mode::Provider),
            _ => (mode, part),
        }
    }
    /// A chat on another computer has another assistant now, and nobody chose its model.
    pub(crate) fn begin_far(&mut self) {
        let t = self.current();
        let none = t.chat.model.is_none() && t.chat.effort.is_none();
        let Some(far) = t.ssh.as_ref().filter(|_| none && t.unbegun()) else {
            return;
        };
        let (choice, lacks) = self.choice_there(&far.space, &t.chat);
        let t = self.tab();
        (t.chat.model, t.chat.effort) = choice;
        t.rights.begin.lacks = lacks
    }
    pub(crate) fn picked_mode(&self) -> Option<Mode> {
        self.current().picked_mode()
    }
    /// The model and the effort for a new chat on another computer, as far as they are there.
    pub(crate) fn begin_there(&self, tab: &mut Tab) {
        let Some(space) = tab.ssh.as_ref().map(|s| s.space.clone()) else {
            return;
        };
        let (chat, lacks) = self.choice_there(&space, &tab.chat);
        (tab.chat.model, tab.chat.effort) = chat;
        tab.rights.begin.lacks = lacks
    }
    fn choice_there(
        &self,
        space: &str,
        chat: &Chat,
    ) -> ((Option<String>, Option<String>), Option<String>) {
        let begin = &self.prefs.begin;
        let conn = chat.connection;
        if !begin.fixed || !FIXABLE.contains(&conn) {
            return ((None, None), None);
        }
        let (model, effort) = begin.choice(conn);
        let provider = self.ssh_provider(space, conn);
        let rows = provider.and_then(|p| p["models"].as_array());
        let named = |name: &str| rows?.iter().find(|m| m["name"] == name);
        if let Some(name) = model
            && named(name).is_none()
        {
            let words = format!(
                "“{}” uzak bilgisayarda yok, modeli asistan seçer",
                crate::titles::model(name)
            );
            return ((None, None), Some(words));
        }
        let used = model.or_else(|| provider?["default"].as_str());
        let levels = used.and_then(named).and_then(|m| m["levels"].as_str());
        let has =
            |level: &str| levels.is_some_and(|all| all.split_whitespace().any(|l| l == level));
        let lacks = effort.filter(|level| !has(level)).map(|level| {
            format!(
                "“{}” çabası uzak bilgisayarda yok, asistan seçer",
                effort_name(level)
            )
        });
        let effort = effort.filter(|level| has(level));
        ((model.map(Into::into), effort.map(Into::into)), lacks)
    }
    /// The settings for new chats are others now. A chat that nobody has touched yet is one.
    pub(crate) fn begin_changed(&mut self, before: &Prefs) {
        if self.prefs.begin == before.begin {
            return;
        }
        if self.prefs.begin.mode != before.begin.mode && self.prefs.begin.mode != Mode::Full {
            // The last word counts: a yes that was remembered would go over it.
            self.extra.begin_full.clear();
            self.extra.bypass_session.clear();
            self.extra.bypass_projects.clear()
        }
        for i in 0..self.tabs.len() {
            if self.tabs[i].unbegun() {
                self.begin_anew_in(i, before)
            }
        }
    }
    fn begin_anew_in(&mut self, i: usize, before: &Prefs) {
        let empty = Tab::new(0, blank(), String::new());
        let mut t = std::mem::replace(&mut self.tabs[i], empty);
        let conn = t.chat.connection;
        let now = (t.chat.model.clone(), t.chat.effort.clone());
        let given = now == (None, None) || now == before.begins(conn).pair(conn);
        t.rights.begin.lacks = None;
        // What was chosen in the chat itself stays.
        if given && !t.rights.begin.chosen {
            if t.ssh.is_some() {
                self.begin_there(&mut t)
            } else {
                let to = self.first_partner_of(&t).unwrap_or(conn);
                let mut chat = self.fresh_chat(to, t.chat.cwd.clone());
                if to == conn {
                    chat.requested_window = t.chat.requested_window
                }
                t.starts_as(chat)
            }
        }
        self.begin_mode(&mut t);
        self.tabs[i] = t
    }
    /// The first chat of the window has an assistant that nobody chose.
    fn first_partner_of(&self, t: &Tab) -> Option<Connection> {
        let here = |c: &Connection| self.diagnostics.installed(*c);
        let own = self.prefs.fixed_partner().filter(here)?;
        (t.id == FIRST && t.ssh.is_none()).then_some(own)
    }
    /// A message goes out in a chat that began with full access from the settings. Any
    /// program can write that file, so the user says yes once in every run, for each computer.
    /// True: the question is on the page, and the message waits.
    pub(crate) fn asks_first(&mut self) -> bool {
        // What is sent from behind waits for nobody. `arm` holds it back.
        if self.behind || !self.current().awaits_yes() || !self.current().governed() {
            return false;
        }
        let rights = &mut self.tab().rights;
        rights.asks = true;
        rights.begin.held = true;
        true
    }
    /// The same before something else than a press on the arrow. Nothing goes with the yes.
    pub(crate) fn asks_before(&mut self) -> bool {
        let asks = self.asks_first();
        if asks {
            self.tab().rights.begin.held = false
        }
        asks
    }
    /// The answer to that. The message goes with a yes, and stays in the box with a no.
    pub(in crate::composer) fn first_answer(&mut self, yes: bool) -> Task<Msg> {
        let t = self.tab();
        t.rights.asks = false;
        let held = std::mem::take(&mut t.rights.begin.held);
        if !yes {
            (t.rights.mode, t.rights.begin) = (Mode::Provider, Part::default());
            t.rights.begin.picked = true;
            return crate::app::focus();
        }
        let computer = computer_of(t);
        for t in &mut self.tabs {
            t.rights.begin.due &= computer_of(t) != computer
        }
        self.extra.begin_full.insert(computer);
        match held {
            true => self.update(Msg::Send),
            false => crate::app::focus(),
        }
    }
    /// Another window, or a program, has changed what new chats may do. Nobody should learn
    /// that from an assistant that no longer asks.
    pub(crate) fn begin_told(&mut self, before: &Prefs) -> Task<Msg> {
        let now = self.prefs.begin.mode;
        if !now.exceeds(before.begin.mode) {
            return Task::none();
        }
        let words = format!("Yeni sohbetler artık “{}” izniyle başlar.", now.label());
        self.toast(Toast::note(words).action("Ayara git", Msg::Setting(goal())))
    }
}
/// Why this chat cannot have the mode.
fn unknown(tab: &Tab, mode: Mode) -> String {
    let label = mode.label();
    match tab.governed() {
        true => format!(
            "{} “{label}” seçeneğini bilmiyor, kendi ayarları geçerli",
            short_name(tab.chat.connection)
        ),
        false => format!("“{label}” burada geçmez, uzak bilgisayardaki Huddlemux’u güncelle"),
    }
}
/// The row in the settings.
pub(crate) fn goal() -> crate::preferences::Goal {
    crate::preferences::Goal {
        tab: crate::app::SettingsTab::Chat,
        title: MODE.into(),
    }
}
pub(crate) const MODE: &str = "Yeni sohbetin yetkisi";
fn blank() -> Chat {
    Chat::at(Connection::Codex, Default::default(), None).expect("empty")
}
/// Whether a level uses the quota up fast.
pub(crate) fn costly(effort: Option<&str>) -> bool {
    let level = effort.and_then(|effort| parts(effort).0);
    level.is_some_and(|level| super::RARE.contains(&level))
}
/// The levels that can be fixed for every new chat.
pub(crate) fn lasting(levels: Vec<String>) -> Vec<String> {
    let fits = |level: &String| !ONCE.contains(&level.as_str());
    levels.into_iter().filter(fits).collect()
}
impl From<Begin> for Msg {
    fn from(begin: Begin) -> Self {
        Set::Begin(Box::new(begin)).into()
    }
}
#[cfg(test)]
mod tests;
