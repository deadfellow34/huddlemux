//! The open part under a program: the facts, what can be done, and where it
//! was looked for.
use super::words::{guide, reason, source};
use crate::{
    app::{App, Msg},
    kit::{self, Act, Look, command, fold, press, steps},
    platform::tilde,
    probes::{Probe, State},
    terminal,
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::{connection::Connection, discovery::Candidate};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, column, container, row, text::Wrapping},
};

/// Width of the names of the facts.
const NAMES: f32 = 104.;

impl App {
    pub(super) fn program_detail(&self, conn: Connection, state: State, c: Ink) -> El<'_> {
        let body = match state {
            State::Looking => return small("Program aranıyor.", c.muted),
            State::Missing => self.how_to_install(conn, c),
            _ => self.facts(conn, state, c),
        };
        let row = self.diagnostics.row(conn, &self.current().chat.cwd);
        let places = row.filter(|row| !row.places.is_empty()).map(|row| {
            let open = self.diagnostics.places;
            let title = format!("Bakılan yerler ({})", row.places.len());
            let list = open.then(|| searched(&row.places, c));
            column![fold(title, open, Msg::ProbePlaces, c), list].spacing(6)
        });
        column![body, places].spacing(16).into()
    }
    fn facts(&self, conn: Connection, state: State, c: Ink) -> El<'_> {
        let dir = &self.current().chat.cwd;
        let program = self.diagnostics.program(conn, dir);
        let proof = self.diagnostics.proof(conn, dir);
        let found = proof.and_then(|proof| proof.found.as_ref().ok());
        let mut facts = Vec::new();
        if let Some(program) = program {
            facts.push(("Program", tilde(&program.exe)));
            facts.push(("Nasıl bulundu", source(program.source).to_owned()));
        }
        if let Some(found) = found.filter(|found| !found.version.is_empty()) {
            facts.push(("Sürüm", found.version.clone()))
        }
        if let Some(found) = found {
            facts.push(("Sonuç", found.words.clone()))
        }
        let table = facts
            .into_iter()
            .fold(Column::new().spacing(6), |table, (name, value)| {
                let value = iced_selection::text(crate::lang::say(&value).into_owned())
                    .size(13)
                    .wrapping(Wrapping::WordOrGlyph)
                    .style(kit::ink(c.fg))
                    .width(Fill);
                table.push(row![container(small(name, c.muted)).width(NAMES), value])
            });
        let guide = guide(conn);
        let login = (state == State::Broken).then(|| {
            let words =
                "Girişin yoksa veya süresi dolduysa terminalde bunu çalıştır, sonra yeniden dene.";
            column![small(words, c.muted), signing(conn, guide.login, c)]
                .push((!guide.then.is_empty()).then(|| small(guide.then, c.muted)))
                .spacing(6)
        });
        let ask = |title: &'static str, probe| {
            let free = state != State::Trying;
            press(
                title,
                Look::Outline,
                free.then_some(Msg::Probe(conn, probe)),
            )
        };
        let manual = program.is_some_and(|program| program.source == "manual");
        let acts = row![
            // The row itself has this button until the program has answered.
            matches!(state, State::Works | State::Trying)
                .then(|| ask("Yeniden denetle", Probe::Check)),
            // Only a program that has answered can tell its chats.
            conn.profile()
                .filter(|_| state == State::Works)
                .map(|_| ask("Sohbet listesini yenile", Probe::Sync(self.all))),
            press("Klasörü aç", Look::Outline, Some(Msg::ShowPath(conn))),
            press(
                "Başka program seç…",
                Look::Outline,
                Some(Msg::PickPath(conn))
            ),
            manual.then(|| ask("Otomatik seçime dön", Probe::Reset))
        ]
        .spacing(8)
        .wrap()
        .vertical_spacing(8);
        let note = "Huddlemux denetlerken programı bu projede açar ve girişini sorar, mesaj göndermez. Projenin ayarları ve hook’ları bu sırada çalışabilir.";
        column![table, login, acts, small(note, c.muted)]
            .spacing(12)
            .into()
    }
    fn how_to_install(&self, conn: Connection, c: Ink) -> El<'_> {
        let guide = guide(conn);
        let open = press(
            "Kurulum sayfası",
            Look::Outline,
            Some(Msg::OpenLink(guide.page.into())),
        );
        let again = press(
            "Yeniden ara",
            Look::Outline,
            Some(Msg::Probe(conn, Probe::Repair)),
        );
        let login = if guide.then.is_empty() {
            "Terminalde giriş yap"
        } else {
            "Terminalde aç ve /login yaz"
        };
        let list = steps(
            [
                ("Programı kur", Act::Beside(open)),
                (login, Act::Beside(signing(conn, guide.login, c))),
                (
                    "Huddlemux’a dön ve programı yeniden ara",
                    Act::Beside(again),
                ),
            ],
            c,
        );
        let pick = row![
            container(small(
                "Kurulu olduğu halde bulunmuyorsa program dosyasını göster.",
                c.muted
            ))
            .width(Fill),
            press("Program seç…", Look::Outline, Some(Msg::PickPath(conn)))
        ]
        .spacing(12)
        .align_y(Center);
        column![list, pick].spacing(14).into()
    }
}
/// The command that signs in, with a button that runs it where that is possible.
fn signing<'a>(conn: Connection, line: &'static str, c: Ink) -> El<'a> {
    let run = terminal::offered().then(|| {
        let act = terminal::Act::Login(conn, line).into();
        press("Terminalde çalıştır", Look::Outline, Some(act))
    });
    row![command(line, false, c), run]
        .spacing(8)
        .align_y(Center)
        .into()
}
/// Every place that was searched, those with a finding first.
fn searched<'a>(places: &[Candidate], c: Ink) -> El<'a> {
    const NONE: &str = "missing_or_not_executable";
    let some = places.iter().filter(|place| place.reason != NONE);
    let none = places.iter().filter(|place| place.reason == NONE);
    some.chain(none)
        .fold(Column::new().spacing(4), |list, place| {
            let path = iced_selection::text(tilde(&place.path))
                .size(12.5)
                .wrapping(Wrapping::WordOrGlyph)
                .style(kit::ink(c.muted))
                .width(Fill);
            let tone = if place.reason == "ok" { c.fg } else { c.muted };
            list.push(row![path, small(reason(place.reason), tone)].spacing(16))
        })
        .into()
}
