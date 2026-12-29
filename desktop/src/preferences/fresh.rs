//! What a new chat begins with. Settings → Sohbet and the welcome page draw the same rows,
//! so neither of them can say something else.
use super::Set;
use crate::{
    app::{App, Msg},
    composer::{
        begin::{FIXABLE, MODE, costly, lasting},
        effort_name,
    },
    kit::{group, pick, segmented, setting, switch},
    probes::programs,
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::{
    chat::Chat,
    connection::Connection,
    hands::{By, Choice},
    mode::{Mode, offered},
};
use iced::widget::{Column, column, row};
use std::fmt;

pub(crate) const ALL: [Mode; 5] = [
    Mode::Ask,
    Mode::Edits,
    Mode::Auto,
    Mode::Full,
    Mode::Provider,
];
const NOTE: &str =
    "Bu bilgisayarda ve SSH ile açtığın yeni sohbetlerde geçerlidir. Açık sohbetler değişmez.";
const DECIDES: &str = "Asistan seçer";
const COSTLY: &str = "Bu çaba kotanı hızlı tüketir.";
pub(crate) const HANDS: &str = "Claude’un alt ajanları";

/// A choice in a menu. None is what the assistant would take by itself.
#[derive(Clone, PartialEq)]
struct One(Option<String>, String);
impl fmt::Display for One {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}
#[derive(Clone, PartialEq)]
struct Who(Connection);
impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(short_name(self.0))
    }
}

/// One sentence on what the assistant may do then.
pub(crate) fn about(mode: Mode) -> &'static str {
    match mode {
        Mode::Provider => "Her asistanın kendi ayarları neyse o geçerli olur.",
        Mode::Full => "Hiç sormaz. Proje dışındaki dosyalar ve komutlar da serbesttir.",
        mode => mode.hint(Connection::Claude),
    }
}

impl App {
    /// Picks a mode for new chats. Full access asks first.
    pub(crate) fn begin_mode_msg(&self, mode: Mode) -> Msg {
        let now = self.prefs.begin.mode;
        match mode == Mode::Full && now != Mode::Full {
            true => crate::welcome::Act::Full(None).into(),
            false => self.prefs.begin.clone().with_mode(mode).into(),
        }
    }
    pub(super) fn begin_settings(&self, c: Ink) -> El<'_> {
        let mode = self.prefs.begin.mode;
        let modes = pick(
            ALL.map(Word).to_vec(),
            Some(Word(mode)),
            |one| self.begin_mode_msg(one.0),
            c,
        );
        let rows = self.begin_rows(c).into_iter().map(Some);
        let rows = rows.chain([Some(setting(MODE, about(mode), modes, c))]);
        column![group("Yeni sohbetler", rows, c), small(NOTE, c.muted)]
            .spacing(10)
            .into()
    }
    /// The assistant, its model and its effort.
    fn begin_rows(&self, c: Ink) -> Vec<El<'_>> {
        let begin = &self.prefs.begin;
        let how = [("Son kullandığım", false), ("Hep aynı", true)]
            .map(|(title, on)| (title, begin.fixed == on, self.prefs.fix(on).into()));
        let hint = match begin.fixed {
            true => "Her yeni sohbet aşağıda seçtiklerinle başlar.",
            false => {
                "En son hangi asistanı, modeli ve çabayı kullandıysan. SSH sohbetlerinde modeli asistan seçer."
            }
        };
        let mut rows = vec![setting("Asistan ve model", hint, segmented(how, c), c)];
        if begin.fixed {
            rows.extend(self.begin_fixed(c))
        }
        rows
    }
    /// The assistant, and the model of each of the two that have a list of them here.
    pub(crate) fn begin_fixed(&self, c: Ink) -> Vec<El<'_>> {
        let begin = &self.prefs.begin;
        let who = self.begin_partners().into_iter().map(Who).collect();
        let who = pick(
            who,
            begin.partner().map(Who),
            |one| self.prefs.begin.clone().with_partner(one.0).into(),
            c,
        );
        let hint = "Bir bilgisayarda kurulu değilse açık sohbetin asistanı seçilir.";
        let who = setting("Asistan", hint, who, c);
        let models = FIXABLE.map(|conn| self.begin_model(conn, c));
        std::iter::once(who).chain(models).collect()
    }
    fn begin_model(&self, conn: Connection, c: Ink) -> El<'_> {
        let now = self.prefs.begin.choice(conn);
        let hint = match costly(now.1) {
            true => COSTLY,
            false => "Model ve çaba",
        };
        let begin = self.prefs.begin.clone();
        let set = move |model, effort| begin.clone().with_choice(conn, model, effort).into();
        setting(
            title(conn),
            hint,
            self.model_and_effort(conn, now, set, c),
            c,
        )
    }
    /// Two menus. None is what the assistant would take by itself.
    fn model_and_effort(
        &self,
        conn: Connection,
        (model, effort): (Option<&str>, Option<&str>),
        set: impl Fn(Option<String>, Option<String>) -> Msg + Clone + 'static,
        c: Ink,
    ) -> El<'_> {
        let (model, effort) = (model.map(str::to_owned), effort.map(str::to_owned));
        let first = || One(None, DECIDES.into());
        let menu = |all: Vec<One>, now: One| {
            let mut all: Vec<_> = std::iter::once(first()).chain(all).collect();
            if !all.contains(&now) {
                all.push(now.clone())
            }
            (all, now)
        };
        let one = |id: &String| One(Some(id.clone()), crate::titles::model(id));
        let models = self.begin_models(conn).iter().map(one).collect();
        let (all, now) = menu(models, model.as_ref().map_or_else(first, one));
        let choose = set.clone();
        // Another model has other levels.
        let models = pick(all, Some(now), move |one| choose(one.0, None), c);
        let one = |level: &String| One(Some(level.clone()), effort_name(level));
        let levels = self.begin_levels(conn, model.as_deref());
        let levels = levels.iter().map(one).collect();
        let (all, now) = menu(levels, effort.as_ref().map_or_else(first, one));
        let levels = pick(all, Some(now), move |one| set(model.clone(), one.0), c);
        row![models, levels].spacing(8).into()
    }
    /// Who does the work that Claude Code hands out.
    pub(crate) fn hands_row(&self, c: Ink) -> El<'_> {
        let now = &self.prefs.agent_limits.hands;
        let hint = match now.by {
            By::Own => "Claude işi kendi alt ajanlarına verir.",
            By::Codex => "Claude yönetir, işi Codex yapar. Claude’un kendi alt ajanları kapanır.",
            By::Both => "Claude her iş için kendi alt ajanını ya da Codex’i seçer.",
        };
        let all = By::ALL.map(|by| {
            let choice = Choice { by, ..now.clone() };
            (by.label(), now.by == by, Set::Hands(choice).into())
        });
        setting(HANDS, hint, segmented(all, c), c)
    }
    pub(super) fn hands_settings(&self, c: Ink) -> Vec<El<'_>> {
        let mut rows = vec![self.hands_row(c)];
        let choice = &self.prefs.agent_limits.hands;
        if choice.by != By::Own {
            let now = (choice.model.as_deref(), choice.effort.as_deref());
            let hint = match () {
                _ if costly(now.1) => COSTLY,
                _ if !self.diagnostics.installed(Connection::Codex) => {
                    "Codex bu bilgisayarda bulunamadı. Kurup oturum açman gerekir."
                }
                _ => "Boş bırakırsan Codex’in kendi ayarı geçerli olur.",
            };
            let by = choice.by;
            let set = move |model, effort| Set::Hands(Choice { by, model, effort }).into();
            let menus = self.model_and_effort(Connection::Codex, now, set, c);
            rows.push(setting("Codex alt ajanlarının modeli", hint, menus, c))
        }
        rows
    }
    /// Whoever is on this computer or on one that is connected, and the one that is chosen.
    fn begin_partners(&self) -> Vec<Connection> {
        let chosen = self.prefs.begin.partner();
        let here = |c: &Connection| {
            chosen == Some(*c) || self.diagnostics.installed(*c) || self.ssh_has_program(*c)
        };
        let all: Vec<_> = programs().filter(here).collect();
        match all.is_empty() {
            true => FIXABLE.to_vec(),
            false => all,
        }
    }
    /// The models of this computer, and those that only another one has.
    fn begin_models(&self, conn: Connection) -> Vec<String> {
        let chat = blank(conn, None);
        let here = self.library.catalog.models(&chat).into_iter().map(|m| m.id);
        let mut all: Vec<_> = here.collect();
        for (name, _) in self.ssh_catalogs(conn) {
            if !all.contains(&name) {
                all.push(name)
            }
        }
        all
    }
    fn begin_levels(&self, conn: Connection, model: Option<&str>) -> Vec<String> {
        let chat = blank(conn, model);
        let known = self.library.catalog.models(&chat);
        let here = model.is_none_or(|model| known.iter().any(|m| m.id == model));
        let there = || {
            self.ssh_catalogs(conn)
                .find(|(name, _)| Some(&**name) == model)
        };
        lasting(match here {
            true => self.library.catalog.current(&chat).levels,
            false => there().map_or_else(
                || self.library.catalog.current(&chat).levels,
                |(_, levels)| levels,
            ),
        })
    }
    /// Sub-agents on or off, here and over SSH.
    pub(super) fn agents_switch(&self, c: Ink) -> El<'_> {
        let one = |ssh: bool| -> Column<'_, Msg> {
            let off = self.prefs.agent_limits.off(ssh);
            let name = if ssh { "SSH" } else { "Bu bilgisayar" };
            column![
                small(name, c.muted),
                switch(!off, Set::AgentsOff(ssh, !off).into(), c)
            ]
            .spacing(6)
            .width(106)
        };
        let both = row![one(false), one(true)].spacing(12);
        setting(AGENTS, AGENTS_HINT, both, c)
    }
}
pub(crate) const AGENTS: &str = "Alt ajanlara izin ver";
const AGENTS_HINT: &str = "Kapalıyken asistan işi tek başına yapar, daha az bellek ve kota harcar. Antigravity’nin böyle bir ayarı yok, ona yalnızca söylenir.";

#[derive(Clone, PartialEq)]
struct Word(Mode);
impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.label())
    }
}
fn title(conn: Connection) -> &'static str {
    match conn {
        Connection::Claude => "Claude Code",
        conn => short_name(conn),
    }
}
fn blank(conn: Connection, model: Option<&str>) -> Chat {
    let empty = |model| Chat::at(conn, Default::default(), model).ok();
    let chat = empty(model.map(str::to_owned)).or_else(|| empty(None));
    chat.expect("a new chat")
}
/// The assistants that do not know this mode, among those that are here.
pub(crate) fn unknowing(a: &App, mode: Mode) -> Vec<Connection> {
    let here = programs().filter(|c| a.diagnostics.installed(*c) || a.ssh_has_program(*c));
    here.filter(|c| !offered(*c).contains(&mode)).collect()
}
