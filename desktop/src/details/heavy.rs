//! The messages of the chat that used the most tokens, whichever assistant had them.
use super::{many, spent};
use crate::{
    app::{App, Msg},
    fit,
    kit::{Look, mark, press_small, tip},
    ledger::{self, past::Heavy},
    suite::{Act as Suite, DialogKind},
    theme::{Ink, control},
    view::{El, short_name, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, button, column, row, space, tooltip},
};

const TITLE: &str = "En çok harcayan mesajlar";
/// Letters of a message in the hint.
const WORDS: usize = 72;

/// The first line that says something.
fn first(raw: &str) -> Option<&str> {
    let own = huddlemux_core::handoff::own(raw);
    own.lines().map(str::trim).find(|line| !line.is_empty())
}

impl App {
    pub(super) fn hotspots_part(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let (count, top) = t.heaviest();
        // One message has nothing to be compared with.
        if count < 2 || top.len() < 2 {
            return None;
        }
        let count = Some(small(format!("{count} mesaj"), c.muted));
        if self.detail_folded("hotspots") {
            return self.details_section("hotspots", TITLE, count, space(), c);
        }
        let shares = t.spending();
        let all = crate::app::Tab::spent_by(&shares, None).stats.tokens.total;
        let signs = shares.len() > 1;
        let rows = top
            .iter()
            .map(|one| self.heavy_row(one, all.max(1), signs, c));
        let rows = Column::with_children(rows).spacing(4);
        let hint = "Gereksiz mesajları ayıklayıp daha hafif yeni bir sohbet açar.";
        let lighter = Suite::Open(DialogKind::Prune).into();
        let lighter = press_small(DialogKind::Prune.title(), Look::Outline, Some(lighter));
        let lighter = tip(lighter, hint, tooltip::Position::Left);
        let body = column![rows, lighter].spacing(10);
        self.details_section("hotspots", TITLE, count, body, c)
    }
    fn heavy_row(&self, one: &Heavy<'_>, all: u64, signs: bool, c: Ink) -> El<'_> {
        let t = self.current();
        let (turn, used) = (one.turn, one.turn.stats.tokens.total);
        let doc = ledger::hotspot_doc(&t.docs, turn.at);
        let when = time::told(turn.at, time::now());
        // A message that is not loaded is named by its log, and by its time when that does
        // not say either.
        let said = doc.and_then(|doc| first(&doc.raw)).or(one.words);
        let name = said.map_or_else(|| when.clone(), str::to_owned);
        let share = used as f64 * 100. / all as f64;
        let meta = small(format!("{} · %{share:.0}", many(used)), c.muted);
        let sign = signs.then(|| mark(one.conn.provider(), 13., c));
        let name = fit::own(name).size(12.5).color(c.fg).width(Fill);
        let head = row![sign, name, meta].spacing(7).align_y(Center);
        let face = column![head, super::gauge(share, c.copper, c.edge)].spacing(4);
        let mut lines = vec![match signs {
            true => format!("{} · {when}", short_name(one.conn)),
            false => when,
        }];
        lines.extend(said.map(|said| format!("“{}”", crate::view::cut(said, WORDS))));
        lines.extend(spent::about_turn(turn));
        let jump: Option<Msg> = match doc {
            Some(doc) => Some(crate::walk::Act::To(t.id, doc.key).into()),
            None if t.has_older() && !t.busy => Some(ledger::Act::Seek(t.id, turn.at).into()),
            None => None,
        };
        let row = match jump {
            None => face.into(),
            Some(jump) => {
                lines.push("Tıkla, mesaja git".into());
                let face = button(face)
                    .width(Fill)
                    .padding([4, 6])
                    .style(|t, s| control(t, s, false))
                    .on_press(jump.clone());
                crate::bleed::bleed(crate::layer::focusable(face.into(), jump), 6.)
            }
        };
        tip(row, lines.join("\n"), tooltip::Position::Left)
    }
}
