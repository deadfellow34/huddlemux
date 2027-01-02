//! The messages of the chat that used the most tokens, whichever assistant had them.
use super::{many, spent};
use crate::{
    app::{App, Msg},
    fit,
    kit::{Look, mark, press_small, scroll, tip},
    ledger::{self, past::Heavy},
    suite::{Act as Suite, DialogKind},
    theme::{Ink, control, surface},
    view::{El, glyph, short_name, small},
};
use huddlemux_core::{archive::ledger::asked_words, time};
use iced::{
    Alignment::Center,
    Length::{Fill, Shrink},
    Padding,
    widget::{Column, button, column, container, row, space, text, tooltip},
};

const TITLE: &str = "En çok harcayan mesajlar";
/// Letters of a message in the hint.
const WORDS: usize = 72;
/// The words of a long question scroll below this height.
const TALL: f32 = 280.;

/// The first line that says something.
fn first(raw: &str) -> Option<&str> {
    let own = huddlemux_core::handoff::own(raw);
    own.lines().map(str::trim).find(|line| !line.is_empty())
}

/// All that was asked, and the ways to go on from there.
fn question(whole: &str, jump: Option<Msg>, c: Ink) -> El<'static> {
    let words = crate::lang::own(asked_words(whole))
        .size(12.5)
        .color(c.fg)
        .wrapping(text::Wrapping::WordOrGlyph)
        .width(Fill);
    let words = container(words).padding(Padding::ZERO.right(10));
    let words = container(scroll(words).height(Shrink)).max_height(TALL);
    let copy = Msg::CopyText(whole.to_owned());
    let copy = press_small("Kopyala", Look::Outline, Some(copy));
    let jump = jump.map(|jump| press_small("Mesaja git", Look::Outline, Some(jump)));
    let ways = row![jump, copy].spacing(6);
    container(column![words, ways].spacing(8))
        .padding(10)
        .width(Fill)
        .style(move |_| surface(c.active, c.edge, 8.))
        .into()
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
        let own = doc.map(|doc| huddlemux_core::handoff::own(&doc.raw).trim());
        let whole = own.filter(|own| !own.is_empty()).or(one.words);
        let said = whole.and_then(first);
        let name = said.map_or_else(|| when.clone(), str::to_owned);
        let share = used as f64 * 100. / all as f64;
        let meta = small(format!("{} · %{share:.0}", many(used)), c.muted);
        let sign = signs.then(|| mark(one.conn.provider(), 13., c));
        let name = fit::own(name).size(12.5).color(c.fg).width(Fill);
        let open = whole.is_some() && t.book.unfolded == Some(turn.at);
        let arrow = whole.map(|_| glyph(if open { "down" } else { "next" }, c.muted, 11.));
        let head = row![sign, name, meta, arrow].spacing(7).align_y(Center);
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
        let press = match whole {
            Some(_) => Some((ledger::Act::Words(turn.at).into(), "Tıkla, tamamını gör")),
            None => jump.clone().map(|jump| (jump, "Tıkla, mesaja git")),
        };
        let row = match press {
            None => face.into(),
            Some((jump, hint)) => {
                lines.push(hint.into());
                let face = button(face)
                    .width(Fill)
                    .padding([4, 6])
                    .style(|t, s| control(t, s, false))
                    .on_press(jump.clone());
                crate::bleed::bleed(crate::layer::focusable(face.into(), jump), 6.)
            }
        };
        let row = tip(row, lines.join("\n"), tooltip::Position::Left);
        match whole.filter(|_| open) {
            Some(whole) => column![row, question(whole, jump, c)].spacing(6).into(),
            None => row,
        }
    }
}
