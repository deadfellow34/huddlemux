//! The first tab of the panel: how the open chat stands. How full its context is, what is
//! left of the quota, what it has used, its sub-agents and its plan, and with what and where
//! it works. What it changed stands among the changes (git/panel.rs).
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Tab},
    composer::{TRACK, effort_name, lasting, tone},
    diff::{self, Change},
    fit::fit,
    kit::{self, Look, SCROLL_LANE, heading, mark, press, scroll, tip},
    layer::focusable,
    navigation::{small_tool, tool},
    panel,
    sidebar::act,
    story::plan,
    theme::{Ink, control, surface, weight},
    turn::Attempt,
    view::{El, glyph, small},
};
use huddlemux_core::{
    allowance::pct, connection::Connection, git::status::Head, remote::bridge::commands::FEATURE,
    stream::CommandInfo, sysinfo::HostHealth, time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{
        Column, Row, button, column, container, progress_bar, row, space, text_editor, tooltip,
    },
};
mod assistants;
mod heavy;
mod reveal;
mod spent;
#[cfg(test)]
mod tests;

/// Files in the list. A chat that touched more is better read in the changes.
const FILES: usize = 40;
/// Width of the names in the list of facts.
const NAME: f32 = 78.;
/// The context is so full that making room is worth an offer.
const FULL: f64 = 60.;
/// Parts that nobody needs every day. They stay folded until somebody opens them, which is
/// noted with this word before their name.
const QUIET: [&str; 2] = ["hotspots", "tools"];
const OPENED: &str = "open:";
/// The command with which an assistant makes a summary of the older messages.
const COMPACT: &str = "compact";

#[derive(Clone, Debug)]
pub enum Act {
    /// Opens the panel.
    Open,
    Compact,
    /// Collapses or expands one section card in the details sidebar.
    Toggle(&'static str),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Aside(act)
    }
}

/// A file the chat has touched, with the lines of all its steps.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Touched {
    path: String,
    change: Change,
    added: u32,
    removed: u32,
}
/// The path below the folder of the chat, with one kind of slash.
pub(crate) fn below(path: &str, dir: &str) -> String {
    let slashes = |text| huddlemux_core::editors::plain(text).replace('\\', "/");
    let (path, dir) = (slashes(path), slashes(dir));
    let rest = path.strip_prefix(dir.trim_end_matches('/'));
    match rest.and_then(|rest| rest.strip_prefix('/')) {
        Some(rest) if !dir.is_empty() => rest.to_owned(),
        _ => path,
    }
}
/// What the steps of the chat changed, the latest first, with those of the assistants before.
fn touched(t: &Tab, dir: &str) -> Vec<Touched> {
    let former = t.former.iter().rev().flat_map(|f| f.files.iter().cloned());
    merged_files(touched_in(&t.docs, dir), former.collect())
}
/// The same for the steps in these messages.
pub(crate) fn touched_in(docs: &[crate::app::Doc], dir: &str) -> Vec<Touched> {
    let attempts = docs.iter().rev().filter_map(|d| d.attempt.as_ref());
    // Going back, the first change that is met of a file is its last one.
    let files = attempts.flat_map(|a| a.steps.iter().rev().flat_map(|s| s.files.iter().rev()));
    let files = files.map(|file| Touched {
        path: below(&file.path, dir),
        change: file.change,
        added: file.added,
        removed: file.removed,
    });
    merged_files(Vec::new(), files.collect())
}
/// Puts older changes behind newer ones. Each file stands there once.
pub(crate) fn merged_files(mut newer: Vec<Touched>, older: Vec<Touched>) -> Vec<Touched> {
    for file in older {
        let Some(known) = newer.iter_mut().find(|f| f.path == file.path) else {
            newer.push(file);
            continue;
        };
        known.added = known.added.saturating_add(file.added);
        known.removed = known.removed.saturating_add(file.removed);
        // Written first and edited later: still a new file.
        if file.change == Change::Created && known.change == Change::Edited {
            known.change = Change::Created
        }
    }
    newer
}
/// "82 bin", also for a number that is not exact.
fn many(n: u64) -> String {
    crate::busy_line::tokens(n)
}
/// A part of the panel under its name. `beside` stands at the right edge.
pub(crate) fn part<'a>(
    title: &'a str,
    beside: Option<El<'a>>,
    body: impl Into<El<'a>>,
    c: Ink,
) -> Option<El<'a>> {
    let head = row![heading(title, c), space().width(Fill), beside];
    let head = head.align_y(Center).height(20);
    Some(column![head, body.into()].spacing(8).into())
}
pub(crate) fn gauge<'a>(share: f64, ink: Color, track: Color) -> El<'a> {
    progress_bar(0. ..=100., share.clamp(0., 100.) as f32)
        .girth(6)
        .style(move |_| progress_bar::Style {
            background: track.into(),
            bar: ink.into(),
            border: iced::Border::default().rounded(3),
        })
        .into()
}
/// Quiet as long as nothing runs out.
fn told(used: f64, c: Ink) -> Color {
    let tone = tone(used, c);
    if tone == c.muted { c.fg } else { tone }
}
/// The context is told as the quota is: both say how much is left, and both bars grow shorter.
pub(crate) fn left(used: f64) -> String {
    format!("%{:.0} kaldı", (100. - used).clamp(0., 100.))
}
fn fact<'a>(name: &'a str, value: impl Into<El<'a>>, c: Ink) -> El<'a> {
    row![
        container(small(name, c.muted)).width(NAME),
        container(value).width(Fill)
    ]
    .spacing(10)
    .align_y(Center)
    .into()
}
fn words<'a>(value: impl Into<String>, c: Ink) -> El<'a> {
    fit(value).size(13.).color(c.fg).width(Fill).into()
}
/// The sub-agents of a connection that was lost, until the new one tells of them.
fn last_seen(agents: &[huddlemux_core::agents::Agent], c: Ink) -> El<'_> {
    let words = crate::lang::pick(
        "Son görülen durum · canlı veri bekleniyor",
        "Last seen · awaiting live data",
    );
    let rows = agents.iter().map(|agent| {
        let title = crate::fit::own(agent.name()).size(13.).color(c.fg);
        let used = agent
            .tokens
            .map(|n| small(format!("{} token", many(n)), c.muted));
        let title = crate::story::crew::titled(agent, title);
        let settings = crate::story::crew::settings_line(agent, c);
        column![title, settings, used].spacing(2).into()
    });
    column![small(words, c.gold), Column::with_children(rows).spacing(9)]
        .spacing(9)
        .into()
}
/// The computer is about to run out of something. The limits are those of `health_view`.
fn scarce(h: &HostHealth) -> bool {
    let load = match h.load.strip_suffix('%') {
        Some(pct) => pct.parse::<f32>().is_ok_and(|v| v >= 90.),
        None => h.load.parse::<f32>().is_ok_and(|v| v >= 6.),
    };
    load || h.ram_pct.is_some_and(|n| n >= 85) || h.disk_free_gb.is_some_and(|gb| gb < 10)
}
fn health_view<'a>(h: &HostHealth, c: Ink) -> El<'a> {
    let mut items: Vec<El<'a>> = Vec::new();
    let mut warnings: Vec<&'static str> = Vec::new();
    if !h.load.is_empty() {
        let (label, high) = match h.load.strip_suffix('%') {
            Some(pct) => (
                if crate::lang::english() {
                    format!("CPU {pct}%")
                } else {
                    format!("CPU %{pct}")
                },
                pct.parse::<f32>().is_ok_and(|v| v >= 90.),
            ),
            None => (
                format!("Yük {}", h.load),
                h.load.parse::<f32>().is_ok_and(|v| v >= 6.),
            ),
        };
        let color = if high { c.gold } else { c.fg };
        let t = text(label)
            .size(13)
            .font(weight(if high { Weight::Medium } else { Weight::Normal }))
            .color(color);
        items.push(t.into());
    }
    if let Some(ram) = h.ram_pct {
        let (color, bold) = if ram >= 95 {
            warnings.push("RAM kullanımı kritik (%95 üstü)");
            (c.red, true)
        } else if ram >= 85 {
            warnings.push("RAM kullanımı yüksek (%85 üstü)");
            (c.gold, true)
        } else {
            (c.fg, false)
        };
        let t = text(format!("RAM %{ram}"))
            .size(13)
            .font(weight(if bold {
                Weight::Semibold
            } else {
                Weight::Normal
            }))
            .color(color);
        items.push(t.into());
    }
    if let Some(gb) = h.disk_free_gb {
        let (color, bold) = if gb < 3 {
            warnings.push("Disk alanı kritik (3 GB altı)");
            (c.red, true)
        } else if gb < 10 {
            warnings.push("Disk alanı düşük (10 GB altı)");
            (c.gold, true)
        } else {
            (c.fg, false)
        };
        let t = text(format!("Disk {gb} GB boş"))
            .size(13)
            .font(weight(if bold {
                Weight::Semibold
            } else {
                Weight::Normal
            }))
            .color(color);
        items.push(t.into());
    }
    let line = Row::with_children(items)
        .spacing(12)
        .wrap()
        .vertical_spacing(4);
    if warnings.is_empty() {
        line.into()
    } else {
        tip(line, warnings.join("\n"), tooltip::Position::Left)
    }
}

impl App {
    pub(crate) fn detail_folded(&self, id: &str) -> bool {
        let noted = |name: &str| self.prefs.details_folded.iter().any(|s| s == name);
        match QUIET.contains(&id) {
            true => !noted(&format!("{OPENED}{id}")),
            false => noted(id),
        }
    }

    pub(crate) fn details_section<'a>(
        &self,
        id: &'static str,
        title: &'a str,
        beside: Option<El<'a>>,
        body: impl Into<El<'a>>,
        c: Ink,
    ) -> Option<El<'a>> {
        let folded = self.detail_folded(id);
        let icon = match id {
            "context" => "circle",
            "quota" => "clock",
            "spent" => "bars",
            "hotspots" => "bolt",
            "tools" => "tools",
            "agents" => "agent",
            "plan" => "list",
            "chores" => "pulse",
            "mcp" => "link",
            _ => "chat",
        };
        let arrow = glyph(if folded { "next" } else { "down" }, c.muted, 13.);
        let title = text(title)
            .size(13.5)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let action: Msg = Act::Toggle(id).into();
        let toggle = button(
            row![glyph(icon, c.muted, 15.), title, arrow]
                .spacing(7)
                .align_y(Center),
        )
        .width(Fill)
        .padding([8, 6])
        .style(|t, s| control(t, s, false))
        .on_press(action.clone());
        // The spare space belongs to the toggle. Quota and info controls stay independent.
        let head = row![focusable(toggle.into(), action), beside]
            .align_y(Center)
            .spacing(4);
        let mut card = column![head];
        if !folded {
            card = card.push(container(body).padding(Padding::ZERO.left(6).top(4).bottom(8)));
        }
        Some(
            container(card)
                .id(reveal::name(id))
                .width(Fill)
                .padding(Padding::from([4., 6.]).right(12))
                .style(move |_| {
                    surface(
                        c.layer.scale_alpha(crate::theme::DETAILS),
                        c.edge.scale_alpha(0.85),
                        10.,
                    )
                })
                .into(),
        )
    }
    pub(crate) fn details_panel(&self, c: Ink) -> El<'_> {
        let parts = [
            // What runs now.
            self.agents_part(c),
            self.chores_part(c),
            self.plan_part(c),
            // What is left, and what is gone.
            self.context_part(c),
            self.quota_part(c),
            self.spent_part(c),
            self.servers_part(c),
            self.chat_part(c),
            // Nobody needs these every day.
            self.hotspots_part(c),
            self.tools_part(c),
        ];
        let parts_col = Column::with_children(parts.into_iter().flatten()).spacing(10);
        let pad = Padding::new(12.)
            .top(12)
            .bottom(24)
            .right(12. + SCROLL_LANE);
        let body = scroll(container(parts_col).padding(pad).width(Fill));
        let body = body.id(reveal::PANEL).height(Fill);
        // Another chat is read from its top.
        crate::anew::anew(self.current().id, body.into())
    }
    /// Unfolds this part and scrolls to it. The panel is open.
    pub(crate) fn reveal_part(&mut self, part: &'static str) -> Task<Msg> {
        let unfold = self.detail_folded(part);
        let unfold = unfold.then(|| self.detail_act(Act::Toggle(part)));
        let unfold = unfold.unwrap_or_else(Task::none);
        Task::batch([unfold, reveal::reveal(part)])
    }
    pub(crate) fn detail_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => self.update(panel::Act::Show(panel::Tab::Details).into()),
            Act::Toggle(section) => {
                let name = match QUIET.contains(&section) {
                    true => format!("{OPENED}{section}"),
                    false => section.to_owned(),
                };
                let noted = &mut self.prefs.details_folded;
                match noted.iter().position(|s| *s == name) {
                    Some(at) => _ = noted.remove(at),
                    None => noted.push(name),
                }
                self.save()
            }
            Act::Compact => {
                if !self.may_compact() {
                    return Task::none();
                }
                self.page = Page::Chat;
                // What the user is writing stays where it is.
                let order = text_editor::Content::with_text(&format!("/{COMPACT}"));
                let t = self.tab();
                let kept = std::mem::replace(&mut t.draft, order);
                let (pictures, along) = t.unload();
                let task = self.update(Msg::Send);
                let t = self.tab();
                (t.draft, t.pictures, t.along) = (kept, pictures, along);
                task
            }
        }
    }
    /// The folder of the chat, on whichever computer it is.
    pub(crate) fn chat_dir(&self) -> String {
        let here = || self.current().chat.cwd.to_string_lossy().into_owned();
        self.ssh_link().map_or_else(here, |l| l.place())
    }
    /// The assistant knows the command, and nothing is under way.
    pub(crate) fn may_compact(&self) -> bool {
        self.no_compact().is_none()
    }
    /// Why the chat cannot be summarised now.
    pub(crate) fn no_compact(&self) -> Option<&'static str> {
        let t = self.current();
        let knows = |c: &CommandInfo| c.name.trim_start_matches('/') == COMPACT;
        let link = self.ssh_link().filter(|_| t.ssh.is_some());
        Some(if t.docs.is_empty() {
            "Sohbet henüz boş"
        } else if t.busy || t.loading || t.runs_there() {
            "Yanıt sürüyor"
        } else if self.pastes() {
            "Yapıştırma sürüyor"
        } else if t.waiting() {
            "Önce bekleyen isteği yanıtla"
        } else if !self.may_work() {
            "Bu projede yazma izni yok"
        } else if t.commands.iter().any(knows) {
            return None;
        } else if link.is_some_and(|link| !link.knows(FEATURE)) {
            "Uzak bilgisayarda Huddlemux’u güncelle"
        } else if t.chat.connection.api() || !t.commands.is_empty() {
            "Bu asistanda yok"
        } else {
            // It says what it can do when it has started.
            "Önce bir mesaj gönder"
        })
    }
    fn draft_impact(&self) -> Option<(String, String)> {
        let t = self.current();
        if t.slash() || t.along.reads() || self.detail_folded("context") {
            return None;
        }
        let bytes = t.draft.lines().map(|l| l.text.len()).sum::<usize>()
            + t.draft.line_count().saturating_sub(1);
        if bytes < 40 && t.along.is_empty() {
            return None;
        }
        let mut parts = t.along.text_sizes(bytes);
        if bytes > 0 {
            parts.push((crate::lang::pick("Mesaj", "Message").into(), bytes));
        }
        let total = parts.iter().map(|p| p.1).sum::<usize>();
        let estimate = |n: usize| {
            format!(
                "{}–{}",
                many(n.div_ceil(4) as u64),
                many(n.div_ceil(2) as u64)
            )
        };
        let label = crate::lang::pick("Taslak", "Draft");
        let mut title = format!("{label} ≈ {} token", estimate(total));
        let context = t.state.context_snapshot();
        if let (Some(before), Some(cap)) = (context.percent(), context.capacity) {
            let after = before + 100.0 * total as f64 / 3.0 / cap as f64;
            title.push_str(&format!(" · → %{:.0}", (100. - after).max(0.)));
        }
        parts.sort_by_key(|p| std::cmp::Reverse(p.1));
        let mut rows: Vec<_> = parts
            .iter()
            .take(5)
            .map(|(name, n)| format!("{name} · ≈ {} token", estimate(*n)))
            .collect();
        if parts.len() > 5 {
            let rest = parts[5..].iter().map(|p| p.1).sum::<usize>();
            rows.push(format!(
                "{} · ≈ {} token",
                crate::lang::pick("Diğer", "Other"),
                estimate(rest)
            ));
        }
        rows.push(crate::lang::pick(
            "Yerel tahmin, token başına 2–4 bayt varsayar. Görseller, sistem talimatları ve yanıt hariç. Gerçek sayı modele göre değişir.",
            "Local estimate using 2–4 bytes per token. Excludes images, system instructions and the reply. Actual counts vary by model."
        ).into());
        Some((title, rows.join("\n")))
    }
    fn context_part(&self, c: Ink) -> Option<El<'_>> {
        let context = self.current().state.context_snapshot();
        if self.detail_folded("context") {
            let hint = context
                .percent()
                .map(|used| small(left(used), told(used, c)));
            return self.details_section("context", "Bağlam", hint, space(), c);
        }
        let impact = self
            .draft_impact()
            .map(|(title, hint)| tip(small(title, c.muted), hint, tooltip::Position::Left));
        let Some(used) = context.percent() else {
            let words = "Ne kadarının dolduğu ilk yanıttan sonra görünür.";
            return self.details_section(
                "context",
                "Bağlam",
                None,
                column![small(words, c.muted), impact].spacing(6),
                c,
            );
        };
        let ink = told(used, c);
        let numbers = context.used.zip(context.capacity);
        let numbers = numbers.map(|(used, all)| {
            let about = if context.estimated { "yaklaşık " } else { "" };
            let words = format!("{about}{} / {} token", many(used), many(all));
            tip(
                small(words, c.muted),
                context.label(false),
                tooltip::Position::Bottom,
            )
        });
        let head = row![
            text(left(used))
                .size(13.5)
                .font(weight(Weight::Medium))
                .color(ink),
            space().width(Fill),
            numbers
        ]
        .spacing(4);
        let room = (used >= FULL && self.may_compact()).then(|| {
            let hint = "Eski mesajların özeti çıkarılır, sohbet yer açılarak sürer.";
            let press = press("Sohbeti özetle", Look::Outline, Some(Act::Compact.into()));
            container(tip(press, hint, tooltip::Position::Bottom)).padding(Padding::ZERO.top(4))
        });
        let bar = if ink == c.fg { c.link() } else { ink };
        let body = column![
            head.align_y(Center),
            gauge(100. - used, bar, c.edge),
            impact,
            room
        ]
        .spacing(8);
        self.details_section("context", "Bağlam", None, body, c)
    }
    /// The last turn that has something of a kind.
    fn last_with(&self, has: impl Fn(&Attempt) -> bool) -> Option<&Attempt> {
        let docs = self.current().docs.iter().rev();
        docs.filter_map(|d| d.attempt.as_deref()).find(|a| has(a))
    }
    fn plan_part(&self, c: Ink) -> Option<El<'_>> {
        let a = self.last_with(|a| !a.plan.is_empty())?;
        let count = small(plan::count(a), c.muted);
        self.details_section(
            "plan",
            "Plan",
            Some(count),
            (!self.detail_folded("plan")).then(|| plan::rows(a, 0, usize::MAX, c)),
            c,
        )
    }
    /// The files that the chat has changed, for a folder that Git knows nothing of.
    pub(crate) fn files_part(&self, c: Ink) -> Option<El<'_>> {
        let files = touched(self.current(), &self.chat_dir());
        if files.is_empty() {
            return None;
        }
        let sum = |of: fn(&Touched) -> u32| files.iter().map(of).sum();
        let counts = diff::counts(sum(|f| f.added), sum(|f| f.removed), c);
        let hidden = files.len().saturating_sub(FILES);
        let mut list = Column::new().spacing(1);
        for file in files.into_iter().take(FILES) {
            list = list.push(self.file_row(file, c))
        }
        let more = (hidden > 0).then(|| {
            let words = small(format!("ve {hidden} dosya daha"), c.muted);
            container(words).padding(Padding::ZERO.top(6))
        });
        let title = "Bu sohbette değişen dosyalar";
        part(title, Some(counts), column![list, more], c)
    }
    fn file_row(&self, file: Touched, c: Ink) -> El<'_> {
        let state = match file.change {
            Change::Edited => None,
            other => Some(small(other.title(), other.tone(c))),
        };
        let words = row![
            container(diff::name(&file.path, c)).width(Fill).clip(true),
            state,
            diff::counts(file.added, file.removed, c)
        ]
        .spacing(8)
        .align_y(Center)
        .height(Fill);
        let msg = Msg::from(crate::open::Open::File(file.path.clone(), None));
        let face = button(words)
            .height(30)
            .width(Fill)
            .padding([0, 8])
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        let hint = format!("{}\nDosyayı aç", file.path);
        let row = tip(focusable(face.into(), msg), hint, tooltip::Position::Left);
        // The names stand on the edge of the headings.
        crate::bleed::bleed(row, 8.)
    }
    fn agents_part(&self, c: Ink) -> Option<El<'_>> {
        let now = self.last_with(|a| !a.agents.is_empty());
        let seen = self.current().ssh.as_ref().map(|s| &*s.previous_agents);
        let seen = seen.filter(|_| now.is_none()).unwrap_or_default();
        let before = self.former_agents(c);
        let own = now.map_or(seen.len(), |a| a.agents.len()) as u64;
        let count = own + before.as_ref().map_or(0, |(n, _)| *n);
        if count == 0 {
            return None;
        }
        let body = (!self.detail_folded("agents")).then(|| {
            let rows = now.map(|a| self.agent_rows(a, c.on_details(), true));
            let last = (!seen.is_empty()).then(|| last_seen(seen, c));
            column![rows, last, before.map(|(_, lines)| lines)].spacing(4)
        });
        let count = small(count.to_string(), c.muted);
        self.details_section("agents", "Alt ajanlar", Some(count), body, c)
    }
    fn quota_part(&self, c: Ink) -> Option<El<'_>> {
        let conn = self.current().chat.connection;
        let rights = self.rights();
        if !rights.iter().any(|r| r.used.is_some()) {
            return None;
        }
        let more = tool("bars", "Kullanım sayfasını aç", Msg::Page(Page::Usage), c);
        if self.detail_folded("quota") {
            return self.details_section("quota", "Kota", Some(more), space(), c);
        }
        let now = time::now();
        let rows = rights.into_iter().filter_map(|r| {
            let used = r.used?;
            let left = 100. - used;
            let ink = told(used, c);
            let head = row![
                tip(
                    fit(&r.name).size(13.).color(c.fg).width(Fill),
                    r.name,
                    tooltip::Position::Left
                ),
                text(format!("%{} kaldı", pct(left)))
                    .size(13)
                    .font(weight(Weight::Medium))
                    .color(ink)
            ];
            let again = r.reset.map(|at| crate::usage::renewal(at, now));
            let again = again.map(|words| small(words, c.muted));
            let bar = lasting(used, conn, c);
            let bar = gauge(left, bar, bar.scale_alpha(TRACK));
            let row = column![head.spacing(8).align_y(Center), bar, again];
            Some(El::from(row.spacing(5)))
        });
        let rows = Column::with_children(rows).spacing(14);
        self.details_section("quota", "Kota", Some(more), rows, c)
    }
    /// With what the chat works, where, and how to go on with it elsewhere.
    fn chat_part(&self, c: Ink) -> Option<El<'_>> {
        if self.detail_folded("chat") {
            return self.details_section("chat", "Sohbet", None, space(), c);
        }
        let t = self.current();
        let conn = t.chat.connection;
        let who = conn.label().replace(" · ", ", ");
        let who = row![mark(conn.provider(), 15., c), words(who, c)].spacing(8);
        // The message box names the model, and the effort unless it is a simple one.
        let effort = self.effort_level();
        let effort = effort.filter(|level| self.prefs.simple && !level.is_empty());
        let mut facts = Column::new()
            .spacing(9)
            .push(fact("Asistan", who.align_y(Center), c));
        if let Some(level) = effort {
            facts = facts.push(fact("Çaba", words(effort_name(&level), c), c))
        }
        if let Some(link) = self.ssh_link() {
            facts = facts.push(fact("Bilgisayar", words(link.profile.name.clone(), c), c));
            if let Some(s) = &t.ssh {
                let status = if s.lost || link.pipe.closed() {
                    "Bağlantı kesildi"
                } else if s.cache_pending {
                    "Önbellek doğrulanıyor"
                } else if t.loading {
                    "Geçmiş yükleniyor"
                } else if t.busy {
                    "Yanıt alınıyor"
                } else {
                    s.follow.status()
                };
                let status = crate::lang::say(status).into_owned();
                facts = facts.push(fact("SSH", words(status, c), c));
            }
        }
        // It is worth a line only when something runs out.
        if let Some(health) = self.current_health().filter(|h| scarce(h)) {
            facts = facts.push(fact("Uyarı", health_view(health, c), c))
        }
        let tags = self.current_chat_tags();
        if !tags.is_empty() {
            facts = facts.push(fact("Etiketler", words(tags.join(", "), c), c))
        }
        facts = facts.push(fact("Klasör", self.folder_fact(c), c));
        if let Some(status) = self.repo().and_then(|r| r.status.as_ref()) {
            let name = match &status.head {
                Head::Branch(name) | Head::Unborn(name) => huddlemux_core::model::clean(name),
                Head::Detached(id) => format!("{id}, dal yok"),
            };
            facts = facts.push(fact("Dal", words(name, c), c))
        }
        let again = self.resume().map(|line| {
            let place = match self.ssh_link() {
                Some(_) => "Terminalde sürdürmek için, o bilgisayarda bu klasörde:",
                None => "Terminalde sürdürmek için, bu klasörde:",
            };
            let hint = small(place, c.muted);
            let copied = kit::copied(line, "Komutu kopyala", true, c);
            column![hint, copied, self.resume_button()].spacing(6)
        });
        self.details_section("chat", "Sohbet", None, column![facts, again].spacing(16), c)
    }
    fn folder_fact(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let dir = self.chat_dir();
        let act = crate::panel::Act::Show(crate::panel::Tab::Console);
        let hint = crate::shortcuts::Do::Terminal.hint(crate::console::ORDER);
        let terminal = small_tool("shell", hint, act.into(), false, c);
        if t.ssh.is_some() {
            let name = container(words(dir.clone(), c)).width(Fill);
            let name = tip(name, dir, tooltip::Position::Left);
            return row![name, terminal].align_y(Center).into();
        }
        let msg = Msg::from(act::Act::Folder(t.chat.cwd.clone()));
        let face = button(words(crate::platform::tilde(&t.chat.cwd), c))
            .padding([2, 6])
            .width(Fill)
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        let hint = format!("{dir}\nKlasörü göster");
        let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Left);
        crate::bleed::bleed(row![face, terminal].align_y(Center).into(), 6.)
    }
    /// The command that opens the same chat in the program of its assistant.
    pub(crate) fn resume(&self) -> Option<String> {
        let t = self.current();
        let id = t.chat.id.as_deref().filter(|id| !id.is_empty())?;
        if !t.chat.account.usual() {
            let (p, account) = crate::accounts::owner(&t.chat);
            if self.accounts_of(t).refuses((p, account)).is_some() {
                return None;
            }
            if t.ssh.is_some() {
                // Where the folder of the account is, only the program over there knows.
                return Some(format!("huddlemux resume {id}"));
            }
            let words: &[&str] = match p {
                huddlemux_core::model::Provider::Claude => &["--resume", id],
                _ => &["resume", id],
            };
            return self
                .extra
                .accounts
                .known()
                .shelf
                .as_ref()?
                .line(p, account, words);
        }
        match t.chat.connection {
            Connection::Codex => Some(format!("codex resume {id}")),
            Connection::Claude => Some(format!("claude --resume {id}")),
            _ => None,
        }
    }
}
