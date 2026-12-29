//! How the servers look: those that need the user first, the others in short lines.
use super::{Act, PART, failed};
use crate::{
    app::{App, Msg},
    fit::own,
    kit::{Look, fold, lamp, press_small, switch, tip},
    lang::text,
    layer::focusable,
    theme::{Ink, control},
    view::{El, glyph, small},
};
use huddlemux_core::{
    model::Provider,
    servers::{Order, Server, State},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    widget::{Column, button, column, row, tooltip::Position},
};

/// So many are listed before the rest is folded.
const FIRST: usize = 6;
const OLD: &str = "Sunucuları görmek için uzak bilgisayardaki Huddlemux’u güncelle.";
const ASLEEP: &str = "Asistan şu an kapalı. Sunucular sıradaki mesajla yeniden bağlanır.";
const REFUSED: &str = "Diğer bilgisayar bunu şu an yapamadı. Birazdan yeniden dene.";
/// Claude Code writes the choice down for the folder, and the next chat there reads it.
const OFF: &str = "Kapat. Claude Code bunu bu klasördeki sohbetler için hatırlar.";
const ON: &str = "Aç";

/// The reason of a failure in plain words. The words of the program stand in the tip.
pub(super) fn plain(why: &str) -> &'static str {
    let why = why.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| why.contains(word));
    if says(&["401", "403", "unauthorized", "forbidden", "invalid token"]) {
        "Sunucu girişi kabul etmedi"
    } else if says(&[
        "enoent",
        "no such file",
        "command not found",
        "not recognized",
    ]) {
        "Sunucunun programı bulunamadı"
    } else if says(&["timeout", "timed out", "etimedout"]) {
        "Zamanında yanıt vermedi"
    } else if says(&["enotfound", "dns", "getaddrinfo", "lookup"]) {
        "Sunucunun adresi bulunamadı"
    } else if says(&["econnrefused", "connection refused", "unreachable"]) {
        "Sunucuya ulaşılamadı"
    } else if says(&[
        "connection closed",
        "exited",
        "exit code",
        "broken pipe",
        "econnreset",
    ]) {
        "Sunucu açılır açılmaz kapandı"
    } else {
        "Sunucuya bağlanılamadı"
    }
}
fn rank(state: State) -> u8 {
    match state {
        State::Failed => 0,
        State::Login => 1,
        State::Starting => 2,
        State::Ready => 3,
        State::Later => 4,
        State::Off => 5,
    }
}
fn tone(state: State, c: Ink) -> Color {
    match state {
        State::Failed => c.red,
        State::Login => c.gold,
        State::Ready => c.success,
        _ => c.muted,
    }
}
/// The state, or for one that is there what it brings.
fn words(server: &Server) -> String {
    match (server.state, server.tools) {
        (State::Ready, Some(n)) => format!("{n} araç"),
        (State::Ready, None) => "bağlı".into(),
        (State::Failed, _) => "bağlanamadı".into(),
        (State::Login, _) => "giriş gerekiyor".into(),
        (State::Starting, _) => "bağlanıyor…".into(),
        (State::Later, _) => "sıradaki mesajla bağlanır".into(),
        (State::Off, _) => "kapalı".into(),
    }
}
impl App {
    /// None while nobody knows of one.
    pub(crate) fn servers_part(&self, c: Ink) -> Option<El<'_>> {
        const TITLE: &str = "MCP sunucuları";
        let t = self.current();
        if self.servers_unknown() {
            let words = text(OLD).size(12.5).color(c.muted);
            return self.details_section(PART, TITLE, None, words, c);
        }
        let mut all: Vec<_> = t.servers().iter().collect();
        if all.is_empty() {
            return None;
        }
        all.sort_by_key(|s| rank(s.state));
        let ready = all.iter().filter(|s| s.state == State::Ready).count();
        let count = small(format!("{ready} bağlı"), c.muted);
        let live = t.servers_live() && self.may_work();
        // What needs the user is never folded away.
        let needs = all.iter().filter(|s| rank(s.state) < 2).count();
        let shown = if t.servers.all {
            all.len()
        } else {
            FIRST.max(needs)
        };
        let rest = all.len().saturating_sub(FIRST.max(needs));
        let rows = all
            .into_iter()
            .take(shown)
            .map(|s| self.server_row(s, live, c));
        let rest = (rest > 0).then(|| {
            let words = match t.servers.all {
                true => "Daha az göster".into(),
                false => format!("{rest} sunucu daha"),
            };
            fold(words, t.servers.all, Act::All.into(), c)
        });
        let hint = match (live, t.servers.refused) {
            (_, true) => Some(REFUSED),
            (false, _) if t.servers.asleep || t.ssh.is_none() => Some(ASLEEP),
            _ => None,
        };
        let hint = hint.map(|words| text(words).size(12.).color(c.muted));
        let body = Column::with_children(rows).spacing(2).push(rest).push(hint);
        self.details_section(PART, TITLE, Some(count), body, c)
    }
    fn server_row<'a>(&self, s: &'a Server, live: bool, c: Ink) -> El<'a> {
        let live = live && !self.current().servers.waits();
        let again: Msg = Act::Order(Order::Again(s.name.clone())).into();
        let moves = matches!(s.state, State::Starting | State::Off | State::Later);
        // One that has failed says it in words, below.
        let icon = (live && !moves && !failed(s)).then(|| {
            let face = button(glyph("refresh", c.muted, 13.))
                .padding(5)
                .style(|t, s| control(t, s, false))
                .on_press(again.clone());
            tip(
                focusable(face.into(), again.clone()),
                "Yeniden bağla",
                Position::Top,
            )
        });
        let on = s.state != State::Off;
        let power = (live && s.switch && s.state != State::Starting).then(|| {
            let msg = Act::Order(Order::Switch(s.name.clone(), !on)).into();
            tip(switch(on, msg, c), if on { OFF } else { ON }, Position::Top)
        });
        let name = own(s.name.as_str()).size(13.).width(Fill);
        let name = name.color(if on { c.fg } else { c.muted });
        let head = row![
            lamp(tone(s.state, c)),
            name,
            small(words(s), c.muted),
            icon,
            power
        ]
        .spacing(8)
        .align_y(Center)
        .height(30);
        let more = match s.state {
            State::Failed => Some(self.why_failed(s, live.then_some(again), c)),
            State::Login => Some(small(self.how_to_sign_in(), c.muted)),
            _ => None,
        };
        let below = Padding::ZERO.left(16).bottom(6);
        column![
            head,
            more.map(|more| iced::widget::container(more).padding(below))
        ]
        .width(Fill)
        .into()
    }
    fn why_failed<'a>(&self, s: &'a Server, again: Option<Msg>, c: Ink) -> El<'a> {
        // Beside the button there is room for half of the longer ones.
        let words: El = text(plain(&s.why)).size(12.5).color(c.muted).into();
        let words = match s.why.as_str() {
            "" => words,
            why => tip(words, why, Position::Bottom),
        };
        let again = again.map(|msg| press_small("Yeniden bağla", Look::Outline, Some(msg)));
        row![iced::widget::container(words).width(Fill), again]
            .spacing(8)
            .align_y(Center)
            .into()
    }
    fn how_to_sign_in(&self) -> &'static str {
        match self.current().chat.connection.provider() {
            Provider::Codex => "Giriş için terminalde: codex mcp login",
            _ => "Giriş için terminalde claude aç, /mcp yaz",
        }
    }
    /// Under the message box: one of them is not there, until the user has looked.
    pub(crate) fn servers_mark(&self, c: Ink) -> Option<El<'_>> {
        let names: Vec<_> = self.current().unseen().map(|s| s.name.as_str()).collect();
        let hint = match &*names {
            [] => return None,
            [one] => format!("“{one}” adlı MCP sunucusu bağlanamadı, araçları bu sohbette yok"),
            all => format!("Bağlanamayan MCP sunucuları: {}", all.join(", ")),
        };
        let msg: Msg = Act::Show.into();
        let sign = row![
            glyph("link", c.red, 13.),
            small(names.len().to_string(), c.red)
        ];
        let face = button(sign.spacing(4).align_y(Center))
            .padding([2, 6])
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        Some(tip(focusable(face.into(), msg), hint, Position::Top))
    }
}
