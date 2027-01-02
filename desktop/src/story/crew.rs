//! The sub-agents of a turn: how they are doing, and behind each row what the
//! provider reported about it.
use super::step::{LANE, ROOM, SIDE, pressed};
use crate::lang::{say, text};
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
    model::Tokens,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    widget::{Column, column, container, row, tooltip},
};

pub(crate) mod short;

/// "2 çalışıyor, 1 tamamlandı".
fn states(rows: &[Agent]) -> String {
    use Status::*;
    let count = |status| rows.iter().filter(|a| a.status == status).count();
    let all = [Running, Complete, Failed, Waiting, Stopped, Lost, Idle];
    let told = all.into_iter().filter(|s| count(*s) > 0);
    let told = told.map(|s| format!("{} {}", count(s), s.label().to_lowercase()));
    told.collect::<Vec<_>>().join(", ")
}
pub(crate) fn state(agent: &Agent) -> &'static str {
    match agent.status {
        Status::Waiting if agent.permission_wait => "İzin bekliyor",
        // The next one begins when another is done.
        Status::Waiting if !agent.flow().is_empty() => "Sırada",
        status => status.label(),
    }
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

/// The parent chat can use different settings from every member of its crew.
pub(super) fn settings(agent: &Agent) -> Option<String> {
    let model = crate::titles::model(&agent.model);
    let effort = match &*agent.effort {
        "" => String::new(),
        level => say(&crate::composer::effort_name(level)).into_owned(),
    };
    // The chat is with one assistant and this one with another.
    let by = agent.by.map(|by| by.to_string());
    let with = |words: Option<String>| {
        let all: Vec<_> = by.clone().into_iter().chain(words).collect();
        (!all.is_empty()).then(|| all.join(" · "))
    };
    // What nobody has told is left out.
    let (model, effort) = match (model.is_empty(), effort.is_empty()) {
        (true, true) => return with(None),
        (true, false) => (say("Çaba").into_owned(), effort),
        (false, _) => (model, effort),
    };
    let requested = say("istenen");
    let wished = |asked: bool| {
        if asked {
            format!(" ({requested})")
        } else {
            String::new()
        }
    };
    with(Some(
        match (agent.model_requested, agent.effort_requested) {
            _ if effort.is_empty() => format!("{model}{}", wished(agent.model_requested)),
            (true, true) => format!("{} {model} · {effort}", say("İstenen")),
            (of_model, of_effort) => {
                format!(
                    "{model}{} · {effort}{}",
                    wished(of_model),
                    wished(of_effort)
                )
            }
        },
    ))
}

pub(crate) fn settings_line(agent: &Agent, c: Ink) -> Option<El<'static>> {
    settings(agent).map(|words| {
        crate::fit::own(words)
            .size(11.5)
            .width(Fill)
            .color(c.muted)
            .into()
    })
}

/// The name of a sub-agent of Codex is made from its path, which stands in the hint.
pub(crate) fn titled<'a>(agent: &Agent, title: impl Into<El<'a>>) -> El<'a> {
    match agent.path() {
        Some(path) => crate::kit::tip(title, path.to_owned(), tooltip::Position::Top),
        None => title.into(),
    }
}

fn exact(n: u64) -> String {
    let count = huddlemux_core::hud::amount(n);
    if crate::lang::english() {
        count.replace('.', ",")
    } else {
        count
    }
}

/// The parts of the reported number, or else of all steps that the log of the agent names.
fn processed(agent: &Agent) -> Option<Tokens> {
    let reported = agent.breakdown.filter(|t| Some(t.total) == agent.tokens);
    reported.or(agent.steps)
}

/// Three disjoint counts, in the same order as the chat's usage card. Their sum stands before
/// them when it is not the number in the row.
pub(super) fn token_parts(agent: &Agent) -> Option<Vec<String>> {
    let usage = processed(agent)?;
    let sum = match agent.tokens {
        Some(n) if n == usage.total => None,
        // The log can be behind, or hold less than the assistant has counted.
        Some(n) if n > usage.total => Some("Günlüğüne yazılan adımlarda işlenen"),
        _ => Some("Bütün adımlarda işlenen"),
    };
    let mut parts = Vec::new();
    if let Some(name) = sum {
        parts.push(format!("{}: {}", say(name), exact(usage.total)))
    }
    parts.extend([
        format!(
            "{} {}",
            say("Önbellek dışı girdi"),
            exact(usage.input - usage.read)
        ),
        format!("{} {}", say("Önbellekten okunan"), exact(usage.read)),
        format!("{} {}", say("Çıktı"), exact(usage.output)),
    ]);
    Some(parts)
}

fn usage_hint(agent: &Agent, total: u64) -> String {
    let parts = token_parts(agent).unwrap_or_default();
    if processed(agent).is_some_and(|t| t.total != total) {
        // Claude Code names one number, which is not the sum of its calls.
        let reported = format!("{}: {}", say("Claude Code’un bildirdiği"), exact(total));
        return [vec![reported], parts].concat().join("\n");
    }
    let last = match parts.is_empty() {
        true => "Girdi ve çıktı dağılımı bildirilmedi.",
        false => "Önbellek toplamın içindedir.",
    };
    let first = format!("{} {}", say("Toplam işlenen token"), exact(total));
    let lines = [vec![first], parts, vec![say(last).into_owned()]];
    lines.concat().join("\n")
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
        let folded = short::folded(&a.agents, a.selected);
        let count = folded.iter().filter(|f| **f).count();
        let open = self.current().aides.done.contains(&a.id);
        let mut line = false;
        // Those that are done stand below the line that counts them.
        let shown = a.agents.iter().zip(&folded).filter(|(_, f)| !**f);
        let done = a.agents.iter().zip(&folded).filter(|(_, f)| **f && open);
        for (over, agent) in shown
            .map(|(agent, _)| (false, agent))
            .chain(done.map(|(agent, _)| (true, agent)))
        {
            if over && !std::mem::replace(&mut line, true) {
                list = list.push(short::fold_line(a.id, count, open, c))
            }
            let chosen = !sheet && a.selected == Some(agent.number);
            let own = agent.by.map_or(own, |by| c.provider(by));
            let tone = tone(agent.status, own, c);
            let seconds = agent.millis() / 1000;
            let icon = container(glyph(icon(agent.status), tone, 14.)).center_x(LANE);
            let title = crate::fit::own(agent.name())
                .size(13.)
                .color(c.fg)
                .width(Fill);
            let warning = a
                .rates
                .warning(Some(agent.number))
                .map(|s| small(s, c.gold));
            let title = self.gleams(title, agent.status == Status::Running, c);
            let doing = short::doing(agent, &a.agents);
            let title = match doing {
                Some((what, false)) => crate::kit::tip(title, what, tooltip::Position::Top),
                _ => titled(agent, title),
            };
            let doing = doing.filter(|(_, room)| *room);
            let doing = doing.map(|(what, _)| crate::fit::own(what).size(11.5).color(c.muted));
            let name = column![title, settings_line(agent, c), doing, warning]
                .width(Fill)
                .spacing(1);
            let arrow = glyph(if chosen { "down" } else { "next" }, c.muted, 12.);
            let status = (agent.status != Status::Complete).then(|| small(state(agent), tone));
            let elapsed = (seconds > 0).then(|| small(time::elapsed(seconds), c.muted));
            let usage = agent.tokens.map(|n| {
                let count = small(format!("{} token", crate::busy_line::tokens(n)), c.muted);
                let hint = text(usage_hint(agent, n)).size(12);
                let chart = a.rates.chart(Some(agent.number), c);
                let card = column![hint, chart].spacing(5).width(310);
                crate::kit::tip_card(count, card, tooltip::Position::Top)
            });
            // The sidebar needs the full first line for a meaningful task name.
            let words: El<'_> = if narrow {
                let meta = row![status, elapsed, usage]
                    .spacing(ROOM)
                    .align_y(Center)
                    .wrap();
                let body = column![name, meta].width(Fill).spacing(2);
                row![icon, body, arrow].spacing(ROOM).align_y(Center).into()
            } else {
                row![icon, name, status, elapsed, usage, arrow]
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
        let rest = (count > 0 && !line).then(|| short::fold_line(a.id, count, open, c));
        list.push(rest).into()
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
    // Beside its model stands who it is.
    let role = agent.by.is_none().then(|| agent.role.clone());
    let mut facts = Vec::from_iter(role);
    if let Some(parent) = agent.parent {
        facts.push(format!("üst ajan {parent}"))
    }
    if let Some(profile) = settings(agent) {
        facts.push(profile)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{Language, choose};
    use huddlemux_core::json;

    fn agent(tokens: u64, more: &str) -> Agent {
        let row = format!(
            r#"{{"number":1,"title":"Denetle","status":"Çalışıyor","ms":5000,"tokens":{tokens}{more}}}"#
        );
        Agent::decode(&json::parse(row.as_bytes()).unwrap()).unwrap()
    }
    const STEPS: &str =
        r#","steps":{"inputTokens":4763322,"cachedInputTokens":4702118,"outputTokens":49008}"#;

    #[test]
    fn the_hint_tells_the_reported_number_and_the_sum_of_all_steps() {
        let a = agent(286_797, STEPS);
        let words = [
            "Claude Code’un bildirdiği: 286.797",
            "Bütün adımlarda işlenen: 4.812.330",
            "Önbellek dışı girdi 61.204",
            "Önbellekten okunan 4.702.118",
            "Çıktı 49.008",
        ];
        assert_eq!(usage_hint(&a, 286_797), words.join("\n"));
        assert_eq!(token_parts(&a).unwrap(), words[1..]);
        choose(Language::English);
        let words = usage_hint(&a, 286_797);
        choose(Language::Turkish);
        let first = "Reported by Claude Code: 286,797\nProcessed in all steps: 4,812,330\n";
        assert!(words.starts_with(first), "{words}");
        let behind = usage_hint(&agent(5_000_000, STEPS), 5_000_000);
        let line = "\nGünlüğüne yazılan adımlarda işlenen: 4.812.330\n";
        assert!(behind.contains(line), "{behind}");
    }
    #[test]
    fn the_hint_stays_when_the_numbers_are_the_same_or_nothing_is_known() {
        let words = [
            "Toplam işlenen token 120",
            "Önbellek dışı girdi 30",
            "Önbellekten okunan 70",
            "Çıktı 20",
            "Önbellek toplamın içindedir.",
        ];
        let parts = r#""inputTokens":100,"cachedInputTokens":70,"outputTokens":20"#;
        let steps = format!(r#","steps":{{{parts}}}"#);
        for more in [&format!(",{parts}"), &steps] {
            assert_eq!(usage_hint(&agent(120, more), 120), words.join("\n"));
        }
        let none = "Toplam işlenen token 120\nGirdi ve çıktı dağılımı bildirilmedi.";
        assert_eq!(usage_hint(&agent(120, ""), 120), none);
    }
}
