//! The line under the words: who answers, how hard it thinks, how freely it works and
//! how full the context is. A line that is too short gives up words, and what tells
//! most keeps its words longest.
use super::{Line, NARROW, effort_name, foot, modes, round};
use crate::lang::text;
use crate::{
    app::{App, Menu, Msg, Tab},
    fit::measure,
    kit::{badge, mark, ring, tip},
    layer::focusable,
    navigation::toggle,
    permit::Act,
    shortcuts::Do,
    theme::{Ink, control, weight},
    view::{El, glyph, short_name, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    font::Weight,
    widget::{Row, button, row, space, tooltip},
};

const CHIP: f32 = 30.;
/// Letters of a chip, its sign, and its arrow.
const SIZE: f32 = 13.;
const SIGN: f32 = 15.;
const ARROW: f32 = 14.;
/// Room at each side of a chip, between its parts, and between two chips.
const SIDE: f32 = 6.;
const APART: f32 = 6.;
const BETWEEN: f32 = 2.;
/// The badge of a direct API with the room before it.
const BADGE: f32 = 42.;
/// The buttons for files, commands, and voice dictation, and Stop beside Send. Stop keeps its room
/// also while nothing runs.
const PLUS: f32 = 3. * 34. + 2. * BETWEEN;
const ANSWERS: f32 = 70.;
const RING: f32 = 17.;
/// Behind the number of the ring: it counts what is left, as the quota does.
const LEFT: &str = " kaldı";

/// Which words the line has room for. A chip without its words keeps its sign.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Words {
    pub mode: bool,
    pub effort: bool,
    pub agents: bool,
    /// Without the words before it: "Codex · 5".
    pub agents_short: bool,
    pub plan: bool,
    pub full: bool,
    /// The arrows of all chips that open a menu.
    pub arrows: bool,
    /// The button that puts the message into clear words.
    pub tidy: bool,
}
/// Shares out what is free. The needs stand in the order of `Words`; the first one is
/// served first.
fn share(mut free: f32, needs: [f32; 5]) -> Words {
    let [mode, effort, plan, full, arrows] = needs.map(|need| {
        let fits = need <= free;
        if fits {
            free -= need
        }
        fits
    });
    Words {
        mode,
        effort,
        agents: false,
        agents_short: false,
        plan,
        full,
        arrows,
        tidy: false,
    }
}
fn wide(words: &str) -> f32 {
    measure(&crate::lang::say(words), SIZE, weight(Weight::Medium)).ceil()
}
pub(super) fn label<'a>(words: impl Into<String>, ink: Color) -> El<'a> {
    text(words.into())
        .size(SIZE)
        .font(weight(Weight::Medium))
        .color(ink)
        .wrapping(text::Wrapping::None)
        .into()
}
pub(super) fn sign<'a>(name: &str, ink: Color) -> El<'a> {
    glyph(name, ink, SIGN)
}
/// The arrow of a chip that opens a menu, where the line has room for it.
pub(super) fn arrow<'a>(words: Words, c: Ink) -> Option<El<'a>> {
    words.arrows.then(|| glyph("down", c.muted, ARROW))
}
pub(super) fn chip<'a>(body: Row<'a, Msg>, msg: Msg, open: bool, hint: String) -> El<'a> {
    let model = matches!(msg, Msg::Menu(Menu::Model));
    let face = button(body.spacing(APART).align_y(Center).height(Fill))
        .padding([0., SIDE])
        .height(CHIP)
        .style(move |theme, status| {
            let c = crate::theme::colors(theme);
            let mut style = control(theme, status, false);
            if open {
                style.background = Some(c.active.into());
                style.border = style.border.width(1).color(c.line());
            } else if model {
                if status == button::Status::Active {
                    style.background = Some(c.sunken.into());
                }
                style.border = style.border.width(1).color(c.edge);
            }
            style
        })
        .on_press(msg.clone());
    tip(focusable(face.into(), msg), hint, tooltip::Position::Top)
}

impl Tab {
    /// The model of the next message, as a command takes it. None while the
    /// choice is left to the provider and it has not told its own.
    pub(crate) fn model_id(&self) -> Option<&str> {
        let known = |id: &str| !matches!(id, "" | "auto" | "otomatik");
        let current = self.options.model.current.as_str();
        let own = [
            self.picked("model"),
            Some(current).filter(|id| !id.is_empty()),
            Some(self.state.model.as_str()).filter(|id| known(id)),
            self.chat.model.as_deref(),
        ];
        own.into_iter().flatten().next().filter(|id| known(id))
    }
    /// The same model by the name its provider or people give it.
    pub(super) fn model_name(&self) -> Option<String> {
        let id = self.model_id()?;
        let mut items = self.options.model.items.iter();
        let title = items.find(|(i, _)| i == id).map_or(id, |(_, title)| title);
        Some(crate::titles::model(title))
    }
    /// The mode that an ACP agent brought itself.
    pub(super) fn own_mode(&self) -> Option<&str> {
        let mode = &self.options.mode;
        // Until the agent has told the one of this chat, its own settings count.
        let id = self.picked("mode").unwrap_or(&mode.current);
        if id.is_empty() {
            return None;
        }
        let item = mode.items.iter().find(|(i, _)| i == id);
        let title = item.map_or(id, |(_, title)| title);
        (!mode.items.is_empty()).then_some(title)
    }
}
impl App {
    pub(super) fn controls(&self, c: Ink) -> El<'_> {
        let opens = |sign, hint, menu| {
            let open = self.menu == Some(menu);
            toggle(sign, hint, Msg::Menu(menu), open, c)
        };
        let mut bar = row![
            opens("plus", "Fotoğraf veya dosya ekle", Menu::Add),
            opens("slash", "Komutlar", Menu::Commands),
            (!self.prefs.simple || self.extra.suite.voice_listening).then(|| toggle(
                "mic",
                "Sesli dikte (/voice)",
                crate::suite::Act::VoiceStart.into(),
                self.extra.suite.voice_listening,
                c
            ))
        ]
        .spacing(BETWEEN)
        .align_y(Center);
        let words = self.worded();
        for chip in self.chips(words, c) {
            bar = bar.push(chip)
        }
        bar.push(space().width(Fill))
            .push(self.tidy_chip(words.tidy, c))
            .push(self.context_ring(words, c))
            .push(self.answers(c))
            .into()
    }
    /// The first chip: the model, or who answers while its model is not known. The
    /// start page has already named the assistant above the box.
    fn who(&self) -> String {
        let t = self.current();
        let most = if self.chat_width() < NARROW { 16 } else { 30 };
        match t.model_name() {
            Some(name) => crate::view::cut(&name, most),
            None if self.starts() && self.names_partners() => "Model: otomatik".into(),
            None => short_name(t.chat.connection).into(),
        }
    }
    /// Whose account answers, where there is more than one and room to say it.
    fn whose(&self) -> Option<String> {
        let most = if self.chat_width() < NARROW { 0 } else { 14 };
        let name = self.account_name(self.current()).filter(|_| most > 0);
        name.map(|name| crate::view::cut(name, most))
    }
    /// The gauges stand in the line, or come with the first answer.
    fn gauges(&self) -> bool {
        self.current().show_hud && self.prefs.gauges != 2
    }
    /// What the words of the next chips may take.
    pub(super) fn worded(&self) -> Words {
        let t = self.current();
        let width = self.chat_width();
        let bare = 2. * SIDE + SIGN + BETWEEN;
        let api = t.chat.connection.api();
        let account = self.whose().map_or(0., |name| APART + wide(&name));
        let who = bare + APART + wide(&self.who()) + account + if api { BADGE } else { 0. };
        let (mut taken, mut arrows) = (who, 1.);
        let (mut needs, mut kept) = ([0.; 5], false);
        let agents = !self.prefs.simple && self.can_limit_agents();
        if agents {
            taken += bare;
            arrows += 1.;
        }
        if let Some(level) = self.chip_effort() {
            taken += bare;
            arrows += 1.;
            // Its words stand in the place of the sign.
            needs[1] = wide(&effort_word(&level)) - SIGN
        }
        if let Some(own) = t.own_mode().filter(|_| width >= NARROW && !t.governed()) {
            taken += 2. * SIDE + BETWEEN + wide(&crate::view::cut(own, 16));
            arrows += 1.
        }
        if let Some((_, name)) = self.mode_shown() {
            let plan = t.plans() && (!self.prefs.simple || t.rights.plan);
            taken += if plan { 2. * bare } else { bare };
            // Whoever plans has to see it, so the others give up their words first.
            kept = plan && (t.rights.plan || width >= NARROW);
            let word = if plan { APART + wide(modes::PLAN) } else { 0. };
            taken += if kept { word } else { 0. };
            arrows += 1.;
            needs[0] = APART + wide(&crate::view::cut(name, modes::NAMED));
            needs[2] = if kept { 0. } else { word }
        }
        if self.gauges() && !t.docs.is_empty() && t.state.context_snapshot().percent().is_some() {
            taken += 2. * SIDE + RING + BETWEEN;
            if width >= NARROW && self.show_context_percent() {
                let number = |words: &str| measure(words, 12., crate::theme::face());
                taken += APART + number("%88");
                needs[3] = number(LEFT)
            }
        }
        needs[4] = arrows * (APART + ARROW);
        // Leave a little space between the last chip and the send controls
        // even when several text runs round up during layout.
        let rest = 2. * super::BESIDE + PLUS + ANSWERS + 2. * BETWEEN + APART;
        let live = if self.live_button() {
            super::ROUND + 6.
        } else {
            0.
        };
        let force = if self.force_button() {
            super::ROUND + 6.
        } else {
            0.
        };
        let mut free = width - rest - taken - live - force;
        // It keeps its room, or the others would lose their words while somebody writes. Only
        // a very short line gives it none before it is there.
        let own = self.prefs.reading.tidy;
        let left = free - needs[0] - needs[1];
        if own && (left >= bare || self.tidies()) {
            free -= bare
        }
        let name = APART + wide(super::tidy::NAME);
        // Who does the work and how many say more than the name of a button.
        let brief = self.limit_short().filter(|_| agents);
        let short = brief.map_or(0., |words| APART + wide(&words));
        let named = own && left >= bare + name + short;
        if named {
            free -= name
        }
        let label = if agents {
            APART + wide(&self.limit_label())
        } else {
            0.
        };
        let room = free - needs[0] - needs[1];
        let show = agents && room >= label;
        let used = if show {
            label
        } else if room >= short {
            short
        } else {
            0.
        };
        let mut words = share(free - used, needs);
        words.tidy = named;
        words.agents = show;
        words.plan |= kept;
        words.agents_short = !show && short > 0. && room >= short;
        words
    }
    /// Who answers and how hard it thinks.
    fn chips(&self, words: Words, c: Ink) -> Vec<El<'_>> {
        let t = self.current();
        let conn = t.chat.connection;
        let later = if t.picks.is_empty() {
            ""
        } else {
            "\nÇalışan yanıt değişmez, sonraki mesajda geçerli olur."
        };
        let hint = |what: String| format!("{what}{later}");
        let account = self.account_name(t);
        let account = account.map_or_else(String::new, |whose| format!("\n{whose} hesabı"));
        let model = row![
            mark(conn.provider(), SIGN, c),
            label(self.who(), c.fg),
            self.whose().map(|name| label(name, c.muted)),
            conn.api().then(|| badge("API", c.gold)),
            arrow(words, c)
        ];
        let open = |menu| self.menu == Some(menu);
        let mut chips = vec![chip(
            model,
            Msg::Menu(Menu::Model),
            open(Menu::Model) || open(Menu::Providers),
            hint(Do::Model.hint(&match t.model_id() {
                Some(id) => format!("Asistan ve model: {}, {id}{account}", conn.label()),
                None => format!("Asistan ve model: {}{account}", conn.label()),
            })),
        )];
        if let Some(level) = self.chip_effort() {
            let (word, what) = (effort_word(&level), effort_name(&level));
            let face = match words.effort {
                true => label(word, c.muted),
                false => sign("think", c.muted),
            };
            chips.push(chip(
                row![face, arrow(words, c)],
                Msg::Menu(Menu::Effort),
                open(Menu::Effort),
                hint(Do::Effort.hint(&format!("Çaba düzeyi: {what}"))),
            ))
        }
        if !self.prefs.simple && self.can_limit_agents() {
            let name = self.limit_label();
            let note = if conn.profile().is_some() {
                "Sınır sonraki mesajda agy’ye talimat olarak iletilir."
            } else {
                "Bu sohbetin sonraki mesajında geçerli olur."
            };
            let title = if words.agents {
                Some(name.clone())
            } else {
                self.limit_short().filter(|_| words.agents_short)
            };
            chips.push(chip(
                row![
                    sign("agent", c.muted),
                    title.map(|title| label(title, c.muted)),
                    arrow(words, c)
                ],
                Msg::Menu(Menu::AgentLimit),
                open(Menu::AgentLimit) || open(Menu::CustomLimit),
                format!("{name}\n{note}"),
            ))
        }
        if let Some(own) = t
            .own_mode()
            .filter(|_| self.chat_width() >= NARROW && !t.governed())
        {
            chips.push(chip(
                row![label(crate::view::cut(own, 16), c.muted), arrow(words, c)],
                Msg::Menu(Menu::Mode),
                open(Menu::Mode),
                hint(modes::OWN.into()),
            ))
        }
        chips.extend(self.mode_chips(words, c));
        chips
    }
    /// What a typed `/effort` picks.
    pub(crate) fn effort_typed(&self, words: &str) -> String {
        let t = self.current();
        if t.chat.connection.profile().is_some() {
            let q = crate::seek::plain(words);
            let canonical = huddlemux_core::catalog::typed(words, None).unwrap_or_default();
            let found = t.options.effort.items.iter().find(|(id, title)| {
                crate::seek::plain(id) == q
                    || crate::seek::plain(title) == q
                    || crate::seek::plain(&crate::lang::say(title)) == q
                    || (!canonical.is_empty()
                        && (id.eq_ignore_ascii_case(&canonical)
                            || title.eq_ignore_ascii_case(&canonical)))
            });
            return found.map_or_else(|| words.into(), |(id, _)| id.clone());
        }
        // An older SSH host takes a level or ultracode, and an agent has words of its own.
        if t.ssh.is_some() && !self.ssh_takes_both() {
            return huddlemux_core::catalog::typed(words, None).unwrap_or_else(|| "auto".into());
        }
        let now = t.next_chat().effort;
        huddlemux_core::catalog::typed(words, now.as_deref()).unwrap_or_else(|| "auto".into())
    }
    /// The effort of the next message, when its model lets one choose.
    fn chip_effort(&self) -> Option<String> {
        if self.prefs.simple {
            None
        } else {
            self.effort_level()
        }
    }
    pub(crate) fn effort_level(&self) -> Option<String> {
        self.effort_of(self.current())
    }
    /// The effort a chat works with. One over SSH has to be the one in view.
    pub(crate) fn effort_of(&self, t: &Tab) -> Option<String> {
        let list = &t.options.effort;
        if t.chat.connection.profile().is_some() {
            let level = t.picked("effort").unwrap_or(&list.current);
            return (!list.items.is_empty() || !t.options_ready).then(|| level.to_owned());
        }
        if t.ssh.is_some() {
            let chat = t.next_chat();
            return self.ssh_has_effort().then(|| {
                use huddlemux_core::catalog::{join, parts};
                let (picked, ultra) = parts(chat.effort.as_deref().unwrap_or_default());
                let live = parts(&t.state.effort).0.filter(|_| t.picks.is_empty());
                let level = picked
                    .or(live)
                    .map(str::to_owned)
                    .or_else(|| self.ssh_default_effort(t));
                join(level.as_deref(), ultra).unwrap_or_default()
            });
        }
        let model = self.library.catalog.current(&t.next_chat());
        (!model.levels.is_empty()).then(|| t.effort(&model))
    }
    // Keep the ring clickable even when Details already shows the number.
    fn show_context_percent(&self) -> bool {
        !self.panel_shows(crate::panel::Tab::Details)
            || self.detail_folded("context")
            || self
                .current()
                .state
                .context_snapshot()
                .percent()
                .is_some_and(|used| used >= 80.)
    }
    /// How much room the context window has left. It belongs to the chat, so it has no colour of
    /// an assistant.
    fn context_ring(&self, words: Words, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        if t.docs.is_empty() || !self.gauges() {
            return None;
        }
        let context = t.state.context_snapshot();
        let used = context.percent()?;
        let left = (100. - used).clamp(0., 100.);
        let tone = foot::tone(used, c);
        let ink = if tone == c.muted { c.fg } else { tone };
        let number = (self.chat_width() >= NARROW && self.show_context_percent()).then(|| {
            let after = if words.full { LEFT } else { "" };
            small(format!("%{left:.0}{after}"), tone)
        });
        let body = row![ring(left as f32 / 100., ink, c.edge, RING), number];
        Some(chip(
            body,
            crate::suite::Act::Open(crate::suite::DialogKind::Context).into(),
            false,
            format!(
                "{} · {}",
                crate::lang::pick("Bağlam boyutu", "Context size"),
                context.label(false)
            ),
        ))
    }
    /// Stop keeps its place beside Send for the whole turn.
    fn answers(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let command = self.drafted() != Line::Message;
        let message = !t.makes()
            && (t.ssh.is_none() || self.ssh_writable())
            && (!t.busy || (t.response.is_some() && !t.cancelled))
            && (t.pictures.is_empty() || self.no_pictures().is_none());
        let ready = self.writes() && !t.loading && t.transfer.is_none() && (command || message);
        let send = ready.then_some(Msg::Send);
        // What stands in the box is an answer, or an answer was chosen above it.
        let asked = self
            .boxed()
            .or_else(|| self.asked().filter(|_| t.draft.is_empty()));
        if let (Some((key, _)), false) = (asked, command) {
            let last = t.front().is_none_or(|r| t.reply.last(&r.ask));
            let keys = self.prefs.send_keys();
            let (sign, hint) = if last {
                ("up", format!("Soruyu yanıtla ({keys})"))
            } else {
                ("next", format!("Sonraki soru ({keys})"))
            };
            // What stands in the box counts before what was chosen above it.
            let boxed = !t.draft.is_empty();
            let go = boxed.then_some(Msg::Send);
            let go = go.or_else(|| self.settled().then_some(Msg::Permit(key, Act::Go)));
            return self.ending(sign, hint, go, c);
        }
        let (sign, hint) = match command {
            true => (
                "up",
                format!("Komutu çalıştır ({})", self.prefs.send_keys()),
            ),
            // The box says the same where the words would be.
            _ if self.only_read() => ("up", crate::ssh::READS.to_owned()),
            _ => self.send_face(),
        };
        self.ending(sign, hint, send, c)
    }
    fn live_button(&self) -> bool {
        !self.prefs.direct
            && !self.pastes()
            && self.chat_width() >= 580.
            && self.current().steers_draft()
    }
    fn force_button(&self) -> bool {
        let t = self.current();
        self.chat_width() >= 620.
            && !self.pastes()
            && t.followups.queue.rows().is_empty()
            && self.offers_interrupt()
    }
    /// Keep Stop and Send in place when the live shortcut appears.
    fn ending(&self, sign: &str, hint: String, go: Option<Msg>, c: Ink) -> El<'_> {
        let live = (sign == "queue" && go.is_some() && self.live_button()).then(|| {
            let keys = self.prefs.other_keys();
            let t = self.current();
            let action = Msg::Queue(crate::follow::Action::SteerHere(t.id, t.turn));
            tip(
                round("push", false, Some(action), c),
                format!("Yanıta ilet ({keys})"),
                tooltip::Position::Top,
            )
        });
        let force = (matches!(go, Some(Msg::Send))
            && self.force_button()
            && self.drafted() == Line::Message)
            .then(|| {
                let t = self.current();
                let action = Msg::Queue(crate::follow::Action::Interrupt(t.id, t.turn, None));
                tip(
                    round("bolt", false, Some(action), c),
                    super::queue::FORCE_HINT,
                    tooltip::Position::Top,
                )
            });
        let send = tip(round(sign, true, go, c), hint, tooltip::Position::Top);
        row![force, live, self.stop(c), send]
            .spacing(6)
            .align_y(Center)
            .into()
    }
    fn stop(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        (t.busy || t.makes()).then(|| {
            let msg = (!t.cancelled).then_some(Msg::Cancel);
            let hint = Do::Stop.hint("Durdur");
            tip(round("stop", false, msg, c), hint, tooltip::Position::Top)
        })
    }
}
/// The level, or what the menu is about while the model decides.
fn effort_word(level: &str) -> String {
    match level {
        "" | "auto" => "Çaba".into(),
        _ => effort_name(level),
    }
}

#[cfg(test)]
mod tests;
