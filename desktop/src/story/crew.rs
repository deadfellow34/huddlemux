//! The sub-agents of a turn: how they are doing, and behind each row what the
//! provider reported about it.
use super::step::{LANE, ROOM, SIDE, pressed};
use crate::lang::text;
use crate::{
    aide::Act,
    app::{App, Msg},
    fit::fit,
    theme::Ink,
    turn::Attempt,
    view::{El, glyph, small},
};
use huddlemux_core::{
    agents::{Agent, Status},
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    widget::{Column, column, container, row, tooltip},
};

/// "2 çalışıyor, 1 tamamlandı".
fn states(rows: &[Agent]) -> String {
    use Status::*;
    let count = |status| rows.iter().filter(|a| a.status == status).count();
    let all = [Running, Complete, Failed, Waiting, Stopped, Lost, Idle];
    let told = all.into_iter().filter(|s| count(*s) > 0);
    let told = told.map(|s| format!("{} {}", count(s), s.label().to_lowercase()));
    told.collect::<Vec<_>>().join(", ")
}
pub(super) fn icon(status: Status) -> &'static str {
    match status {
        Status::Running => "dot",
        Status::Complete => "check",
        Status::Failed | Status::Lost => "warn",
        Status::Waiting | Status::Idle => "circle",
        Status::Stopped => "stop",
    }
}

impl App {
    pub fn agent_list<'a>(&self, a: &'a Attempt, c: Ink) -> El<'a> {
        let live = a.agents.iter().any(|g| g.status == Status::Running);
        let own = c.provider(a.connection.provider());
        let head = row![
            glyph("agent", if live { own } else { c.muted }, LANE),
            text(format!("{} alt ajan", a.agents.len()))
                .size(13)
                .color(c.fg),
            fit(states(&a.agents)).size(12.5).color(c.muted),
            glyph(if a.roster_open { "down" } else { "next" }, c.muted, 12.)
        ]
        .spacing(ROOM)
        .align_y(Center);
        let head = pressed(head, 5., Msg::AgentList(a.id));
        let rows = a.roster_open.then(|| {
            let inset = Padding::ZERO.left(LANE + ROOM);
            container(self.agent_rows(a, c, self.chat_width() < 480.)).padding(inset)
        });
        column![head, rows].width(Fill).spacing(1).into()
    }
    /// One row for each of them, without the line that opens the list.
    pub(crate) fn agent_rows<'a>(&self, a: &'a Attempt, c: Ink, narrow: bool) -> El<'a> {
        let own = c.provider(a.connection.provider());
        let sheet = self.reads_aides();
        let mut list = Column::new().width(Fill).spacing(1);
        for agent in &a.agents {
            let chosen = !sheet && a.selected == Some(agent.number);
            let tone = tone(agent.status, own, c);
            let seconds = agent.millis() / 1000;
            let icon = container(glyph(icon(agent.status), tone, 14.)).center_x(LANE);
            let title = crate::fit::own(&agent.title)
                .size(13.)
                .color(c.fg)
                .width(Fill);
            let arrow = glyph(if chosen { "down" } else { "next" }, c.muted, 12.);
            let status =
                (agent.status != Status::Complete).then(|| small(agent.status.label(), tone));
            let elapsed = (seconds > 0).then(|| small(time::elapsed(seconds), c.muted));
            let usage = agent.tokens.map(|n| {
                let count = small(format!("{} token", crate::busy_line::tokens(n)), c.muted);
                if n < 1_000 {
                    count
                } else {
                    let exact = format!("{} token", huddlemux_core::hud::amount(n));
                    crate::kit::tip(count, exact, tooltip::Position::Top)
                }
            });
            // The sidebar needs the full first line for a meaningful task name.
            let words: El<'_> = if narrow && usage.is_some() {
                let meta = row![status, elapsed, usage]
                    .spacing(ROOM)
                    .align_y(Center)
                    .wrap();
                let body = column![title, meta].width(Fill).spacing(2);
                row![icon, body, arrow].spacing(ROOM).align_y(Center).into()
            } else {
                row![icon, title, status, elapsed, usage, arrow]
                    .spacing(ROOM)
                    .align_y(Center)
                    .into()
            };
            let msg = match sheet {
                true => Act::Open(a.id, agent.number).into(),
                false => Msg::AgentChoice(a.id, (!chosen).then_some(agent.number)),
            };
            list = list.push(pressed(words, 5., msg));
            if chosen {
                let inset = Padding::ZERO.left(LANE + ROOM);
                list = list.push(container(about(agent, c)).padding(inset))
            }
        }
        list.into()
    }
}
/// The colour of a row. `own` is the one of the assistant.
pub(super) fn tone(status: Status, own: Color, c: Ink) -> Color {
    match status {
        Status::Running => own,
        Status::Complete => c.success,
        Status::Failed | Status::Lost => c.red,
        _ => c.muted,
    }
}
/// What is known of one: its role, its model, and how much it did.
pub(super) fn facts(agent: &Agent) -> Vec<String> {
    let mut facts = vec![agent.role.clone()];
    if let Some(parent) = agent.parent {
        facts.push(format!("üst ajan {parent}"))
    }
    if !agent.model.is_empty() {
        facts.push(crate::titles::model(&agent.model))
    }
    if let Some(n) = agent.tools {
        facts.push(format!("{n} araç"))
    }
    if let Some(n) = agent.tokens {
        facts.push(format!("{} token", crate::busy_line::tokens(n)))
    }
    if agent.status == Status::Lost {
        let ago = agent.updated.elapsed().as_secs();
        facts.push(format!("son bilgi {} önce", time::elapsed(ago)))
    }
    facts.retain(|f| !f.is_empty());
    facts
}
/// What the assistant told of it, the last lines.
pub(super) fn history(agent: &Agent, c: Ink) -> Column<'_, Msg> {
    agent
        .history
        .iter()
        .fold(Column::new().spacing(4), |told, item| {
            told.push(
                iced_selection::text(item.as_str())
                    .size(13)
                    .line_height(1.45)
                    .style(crate::kit::ink(c.fg)),
            )
        })
}
fn about(agent: &Agent, c: Ink) -> El<'_> {
    let facts = small(facts(agent).join(", "), c.muted);
    container(column![facts, history(agent, c)].spacing(6))
        .padding(Padding::ZERO.top(1).bottom(8).right(SIDE))
        .into()
}
