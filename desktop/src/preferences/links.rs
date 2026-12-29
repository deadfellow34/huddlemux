//! The programs and keys Ortak works with: which are here, which answer, and
//! what is missing for the others.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    bleed::bleed,
    fit::fit,
    kit::{Look, heading, mark_in, press, sheet, tip},
    layer::focusable,
    probes::{Probe, State, programs},
    theme::{Ink, control, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    model::Provider,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, tooltip},
};
mod accounts;
mod detail;
mod keys;
mod versions;
mod words;
pub(crate) use versions::{Act as VersionsAct, Versions};
use words::{guide, number, title};

/// Side of the mark of a provider, and the space between it and the words.
const MARK: f32 = 20.;
const GAP: f32 = 12.;
/// A row reaches this close to the edge of its card.
const RIM: f32 = 4.;
/// Space around the words of a row.
const ROW: [f32; 2] = [10., 10.];

impl App {
    pub(super) fn connection_page(&self, c: Ink) -> El<'_> {
        let dir = &self.current().chat.cwd;
        let state = |conn| self.diagnostics.state(conn, dir);
        let (here, missing): (Vec<_>, Vec<_>) =
            programs().partition(|&conn| state(conn) != State::Missing);
        let busy = here.iter().any(|&conn| self.diagnostics.pending(conn));
        let ready = here.iter().any(|&conn| state(conn) != State::Looking);
        let looking = here.iter().any(|&conn| state(conn) == State::Looking);
        let all = press(
            "Hepsini denetle",
            Look::Outline,
            (ready && !busy).then_some(Msg::CheckAll),
        );
        let hint = "Kurulu programları açıp girişlerini sorar. Mesaj göndermez.";
        let top = row![
            container(small(
                "Huddlemux bu bilgisayardaki programlarla çalışır. Hesap ve ödeme programın kendisinde kalır.",
                c.muted
            ))
            .width(Fill),
            tip(all, hint, tooltip::Position::Bottom)
        ]
        .spacing(16)
        .align_y(Center);
        // Where a program is missed, or below the others when none is.
        let last = missing.is_empty();
        let list = |title: &'static str, all: Vec<Connection>, last: bool, add: Option<_>| {
            let rows = all.into_iter().map(|conn| self.program(conn, c));
            let rows: Vec<_> = rows.collect();
            let again = last.then(|| {
                let msg = (!looking).then_some(Msg::Repair);
                bleed(press("Programları yeniden ara", Look::Plain, msg), 8.)
            });
            let head = row![container(heading(title, c)).width(Fill), add, again];
            let head = head.spacing(8).align_y(Center);
            (!rows.is_empty()).then(|| column![head, sheet(rows, Padding::ZERO, c)].spacing(8))
        };
        let add = self.add_account().filter(|_| !self.has_accounts());
        column![
            top,
            list("Kurulu programlar", here, last, add),
            self.account_list(c),
            list("Kurulu olmayanlar", missing, true, None),
            self.versions_view(c),
            self.keys(c)
        ]
        .spacing(22)
        .into()
    }
    /// One provider: who it is, how it stands and the next step.
    pub(crate) fn program(&self, conn: Connection, c: Ink) -> El<'_> {
        let dir = &self.current().chat.cwd;
        let state = self.diagnostics.state(conn, dir);
        let open = self.diagnostics.detail == Some(conn);
        let ask = |title| press(title, Look::Outline, Some(Msg::Probe(conn, Probe::Check)));
        let next = match state {
            State::Here => Some(ask("Denetle")),
            State::Broken => Some(ask("Yeniden dene")),
            // Opened, it is the first of the steps.
            State::Missing if open => None,
            State::Missing => Some(press(
                "Kurulum sayfası",
                Look::Outline,
                Some(Msg::OpenLink(guide(conn).page.into())),
            )),
            State::Works if self.welcome_open() => None,
            State::Works => Some(press("Sohbet aç", Look::Outline, Some(Msg::New(conn)))),
            State::Looking | State::Trying => None,
        };
        // Opened, the way to sign in stands below and says it once more.
        let why = self.mishap(conn, state);
        let signed_out = conn.profile().map(Profile::login);
        let twice = |why: &&str| open && signed_out.is_some_and(|login| why.ends_with(login));
        let why = why.filter(|why| !twice(why));
        let row = Row {
            conn,
            title: title(conn),
            known: !matches!(state, State::Missing | State::Looking),
            words: column![self.reach(conn, state, c), why.map(|why| small(why, c.fg))],
            next,
        };
        unfolding(row, open, c, || self.program_detail(conn, state, c))
    }
    /// One line on how a program stands.
    fn reach(&self, conn: Connection, state: State, c: Ink) -> El<'_> {
        let plain = |words: &'static str| small(words, c.muted);
        let signed = |sign: &'static str, tone: Color, words: &'static str, rest: String| {
            let words = text(words)
                .size(12)
                .font(weight(Weight::Medium))
                .color(tone);
            row![
                glyph(sign, tone, 12.),
                words,
                fit(rest).size(12.).color(c.muted)
            ]
            .spacing(5)
            .align_y(Center)
            .into()
        };
        match state {
            State::Looking => plain("Aranıyor…"),
            State::Missing => {
                let row = self.diagnostics.row(conn, &self.current().chat.cwd);
                let shim = row.is_some_and(|r| r.places.iter().any(|p| p.reason == "wrapper"));
                if shim {
                    small(
                        "Yalnızca başlatıcısı bulundu, programın kendisi yok",
                        c.gold,
                    )
                } else {
                    plain("Kurulu değil")
                }
            }
            State::Here => plain("Kurulu, girişi henüz denetlenmedi"),
            State::Trying => small("Denetleniyor…", c.provider(conn.provider())),
            State::Works => {
                let proof = self.diagnostics.proof(conn, &self.current().chat.cwd);
                let rest = proof.map_or(String::new(), |proof| {
                    let version = proof.found.as_ref().map_or("", |found| &found.version);
                    let when = time::ago(time::now() - proof.at);
                    match number(version) {
                        "" => format!("{when} denetlendi"),
                        version => format!("{version} sürümü, {when} denetlendi"),
                    }
                });
                signed("check", c.success, "Hazır", rest)
            }
            State::Broken => signed("warn", c.red, "Bağlanılamadı", String::new()),
        }
    }
    /// What went wrong, in the words of the check.
    fn mishap(&self, conn: Connection, state: State) -> Option<&str> {
        let dir = &self.current().chat.cwd;
        match state {
            State::Broken => {
                let proof = self.diagnostics.proof(conn, dir)?;
                proof.found.as_ref().err().map(String::as_str)
            }
            _ => self.diagnostics.refused(conn, dir),
        }
    }
}
/// What a row says while it is folded.
struct Row<'a> {
    conn: Connection,
    title: &'a str,
    /// It is here: the row has its colours.
    known: bool,
    /// Below the title.
    words: Column<'a, Msg>,
    /// The next step.
    next: Option<El<'a>>,
}
/// A row that shows more below it when it is pressed.
fn unfolding<'a>(row: Row<'a>, open: bool, c: Ink, more: impl FnOnce() -> El<'a>) -> El<'a> {
    let provider = row.conn.provider();
    let (tone, ink) = match row.known {
        true => (c.provider(provider), c.fg),
        false => (c.muted, c.muted),
    };
    let words = column![text(row.title).size(14).color(ink), row.words.spacing(2)];
    let line = row![
        container(mark_in(provider, MARK, tone)).center_x(MARK),
        words.spacing(2).width(Fill),
        row.next,
        glyph(if open { "less" } else { "down" }, c.muted, 16.)
    ]
    .spacing(GAP)
    .align_y(Center);
    let msg = Msg::ProbeDetail(row.conn);
    let face = button(line)
        .width(Fill)
        .padding(ROW)
        .on_press(msg.clone())
        .style(|theme, status| control(theme, status, false));
    let head = container(focusable(face.into(), msg)).padding(RIM);
    let body = open.then(|| {
        // Under the words of the row, not under its mark.
        let left = RIM + ROW[1] + MARK + GAP;
        let inset = Padding::ZERO.left(left).right(RIM + ROW[1]).bottom(16);
        container(more()).padding(inset)
    });
    column![head, body].into()
}
/// A provider with one line about it and nothing to press.
fn still<'a>(provider: Provider, name: &'a str, words: String, known: bool, c: Ink) -> El<'a> {
    let (tone, ink) = if known {
        (c.provider(provider), c.fg)
    } else {
        (c.muted, c.muted)
    };
    let words = column![text(name).size(14).color(ink), small(words, c.muted)];
    row![
        container(mark_in(provider, MARK, tone)).center_x(MARK),
        words.spacing(2).width(Fill)
    ]
    .spacing(GAP)
    .align_y(Center)
    .into()
}
/// Space around a row that cannot be pressed: its words stand where those of
/// the other rows do.
fn still_inset() -> Padding {
    Padding::from([RIM + ROW[0], RIM + ROW[1]])
}
/// The programs of another computer, as it tells them.
pub(crate) fn far_programs<'a>(
    programs: impl IntoIterator<Item = (Connection, bool)>,
    c: Ink,
) -> El<'a> {
    let mut all: Vec<_> = programs.into_iter().collect();
    all.sort_by_key(|&(_, installed)| !installed);
    let rows = all.into_iter().map(|(conn, installed)| {
        let words = if installed {
            "Kurulu, girişi ilk mesajda anlaşılır"
        } else {
            "Kurulu değil"
        };
        still(conn.provider(), title(conn), words.into(), installed, c)
    });
    sheet(rows, still_inset(), c)
}
#[cfg(test)]
mod tests;
