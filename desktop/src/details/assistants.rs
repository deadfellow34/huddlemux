//! The assistants that a chat went through: what each of them has used, and the sub-agents of
//! those that the chat has left.
use super::{many, spent};
use crate::{
    app::App,
    kit::mark,
    lang::text,
    ledger::{self, past::Share},
    story::crew,
    theme::{Ink, control, weight},
    view::{El, glyph, short_name, small},
};
use huddlemux_core::{agents::Agent, connection::Connection, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row},
};

impl App {
    /// One row for each assistant. None while the chat has only ever had one.
    pub(super) fn assistants(&self, all: &[Share], c: Ink) -> Option<El<'_>> {
        if all.len() < 2 {
            return None;
        }
        let picked = self.current().spender();
        let rows = all
            .iter()
            .map(|one| spender(one, picked == Some(one.conn), c));
        let rows = Column::with_children(rows).spacing(2);
        Some(crate::bleed::bleed(rows.into(), 6.))
    }
    /// The sub-agents of the assistants before this one, one line for each assistant.
    pub(super) fn former_agents(&self, c: Ink) -> Option<(u64, El<'_>)> {
        let t = self.current();
        let mut told = t.earlier_agents();
        for former in &t.former {
            let n = former.agents.len() as u64;
            match told.iter_mut().find(|(conn, _)| *conn == former.conn) {
                Some((_, count)) => *count = n.max(*count),
                None => told.push((former.conn, n)),
            }
        }
        told.retain(|(_, n)| *n > 0);
        let all = told.iter().map(|(_, n)| n).sum();
        let lines = told.into_iter().map(|(conn, n)| {
            let known = t.former.iter().find(|f| f.conn == conn);
            self.former_line(conn, n, known.map_or(&[], |f| &f.agents), c)
        });
        (all > 0).then(|| (all, Column::with_children(lines).spacing(1).into()))
    }
    fn former_line<'a>(&self, conn: Connection, n: u64, known: &'a [Agent], c: Ink) -> El<'a> {
        let open = self.current().aides.former.contains(&conn);
        let words = text(format!("{} · {n} alt ajan", short_name(conn))).size(12.5);
        let arrow =
            (!known.is_empty()).then(|| glyph(if open { "down" } else { "next" }, c.muted, 12.));
        let line = row![mark(conn.provider(), 14., c), words.color(c.muted), arrow];
        let line = line.spacing(9).align_y(Center).width(Fill);
        if known.is_empty() {
            return container(line).padding([5, 6]).into();
        }
        let msg = crate::aide::Act::Former(conn).into();
        let line = crate::story::pressed(line, 5., msg);
        let rows = open.then(|| {
            let rest = n.saturating_sub(known.len() as u64);
            let rest = (rest > 0).then(|| small(format!("ve {rest} alt ajan daha"), c.muted));
            let rows = Column::with_children(known.iter().map(|agent| one(agent, c)));
            container(rows.push(rest).spacing(8)).padding(Padding::new(6.).left(8))
        });
        column![line, rows].into()
    }
}
/// What is still known of a sub-agent whose assistant has left.
fn one(agent: &Agent, c: Ink) -> El<'_> {
    let title = crew::titled(agent, crate::fit::own(agent.name()).size(13.).color(c.fg));
    let mut told = vec![crew::state(agent).to_owned()];
    let seconds = agent.millis() / 1000;
    if seconds > 0 {
        told.push(time::elapsed(seconds))
    }
    if let Some(n) = agent.tokens {
        told.push(format!("{} token", many(n)))
    }
    let told = small(told.join(" · "), c.muted);
    column![title, crew::settings_line(agent, c), told]
        .spacing(1)
        .width(Fill)
        .into()
}
fn spender<'a>(one: &Share, picked: bool, c: Ink) -> El<'a> {
    let name = text(short_name(one.conn))
        .size(13)
        .font(weight(if picked {
            Weight::Semibold
        } else {
            Weight::Medium
        }))
        .color(c.fg);
    let now = one.now.then(|| small("şimdi", c.muted));
    let used = &one.sum.stats;
    let told: El = if one.gone {
        small("kayıt yok", c.muted)
    } else if used.tokens.total == 0 && one.sum.reads {
        small("Hesaplanıyor…", c.muted)
    } else {
        let price = spent::price(used).map(|price| format!(" · {price}"));
        let words = format!("{}{}", many(used.tokens.total), price.unwrap_or_default());
        small(words, c.fg)
    };
    let name = row![mark(one.conn.provider(), 15., c), name, now].spacing(8);
    let line = row![container(name.align_y(Center)).width(Fill), told];
    let line = line.spacing(8).align_y(Center).height(Fill);
    let msg = ledger::Act::Pick(one.conn).into();
    let able = !one.gone && used.tokens.total > 0;
    let face = button(line)
        .width(Fill)
        .height(30)
        .padding([0, 6])
        .style(move |t, s| control(t, s, picked));
    match able {
        true => {
            let face = face.on_press(crate::app::Msg::clone(&msg));
            crate::layer::focusable(face.into(), msg)
        }
        false => container(face).into(),
    }
}
