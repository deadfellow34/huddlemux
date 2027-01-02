//! How freely the assistant may work in a chat: the chips and the menu that choose
//! it, the question before full access, and plan mode.
use super::{
    chips::{Words, arrow, chip, label, sign as drawing},
    menu::{Choice, Sign},
};
use crate::lang::text;
use crate::{
    app::{App, Menu, Msg, Page, Tab, focus},
    dialog::Dialog,
    kit::{Look, notice, press},
    shortcuts::spelled,
    theme::{Ink, RADIUS, surface},
    view::{El, glyph, short_name, small, to_name},
    worker::Request,
};
use huddlemux_core::{
    connection::Connection,
    mode::{Mode, offered},
    stream::Answer,
};
use iced::{
    Task,
    widget::{column, container, row, text_editor},
};

/// Keys of plan mode, in the message box.
pub(crate) const PLAN_KEYS: &str = "Shift Tab";
/// The word of its chip.
pub(super) const PLAN: &str = "Plan";
/// What the choice is called: here, and where an ACP agent brings modes of its own.
const NAME: &str = "İzinler";
const UNNAMED: &str = "Asistanın modu";
/// Letters of the name of a mode on its chip. An agent may call one as it likes.
pub(super) const NAMED: usize = 22;
pub(super) const OWN: &str = "Çalışma modu";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Pick(Mode),
    /// The answer to the question about full access.
    Full(bool),
    /// Plan mode on or off.
    Plan,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Mode(act)
    }
}

/// What the user picked for a chat in this window. Nothing of it is stored, and a
/// turn brings its chat back as it was sent, so it is kept apart from that.
#[derive(Clone, Debug, Default)]
pub struct Rights {
    pub mode: Mode,
    /// The next message asks for a plan.
    pub plan: bool,
    /// Full access was picked and waits for a yes.
    pub asks: bool,
    /// The turn for which this window armed full access. A provider's mode
    /// report or a transcript alone must never grant permission.
    full_turn: Option<u64>,
    /// What the provider told last: the mode it was asked for and the one in force.
    /// None inside: one that only the provider has a name for.
    told: Option<(Mode, Option<Mode>)>,
    /// What came from the settings for new chats.
    pub(crate) begin: super::usual::begin::Part,
}
/// A mode that the host of an SSH chat was asked for in a turn, or after it, and has not
/// taken yet.
#[derive(Debug)]
pub(crate) struct Asked {
    turn: u64,
    mode: Mode,
    /// None while the request is in flight.
    refused: Option<String>,
}
impl Rights {
    /// A provider report only describes the request that produced it.
    fn reported(&self, mode: Mode) -> Option<Mode> {
        self.told
            .filter(|(asked, _)| *asked == mode)
            .map_or(Some(mode), |(_, real)| real)
    }
    /// The mode in force, where it is not the one the user picked.
    pub fn other(&self) -> Option<Option<Mode>> {
        let real = self.reported(self.mode);
        (real != Some(self.mode)).then_some(real)
    }
}
impl Tab {
    /// This window decides how freely the assistant works here. An older host of an SSH
    /// chat decides that itself, and an ACP agent brings modes of its own.
    pub(crate) fn governed(&self) -> bool {
        let conn = self.chat.connection;
        let there = |s: &crate::ssh::Target| {
            if conn.subscription() {
                s.modes
            } else {
                s.frees
            }
        };
        self.ssh.as_ref().is_none_or(there) && !offered(conn).is_empty()
    }
    /// Plan mode is one of Codex and Claude Code. Agents bring it as a mode of their own.
    pub(crate) fn plans(&self) -> bool {
        self.governed() && self.chat.connection.subscription()
    }
    /// What the choice is called in this chat.
    pub(crate) fn mode_name(&self) -> &'static str {
        match self.chat.connection.profile() {
            Some(_) if !self.governed() => OWN,
            _ => NAME,
        }
    }
    /// The next message goes with what the user picked.
    pub(crate) fn arm(&mut self) {
        if self.awaits_yes() {
            self.rights.mode = Mode::Provider
        }
        let picked = (self.wanted(), self.rights.plan && self.plans());
        let picked = self.governed().then_some(picked);
        (self.chat.mode, self.chat.plan) = picked.unwrap_or_default();
        self.rights.full_turn = (self.chat.mode == Mode::Full
            && self.chat.connection.subscription())
        .then_some(self.turn);
    }
    /// What the user picked, as far as the assistant of the chat has it.
    pub(crate) fn wanted(&self) -> Mode {
        let known = offered(self.chat.connection).contains(&self.rights.mode);
        if known && !self.awaits_yes() {
            self.rights.mode
        } else {
            Mode::Provider
        }
    }
    /// The assistant goes on by itself. That keeps to what the user has picked since the last
    /// message, as if it had been picked in the middle of the turn.
    pub(crate) fn arm_own(&mut self) {
        self.rights.full_turn = None;
        let mode = self.wanted();
        if !self.governed() {
            return;
        }
        if mode == Mode::Full && self.chat.connection.subscription() {
            self.rights.full_turn = Some(self.turn)
        } else if self.chat.mode != mode
            && self.ssh.is_none()
            && self.chat.connection != Connection::Codex
        {
            self.chat.mode = mode
        }
    }
    /// What the host is told when the assistant there goes on by itself. It makes that never
    /// freer than what counts there already.
    pub(crate) fn own_mode_there(&self) -> Mode {
        if self.rights.full_turn == Some(self.turn) {
            self.chat.mode
        } else {
            self.wanted()
        }
    }
    /// Something of the last message runs, or can still go on by itself.
    fn goes_on(&self) -> bool {
        let beside = match &self.ssh {
            Some(s) => s.goes_on(),
            None => self.worker.as_ref().is_some_and(|w| w.attends()),
        };
        self.busy || beside || self.helpers() > 0
    }
    /// The host reports its request alongside the provider's actual mode.
    /// A different window may have sent that request.
    fn requested_mode(&self) -> Mode {
        self.ssh
            .as_ref()
            .and_then(|s| s.counts)
            .unwrap_or(self.chat.mode)
    }
    /// A mode imposed by another window, or a freer one that this turn keeps
    /// until a change takes effect. As in Rights::other, the provider can
    /// report a mode with no local name.
    fn outlasts(&self) -> Option<Option<Mode>> {
        let picked = self.rights.mode;
        if !self.governed() || !self.goes_on() || self.upgraded() {
            return None;
        }
        let requested = self.requested_mode();
        let real = self.rights.reported(requested);
        if self.chat.mode == picked && requested != picked {
            return (real != Some(picked)).then_some(real);
        }
        if self.ssh.is_none() && self.chat.connection != Connection::Codex {
            return None;
        }
        real.filter(|real| self.chat.mode != picked && real.exceeds(picked))
            .map(Some)
    }
    /// A refusal concerns only the running turn and the selection sent to the
    /// host. The retained mode can be either narrower or freer than that choice.
    fn refused_pick(&self) -> Option<(Option<Mode>, &str)> {
        let s = self.ssh.as_ref()?;
        let asked = s.asked.as_ref()?;
        let why = asked.refused.as_deref()?;
        if asked.turn != self.turn
            || asked.mode != self.rights.mode
            || !self.governed()
            || !self.goes_on()
        {
            return None;
        }
        let real = self.rights.reported(self.requested_mode());
        (real != Some(asked.mode)).then_some((real, why))
    }
    fn other_mode(&self) -> Option<Option<Mode>> {
        self.refused_pick()
            .map(|(real, _)| real)
            .or_else(|| self.outlasts())
            .or_else(|| self.rights.other())
    }
    /// What the host has to be told now, so that the mode in the box counts there. None when
    /// it knows, cannot do it, or has said no to that in this turn.
    pub(crate) fn mode_request(&mut self) -> Option<serde_json::Value> {
        let mode = self.wanted();
        let free = mode == Mode::Full && self.chat.connection.subscription();
        if free || !self.governed() || !self.changes_now() || self.chat.mode == mode {
            return None;
        }
        let turn = self.turn;
        let s = self.ssh.as_mut()?;
        // Serialize changes. The reply carries no local selection ID. When
        // it arrives, mode_heard records what actually went to the host,
        // then mode_request sends the latest choice if it still differs.
        let known = s
            .asked
            .as_ref()
            .is_some_and(|a| a.turn == turn && (a.refused.is_none() || a.mode == mode));
        if s.key == 0 || s.starting || s.lost || self.busy && self.cancelled || known {
            return None;
        }
        s.asked = Some(Asked {
            turn,
            mode,
            refused: None,
        });
        Some(serde_json::json!({"op":"modes","mode":mode.name()}))
    }
    /// The host has answered that. After a no the mode of before goes on there.
    pub(crate) fn mode_heard(&mut self, failure: Option<String>) {
        let Some(s) = self.ssh.as_mut() else { return };
        let Some(asked) = s
            .asked
            .as_mut()
            .filter(|a| a.turn == self.turn && a.refused.is_none())
        else {
            return;
        };
        if let Some(why) = failure {
            asked.refused = Some(why);
        } else {
            self.chat.mode = asked.mode;
            s.counts = s.counts.map(|_| asked.mode);
            s.asked = None
        }
    }
    pub(crate) fn mode_told(&mut self, real: Option<Mode>) {
        self.rights.told = Some((self.requested_mode(), real))
    }
    fn can_handle_tools(&self) -> bool {
        self.busy
            && !self.cancelled
            && !self.chat.background
            && !self.chat.plan
            && self.chat.connection.subscription()
            && self.governed()
    }
    fn handles_tools(&self) -> bool {
        self.rights.full_turn == Some(self.turn)
            && self.wanted() == Mode::Full
            && self.rights.other().is_none()
            && self.can_handle_tools()
            && self.ssh.as_ref().is_none_or(|s| {
                !s.lost
                    && (self.chat.mode != Mode::Full || s.counts.is_none_or(|m| m == Mode::Full))
            })
    }
    fn upgraded(&self) -> bool {
        self.chat.mode != Mode::Full && self.handles_tools()
    }
    fn unarmed_full(&self) -> bool {
        self.wanted() == Mode::Full
            && self.can_handle_tools()
            && self.rights.full_turn != Some(self.turn)
    }
    /// Provider questions, MCP prompts and persistent grants still need a person.
    fn grants_tool(&self, r: &Request) -> bool {
        self.handles_tools()
            && r.id == self.id
            && r.turn == self.turn
            && r.limit.is_none_or(|limit| r.at.elapsed() < limit)
            && r.ask.permission()
            && r.ask.fits()
            && !r.ask.lasting
            && !r.ask.unsure
            && match self.chat.connection {
                Connection::Codex => matches!(
                    r.ask.action.as_str(),
                    "Komut" | "Dosya değişikliği" | "Ağ erişimi" | "Ek izinler"
                ),
                Connection::Claude if r.ask.action == "PowerShell" => {
                    powershell_command(&r.ask.detail)
                }
                Connection::Claude => matches!(
                    r.ask.action.as_str(),
                    "Bash"
                        | "Read"
                        | "Edit"
                        | "Write"
                        | "MultiEdit"
                        | "Grep"
                        | "Glob"
                        | "WebFetch"
                        | "WebSearch"
                ),
                _ => false,
            }
    }
    /// What waits and needs no word of the user. A plan has a card of its own in the turn.
    pub(crate) fn granted_tools(&self) -> Option<Vec<u64>> {
        let keys: Vec<_> = self
            .pending
            .iter()
            .filter(|r| r.ask.plan || self.grants_tool(r))
            .map(|r| r.key)
            .collect();
        (!keys.is_empty()).then_some(keys)
    }
    /// The same for a request that has just come. SSH answers go through the host's token
    /// check, so they are given once the request is known here.
    pub(crate) fn lets_pass(&self, r: &Request) -> bool {
        let worker = self.worker.as_ref().filter(|_| self.ssh.is_none());
        let mine = r.id == self.id && r.turn == self.turn;
        mine && (r.ask.plan || self.grants_tool(r))
            && worker.is_some_and(|w| w.answer(r, Answer::Allow))
    }
    /// Claude Code changes its mode in the middle of a turn and after it, and for an agent it
    /// is Ortak that says yes to its steps. An older host takes one only during a turn.
    fn changes_now(&self) -> bool {
        let beside = match &self.ssh {
            Some(s) => s.rules && s.beside != crate::ssh::own::Beside::Nothing,
            None => self.worker.is_some(),
        };
        (self.busy || beside) && self.chat.connection != Connection::Codex
    }
}

/// Older hosts forward PowerShell as an opaque tool. Only a command with
/// the standard Claude Code fields can receive a one-time automatic answer.
fn powershell_command(detail: &str) -> bool {
    use huddlemux_core::json::{Value, parse};
    let Some(input) = parse(detail.as_bytes()) else {
        return false;
    };
    let Value::Object(fields) = &input else {
        return false;
    };
    input.unique_object()
        && !input["command"].text().trim().is_empty()
        && fields.iter().all(|(key, value)| match key.as_ref() {
            "command" | "description" => matches!(value, Value::String(_)),
            "timeout" => value.number::<u64>().is_some(),
            "run_in_background" => matches!(value, Value::Bool(_)),
            _ => false,
        })
}

pub(crate) fn sign(mode: Mode) -> &'static str {
    match mode {
        Mode::Provider => "shield",
        Mode::Ask => "ask",
        Mode::Edits => "approved",
        Mode::Auto => "bolt",
        Mode::Full => "unlock",
    }
}
impl App {
    /// The mode in force and its name. None where this window does not choose it.
    pub(super) fn mode_shown(&self) -> Option<(Mode, &str)> {
        let t = self.current();
        let shown = match t.other_mode() {
            Some(Some(real)) => (real, real.label()),
            Some(None) => (Mode::Provider, UNNAMED),
            // The mode that an agent brought says more than that it is its own.
            None if t.rights.mode == Mode::Provider && t.own_mode().is_some() => {
                (Mode::Provider, t.own_mode().unwrap_or_default())
            }
            None => (t.rights.mode, t.rights.mode.label()),
        };
        t.governed().then_some(shown)
    }
    /// What the line below the box says when the assistant works with another mode than
    /// the one that was picked.
    pub(super) fn mode_refused(&self) -> Option<String> {
        let t = self.current();
        if let Some(words) = t.lacks().or_else(|| self.agents_stay()) {
            return Some(words);
        }
        if t.unarmed_full() {
            return Some("Bu yanıt için Tam yetki seçimini yeniden onayla.".into());
        }
        if t.upgraded() {
            return Some(
                "Standart izinler şimdi onaylanır. Asistanın modu sonraki mesajda değişir.".into(),
            );
        }
        let picked = t.rights.mode.label();
        if let Some((real, why)) = t.refused_pick() {
            let real = real.map_or(UNNAMED, Mode::label);
            return Some(format!(
                "Şu an “{real}” sürüyor. “{picked}” uygulanamadı. {why}"
            ));
        }
        if let Some(real) = t.outlasts() {
            // It takes a moment until the host has it.
            let asked = t.ssh.as_ref().and_then(|s| s.asked.as_ref());
            let soon = asked.is_some_and(|a| a.turn == t.turn && a.refused.is_none());
            let real = real.map_or(UNNAMED, Mode::label);
            return (!soon).then(|| {
                format!("Şu an “{real}” sürüyor, “{picked}” sonraki mesajında geçerli olur")
            });
        }
        if t.busy
            && t.chat.connection == Connection::Codex
            && t.governed()
            && t.chat.mode != t.rights.mode
            && t.rights.other().is_none()
        {
            return Some(format!("“{picked}” sonraki mesajında geçerli olur."));
        }
        let real = t.rights.other().filter(|_| t.governed())?;
        Some(match real {
            Some(real) => format!(
                "“{}” geçerli, {} “{picked}” seçimini kabul etmedi",
                real.label(),
                short_name(t.chat.connection)
            ),
            None => format!("Asistanın kendi modu geçerli, “{picked}” kabul edilmedi"),
        })
    }
    /// The mode and the plan.
    pub(super) fn mode_chips(&self, words: Words, c: Ink) -> Vec<El<'_>> {
        let Some((mode, name)) = self.mode_shown() else {
            return vec![];
        };
        let r = &self.current().rights;
        let another = self.current().other_mode().is_some();
        let ink = if mode == Mode::Full || another {
            c.gold
        } else {
            c.muted
        };
        let mode = row![
            drawing(sign(mode), ink),
            words
                .mode
                .then(|| label(crate::view::cut(name, NAMED), ink)),
            arrow(words, c)
        ];
        let open = self.menu == Some(Menu::Mode);
        let mode = chip(mode, Msg::Menu(Menu::Mode), open, self.mode_hint());
        if !self.current().plans() || (self.prefs.simple && !r.plan) {
            return vec![mode];
        }
        let ink = if r.plan { c.link() } else { c.muted };
        let plan = row![drawing("list", ink), words.plan.then(|| label(PLAN, ink))];
        let state = if r.plan { "açık" } else { "kapalı" };
        let hint = format!(
            "Plan modu {state} ({})\nAçıkken yalnızca plan hazırlanır, uygulamak için onayın beklenir.",
            spelled(PLAN_KEYS)
        );
        let plan = chip(plan, Act::Plan.into(), false, hint);
        let plan = match r.plan {
            true => container(plan)
                .style(move |_| surface(ink.scale_alpha(0.14), ink.scale_alpha(0.45), RADIUS))
                .into(),
            false => plan,
        };
        vec![mode, plan]
    }
    fn mode_hint(&self) -> String {
        let t = self.current();
        let r = &t.rights;
        let mut hint = format!("{NAME}: {}", r.mode.label());
        if t.awaits_yes() {
            hint.push_str("\nİlk mesajında bir kez sorulur.")
        }
        match t.other_mode() {
            Some(Some(real)) => hint.push_str(&format!("\nŞu an geçerli olan: {}", real.label())),
            Some(None) => hint.push_str("\nŞu an asistanın kendi belirlediği bir mod geçerli."),
            None => {}
        }
        if let Some((_, why)) = t.refused_pick() {
            hint.push('\n');
            hint.push_str(why);
        } else if t.upgraded() {
            hint.push_str(
                "\nAraç izinleri otomatik onaylanır. Asistanın modu sonraki mesajda değişir.",
            )
        } else if t.busy && !t.changes_now() && t.chat.mode != r.mode {
            hint.push_str("\nÇalışan yanıt değişmez, sonraki mesajda geçerli olur.")
        }
        hint
    }
    pub(super) fn mode_rows(&self) -> Vec<Choice> {
        let t = self.current();
        let conn = t.chat.connection;
        let modes = offered(conn).iter();
        let row = |&mode: &Mode| {
            Choice::new(mode.label(), Act::Pick(mode).into())
                .about(mode.hint(conn))
                .sign(Sign::Icon(sign(mode)))
                .on(t.rights.mode == mode)
        };
        modes.map(row).collect()
    }
    /// One of Ortak's modes by its name (canonical key, Turkish label, or English label).
    pub(super) fn mode_of(&self, name: &str) -> Option<Mode> {
        let word = crate::seek::plain(name);
        let named = |mode: &&Mode| {
            let tr_label = crate::seek::plain(mode.label());
            let ui_label = crate::seek::plain(&crate::lang::say(mode.label()));
            let alias = match **mode {
                Mode::Provider => matches!(
                    word.as_str(),
                    "default" | "own" | "your own settings" | "own settings"
                ),
                Mode::Ask => matches!(word.as_str(), "ask first"),
                Mode::Edits => matches!(word.as_str(), "edits allowed" | "edit" | "accept edits"),
                Mode::Auto => matches!(word.as_str(), "automatic"),
                Mode::Full => {
                    word.starts_with("bypass")
                        || matches!(word.as_str(), "full access" | "full-access" | "danger")
                }
            };
            mode.name() == word || tr_label == word || ui_label == word || alias
        };
        let modes = offered(self.current().chat.connection).iter();
        modes.copied().find(|mode| named(&mode))
    }
    /// A mode by its name, typed behind "/mode".
    pub(super) fn mode_named(&mut self, name: &str) -> Task<Msg> {
        match self.mode_of(name) {
            Some(mode) => self.mode_act(Act::Pick(mode)),
            None => {
                self.tab().error = format!("“{name}” adında bir izin seçeneği yok.");
                Task::none()
            }
        }
    }
    /// A chat that begins now takes over a yes to full access that was to be remembered. One
    /// that goes on keeps its own mode.
    pub(crate) fn apply_bypass_policy(&self, tab: &mut Tab) {
        if tab.chat.id.is_some() || tab.chat.source.is_some() {
            return;
        }
        self.begin_mode(tab);
        if self.remembers_full(tab) {
            tab.begin_full()
        }
    }
    /// A new chat like this one begins with full access.
    pub(crate) fn remembers_full(&self, tab: &Tab) -> bool {
        if tab.chat.id.is_some() || tab.chat.source.is_some() {
            return false;
        }
        let remember = match self.prefs.bypass_policy {
            1 => self.extra.bypass_session.contains(&computer_of(tab)),
            2 => self
                .extra
                .bypass_projects
                .contains(&project_bypass_key(tab)),
            _ => false,
        };
        remember && offered(tab.chat.connection).contains(&Mode::Full)
    }
    pub(crate) fn allow_tools(&mut self, id: u64, turn: u64, keys: Vec<u64>) -> Task<Msg> {
        Task::batch(
            keys.into_iter()
                .map(|key| self.respond(id, turn, key, Answer::Allow)),
        )
    }
    pub(crate) fn mode_act(&mut self, act: Act) -> Task<Msg> {
        if !self.current().governed() {
            return Task::none();
        }
        self.menu = None;
        self.cursor = None;
        let mut kept = Task::none();
        let t = self.tab();
        match act {
            // Asked every time, because nothing holds the assistant back after it.
            Act::Pick(Mode::Full)
                if t.rights.mode != Mode::Full
                    || t.awaits_yes()
                    || t.unarmed_full()
                    || t.refused_pick().is_some() =>
            {
                t.rights.asks = true;
                return Task::none();
            }
            Act::Pick(Mode::Full) => return focus(),
            Act::Pick(mode) if !offered(t.chat.connection).contains(&mode) => {}
            Act::Pick(mode) => {
                t.set_mode(mode);
                // Whoever wants to be asked here again takes the yes back.
                let (computer, project) = (computer_of(t), project_bypass_key(t));
                let id = t.id;
                self.extra.bypass_session.remove(&computer);
                self.extra.begin_full.remove(&computer);
                self.extra.bypass_projects.remove(&project);
                kept = self.keep_full(id, false)
            }
            Act::Full(yes) if t.awaits_yes() => return self.first_answer(yes),
            Act::Full(yes) => {
                if std::mem::take(&mut t.rights.asks) && yes {
                    if t.can_handle_tools() {
                        t.rights.full_turn = Some(t.turn);
                    }
                    t.set_mode(Mode::Full);
                    let (computer, key) = (computer_of(t), project_bypass_key(t));
                    let id = t.id;
                    match self.prefs.bypass_policy {
                        1 => {
                            self.extra.bypass_session.insert(computer);
                        }
                        2 => {
                            self.extra.bypass_projects.insert(key);
                            kept = self.keep_full(id, true)
                        }
                        _ => {}
                    }
                }
            }
            Act::Plan if !t.plans() => {}
            Act::Plan => {
                t.rights.plan ^= true;
                return focus();
            }
        }
        let t = self.current();
        if let Some(keys) = t.granted_tools()
            && (t.ssh.is_none() || self.ssh_writable())
        {
            let allow = self.allow_tools(t.id, t.turn, keys);
            return Task::batch([allow, kept, focus()]);
        }
        let id = t.id;
        if let Some(ask) = self.tab().mode_request() {
            let told = self.ssh_request(id, crate::ssh::Op::Mode, ask);
            return Task::batch([told, kept, focus()]);
        }
        Task::batch([kept, focus()])
    }
    /// "/plan" turns plan mode on or off. Words behind it are what to plan.
    pub(crate) fn plan_line(&mut self, words: &str) -> Task<Msg> {
        if words.is_empty() {
            return self.mode_act(Act::Plan);
        }
        let t = self.tab();
        t.rights.plan = true;
        t.draft = text_editor::Content::with_text(words);
        self.update(Msg::Send)
    }
    pub(crate) fn asks_full(&self) -> bool {
        self.page == Page::Chat && self.current().rights.asks
    }
    /// The question before full access.
    pub(crate) fn full_card(&self, c: Ink) -> Option<El<'_>> {
        if !self.asks_full() {
            return None;
        }
        let conn = self.current().chat.connection;
        let what = "Bu sohbette neredeyse hiçbir adımı sana sormaz. Projenin dışındakiler dahil her dosyayı değiştirebilir, her komutu çalıştırabilir ve internete bağlanabilir. Terminaldeki “bypass permissions” ile aynıdır.";
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let now = (self.current().can_handle_tools() && self.current().chat.mode != Mode::Full).then(|| {
            notice("warn", c.gold, "Bu yanıtta bekleyen ve yeni araç izinleri hemen onaylanır. Asistanın modu sonraki mesajda değişir.", c)
        });
        let there = self.far_place().map(|(_, _, name)| {
            let words = format!("Bu yetki uzak bilgisayarda geçerli olur: {name}");
            notice("warn", c.gold, words, c)
        });
        let unread = (conn == Connection::Codex).then(|| {
            let words = "Codex ayarlarında okunmasını yasakladığın dosyalar da bu modda açılır.";
            notice("warn", c.gold, words, c)
        });
        let scope = match self.prefs.bypass_policy {
            _ if self.current().awaits_yes() => {
                "Yeni sohbetler için bunu sen seçtin. Bu bilgisayarda Huddlemux kapanana kadar bir daha sorulmaz."
            }
            1 => {
                "Bu bilgisayarda açacağın yeni sohbetler de tam yetkiyle başlar, program kapanana kadar."
            }
            2 => {
                "Bu projede açacağın yeni sohbetler de tam yetkiyle başlar, program kapansa da. Geri almak için sohbette başka bir izin seç."
            }
            _ => "Yalnızca bu sohbet içindir ve Huddlemux kapanınca unutulur.",
        };
        let leave = Msg::from(Act::Full(false));
        let dialog = Dialog {
            sign: glyph("unlock", c.gold, 18.),
            title: format!("{} tam yetki verilsin mi?", to_name(conn)),
            body: column![what, now, there, unread, small(scope, c.muted)],
            bar: row![
                press("Vazgeç", Look::Outline, Some(leave.clone())),
                press("Tam yetki ver", Look::Danger, Some(Act::Full(true).into()))
            ],
            width: 480.,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
}
impl Tab {
    pub(crate) fn begin_full(&mut self) {
        self.rights.begin = Default::default();
        self.rights.mode = Mode::Full;
        self.chat.mode = Mode::Full
    }
    fn set_mode(&mut self, mode: Mode) {
        self.rights.begin.pick();
        self.rights.mode = mode;
        if mode != Mode::Full {
            self.rights.full_turn = None;
        } else if self.rights.full_turn == Some(self.turn) {
            // Codex fixes its sandbox at turn start. Claude may need a new process.
            // Keep attributing their reports to the mode they actually received.
            return;
        }
        if let Some(s) = &mut self.ssh {
            // An explicit retry can clear a refusal, never an outstanding RPC.
            s.asked = s
                .asked
                .take()
                .filter(|a| a.turn == self.turn && a.refused.is_none());
            return;
        }
        // Between two turns Claude Code cannot be set free. `arm_own` sees to that.
        let later = mode == Mode::Full && !self.busy && self.chat.connection.subscription();
        if self.changes_now()
            && !later
            && let Some(worker) = &self.worker
        {
            worker.pick(self.turn, mode);
            self.chat.mode = mode
        }
    }
}
/// A yes for this computer is none for another one.
pub(super) fn computer_of(t: &Tab) -> String {
    let space = t.ssh.as_ref().map(|far| &*far.space);
    space.map_or("", crate::ssh::list::computer_of).to_owned()
}
fn project_bypass_key(t: &Tab) -> String {
    match &t.ssh {
        Some(far) => far_key(&far.space),
        None => local_key(&t.chat.cwd.display().to_string()),
    }
}
pub(crate) fn far_key(space: &str) -> String {
    format!("ssh:{space}")
}
pub(crate) fn local_key(dir: &str) -> String {
    format!("local:{dir}")
}

#[cfg(test)]
mod tests;
