//! The sheet of one sub-agent, drawn with the parts of a chat. It shows all that the
//! sub-agent said and did, whatever the settings hide in the chat itself.
use super::{
    Kind, bubble,
    crew::{facts, history, icon, tone},
    first_block, fold,
    step::pressed,
    view::PART,
};
use crate::lang::text;
use crate::{
    aide::{Act, LIST, ROSTER, Sheet, Source},
    app::{App, Doc},
    composer::tint,
    fit::fit,
    kit::{Look, mark, press, press_small, scroll_beside},
    navigation::tool,
    prose::{Page, Place},
    steady,
    theme::{Ink, control, raised, surface, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{agents::Status, connection::Connection, time};
use iced::{
    Alignment::{Center, End},
    Color,
    Length::{Fill, Shrink},
    Padding,
    font::Weight,
    widget::{Column, button, column, container, opaque, row, space, stack},
};
use std::ops::Range;

const INSIDE: f32 = 18.;
const LANE: f32 = 14.;
const MAX_WIDTH: f32 = 1640.;
const SIDE_BY_SIDE: f32 = 980.;

const SEALED: &str = "Codex, alt ajana verdiği görevi şifreli saklıyor. Burada yalnızca adı, adımları ve yanıtı görünür.";
const CUT: &str = "Kayıt çok uzun. Görev ile son kısmı görünüyor, arası atlandı.";
const LOOKS: &str = "Kaydı okunuyor…";
const YET: &str = "Kaydı henüz yok, yazmaya başlayınca burada görünür.";

/// Something of the story, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// What it was told, first of all its task.
    Asked(usize),
    Steps(usize, Range<usize>),
    Piece(usize, usize),
}
fn parts(docs: &[Doc]) -> Vec<Part> {
    let mut parts = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let Some(a) = d.attempt.as_ref().filter(|_| !d.user) else {
            parts.push(Part::Asked(i));
            continue;
        };
        let mut from = 0;
        for (n, piece) in d.pieces.iter().enumerate() {
            let empty = match piece.kind {
                Kind::Answer => false,
                Kind::Plan => a.plan.is_empty(),
                _ => piece.text.trim().is_empty(),
            };
            if empty {
                continue;
            }
            if piece.after > from {
                parts.push(Part::Steps(i, from..piece.after))
            }
            from = from.max(piece.after);
            parts.push(Part::Piece(i, n))
        }
        if a.steps.len() > from {
            parts.push(Part::Steps(i, from..a.steps.len()))
        }
    }
    parts
}
/// A quiet sentence of Ortak itself.
fn note<'a>(sign: &str, words: &'a str, c: Ink) -> El<'a> {
    let words = text(words).size(13).line_height(1.45).color(c.muted);
    let line = row![glyph(sign, c.muted, 15.), words.width(Fill)];
    line.spacing(9).into()
}

impl App {
    pub(crate) fn aide_sheet(&self, c: Ink) -> Option<El<'_>> {
        let sheet = self.current().aides.open.as_deref()?;
        // The sheet occupies the window, independently of the chat width
        // preference and any panels behind the scrim.
        let margin = if self.width < 680. { 8. } else { 18. };
        let width = (self.width - 2. * margin).clamp(1., MAX_WIDTH);
        let others = self
            .current()
            .beside_aide()
            .filter(|(a, _)| a.agents.len() > 1);
        let wide = width >= SIDE_BY_SIDE;
        let rail = if wide && others.is_some() {
            (width * 0.215).clamp(222., 292.)
        } else {
            0.
        };
        let room = (width - rail - 2. * INSIDE - 8.).max(1.);
        let choosing = !wide && sheet.choosing && others.is_some();
        let story = container(self.aide_story(sheet, room, c)).padding(
            Padding::ZERO
                .top(4)
                .left(INSIDE)
                .bottom(INSIDE)
                .right(INSIDE - LANE + 6.),
        );
        let story = scroll_beside(story, 6.)
            .id(LIST)
            .width(Fill)
            .anchor_bottom()
            .auto_scroll(true)
            .on_scroll(|v| Act::Scrolled(v.absolute_offset().y).into());
        let story = steady::steady_in(story.into(), LIST, !sheet.follow);
        let story = crate::fade::ruled(story, c.edge);
        let story = container(story).id("aide-detail").width(Fill).height(Fill);
        let roster = others
            .filter(|_| wide || choosing)
            .map(|(a, i)| self.aide_roster(a, i, c));
        let body: El<'_> = if wide {
            let side = roster.map(|list| container(list).width(rail).height(Fill));
            let divider = side.is_some().then(|| {
                container(space())
                    .width(1)
                    .height(Fill)
                    .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
            });
            row![side, divider, story].height(Fill).into()
        } else {
            let log = crate::layer::background(story.into(), choosing, false);
            stack![log].push(roster.map(opaque)).height(Fill).into()
        };
        let line = container(space())
            .height(1)
            .width(Fill)
            .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.));
        let card = column![self.aide_head(sheet, width, c), line, body];
        let card = container(card)
            .id("aide-sheet")
            .width(Fill)
            .height(Fill)
            .max_width(MAX_WIDTH)
            .clip(true)
            .style(move |_| raised(c.layer, c.rim(), 16., true));
        let card = self.arrives(opaque(card), 10.);
        let place = container(card)
            .padding(Padding::from(margin).top(32.))
            .center(Fill);
        let veil = self.scrim(Act::Leave.into(), true);
        Some(opaque(stack![veil, place].width(Fill)))
    }
    fn aide_roster<'a>(&'a self, turn: &'a crate::turn::Attempt, current: usize, c: Ink) -> El<'a> {
        let mut list = Column::new().width(Fill).spacing(3);
        for (index, agent) in turn.agents.iter().enumerate() {
            let active = index == current;
            let color = tone(agent.status, c.provider(turn.connection.provider()), c);
            let title = crate::fit::own(&agent.title)
                .width(Fill)
                .size(13.)
                .color(c.fg)
                .font(weight(if active {
                    Weight::Semibold
                } else {
                    Weight::Medium
                }));
            let mut meta = vec![agent.status.label().to_owned()];
            if agent.millis() >= 1000 {
                meta.push(time::elapsed(agent.millis() / 1000))
            }
            if let Some(n) = agent.tokens {
                meta.push(format!("{} token", crate::busy_line::tokens(n)))
            }
            let details = fit(meta.join(" · ")).width(Fill).size(11.5).color(c.muted);
            let name = column![title, details].spacing(3).width(Fill);
            let action = crate::app::Msg::from(Act::Pick(turn.id, agent.number));
            let content = row![glyph(icon(agent.status), color, 14.), name]
                .spacing(9)
                .align_y(Center);
            let item = button(content)
                .width(Fill)
                .padding([8, 9])
                .style(move |theme, state| control(theme, state, active))
                .on_press(action.clone());
            list = list.push(crate::layer::focusable(item.into(), action));
        }
        let head = row![
            glyph("agent", c.muted, 15.),
            text("Alt ajanlar")
                .size(13)
                .color(c.fg)
                .font(weight(Weight::Semibold)),
            space().width(Fill),
            small(turn.agents.len().to_string(), c.muted)
        ]
        .align_y(Center)
        .spacing(7);
        let items = scroll_beside(list, 3.).id(ROSTER).width(Fill).height(Fill);
        container(column![container(head).padding([6, 9]), items].spacing(6))
            .padding(9)
            .width(Fill)
            .height(Fill)
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }

    fn aide_head<'a>(&'a self, sheet: &'a Sheet, width: f32, c: Ink) -> El<'a> {
        let t = self.current();
        let (row, status) = (&sheet.row, sheet.row.status);
        let tone = tone(status, c.provider(t.chat.connection.provider()), c);
        let seconds = row.millis() / 1000;
        let mut told = vec![status.label().to_owned()];
        if seconds > 0 {
            told.push(time::elapsed(seconds))
        }
        told.extend(facts(row));
        let title = crate::fit::own(&row.title)
            .size(15.)
            .color(c.fg)
            .width(Fill);
        let title = title.font(weight(Weight::Semibold));
        let told = fit(told.join(", ")).size(12.5).color(c.muted).width(Fill);
        let words = column![title, told].spacing(3).width(Fill);
        let stop = t.may_stop(sheet.turn, row).then(|| {
            let ends = t.stopping(row);
            let words = if ends { "Durduruluyor…" } else { "Durdur" };
            let msg = (!ends).then(|| Act::Stop.into());
            crate::kit::press_as(words.into(), "Durduruluyor…", Look::Outline, msg)
        });
        let answered = sheet.docs.iter().any(|d| !d.user && d.answered());
        let copy = answered.then(|| tool("copy", "Yanıtı kopyala", Act::Copy.into(), c));
        let others = t.beside_aide().filter(|(a, _)| a.agents.len() > 1);
        let others = others.map(|(a, i)| {
            let count = small(format!("{} / {}", i + 1, a.agents.len()), c.muted);
            let choose = (width < SIDE_BY_SIDE).then(|| {
                press_small(
                    if sheet.choosing {
                        "Geri"
                    } else {
                        "Alt ajanlar"
                    },
                    Look::Outline,
                    Some(Act::Roster.into()),
                )
            });
            let arrows = width >= 460.;
            row![
                choose,
                arrows.then(|| tool("back", "Önceki alt ajan", Act::Go(false).into(), c)),
                count,
                arrows.then(|| tool("next", "Sonraki alt ajan", Act::Go(true).into(), c))
            ]
            .spacing(5)
            .align_y(Center)
        });
        let close = tool("close", "Kapat", Act::Leave.into(), c);
        let info = row![glyph(icon(status), tone, 18.), words]
            .spacing(10)
            .width(Fill)
            .align_y(Center);
        let actions = row![others, copy, close].spacing(4).align_y(Center);
        let head: El<'a> = if width < 680. {
            column![
                info,
                row![stop, space().width(Fill), actions].align_y(Center)
            ]
            .spacing(5)
            .into()
        } else {
            row![info, stop, actions].spacing(11).align_y(Center).into()
        };
        container(head)
            .padding(Padding::from([12., 10.]).left(INSIDE))
            .into()
    }
    /// All that is known of it, from its task on.
    fn aide_story<'a>(&'a self, sheet: &'a Sheet, room: f32, c: Ink) -> El<'a> {
        let mut page = Column::new().width(Fill).spacing(PART);
        match sheet.source {
            Source::Log => {}
            Source::None(why) => {
                let told = (!sheet.row.history.is_empty()).then(|| history(&sheet.row, c));
                return page.push(note("info", why, c)).push(told).into();
            }
            Source::Waits | Source::Yet => {
                let words = if sheet.source == Source::Yet {
                    YET
                } else {
                    LOOKS
                };
                let told = (!sheet.row.history.is_empty()).then(|| history(&sheet.row, c));
                return page.push(note("clock", words, c)).push(told).into();
            }
        }
        let parts = parts(&sheet.docs);
        let first = parts.len().saturating_sub(sheet.shown);
        page = page.push(sheet.sealed.then(|| note("shield", SEALED, c)));
        // The task stands at the top also when parts after it are not shown.
        let task = parts.first().filter(|p| matches!(p, Part::Asked(_)));
        if let Some(task) = task.filter(|_| first > 0) {
            page = page.push(self.aide_part(sheet, task, room, c))
        }
        page = page.push(sheet.cut.then(|| note("info", CUT, c)));
        if first > 0 {
            let words = "Daha öncekileri göster";
            let more = press(words, Look::Outline, Some(Act::More.into()));
            page = page.push(container(more).center_x(Fill))
        }
        for (k, part) in parts.iter().enumerate().skip(first) {
            let part = container(self.aide_part(sheet, part, room, c)).width(Fill);
            page = page.push(part.id(steady::name(k as u64)))
        }
        page.push(self.aide_end(sheet, c)).into()
    }
    fn aide_part<'a>(&'a self, sheet: &'a Sheet, part: &Part, room: f32, c: Ink) -> El<'a> {
        match part {
            Part::Asked(i) => self.aide_asked(*i, &sheet.docs[*i], room, c),
            Part::Steps(i, range) => match &sheet.docs[*i].attempt {
                Some(a) => self.group_in(a, range.clone(), room, c),
                None => space().into(),
            },
            Part::Piece(i, n) => {
                let last = i + 1 == sheet.docs.len();
                self.aide_piece((*i, last), &sheet.docs[*i], *n, room, c)
            }
        }
    }
    fn aide_asked<'a>(&'a self, i: usize, d: &'a Doc, room: f32, c: Ink) -> El<'a> {
        let head = fold::head(&d.raw).filter(|_| !d.open);
        let more = (head.is_some() || d.open).then(|| {
            let (sign, words) = match d.open {
                true => ("less", "Kısalt"),
                false => ("down", "Tamamını göster"),
            };
            let words = text(words).size(13).color(c.muted);
            let words = row![words, glyph(sign, c.muted, 13.)];
            let words = words.spacing(6).align_y(Center);
            container(pressed(words, 4., Act::Whole(i).into())).padding(Padding::ZERO.top(8))
        });
        let font = self.prefs.font as f32;
        let words = tint::words(head.unwrap_or(&d.raw), font, c.fg, &[], c);
        let words = bubble(column![words, more], room, c);
        let name = (i == 0).then(|| small("Görev", c.muted));
        let line = column![name, words].spacing(5).align_x(End);
        container(line).align_right(Fill).into()
    }
    /// `at`: the message, and whether it is the last one. Its last words are the answer.
    fn aide_piece<'a>(
        &'a self,
        at: (usize, bool),
        d: &'a Doc,
        n: usize,
        width: f32,
        c: Ink,
    ) -> El<'a> {
        let (i, last) = at;
        let piece = &d.pieces[n];
        let over = d.attempt.as_ref().is_some_and(|a| a.end.is_some());
        let font = self.prefs.font as f32;
        let page = |c: Ink, size: f32, room: f32| {
            let mut page = Page::new(c, size, room, Place::Aide(i), d);
            page.wrap = self.current().wrap;
            page.begin(first_block(n)).view(piece.items(&d.raw))
        };
        let quiet = |words: El<'a>| -> El<'a> {
            let style = move |_: &iced::Theme| container::Style {
                text_color: Some(c.muted),
                ..Default::default()
            };
            container(words).width(Fill).style(style).into()
        };
        match (piece.kind, &d.attempt) {
            (Kind::Plan, Some(a)) => self.plan(a, c),
            (Kind::Answer, _) if last && over && Some(n) == d.final_part() => page(c, font, width),
            (Kind::Answer | Kind::Remark, _) if over => quiet(page(c.quiet(), font, width)),
            (Kind::Answer | Kind::Remark, _) => page(c, font, width),
            _ => {
                let words = quiet(page(c.quiet(), (font - 1.).max(12.), width - 18.));
                let bar = container(space()).width(2).height(Fill);
                let bar = bar.style(move |_| surface(c.edge, Color::TRANSPARENT, 1.));
                row![bar, words].spacing(14).height(Shrink).into()
            }
        }
    }
    /// The last line says how it stands, unless its answer is there.
    fn aide_end<'a>(&'a self, sheet: &'a Sheet, c: Ink) -> Option<El<'a>> {
        let status = sheet.row.status;
        let connection: Connection = self.current().chat.connection;
        let own = c.provider(connection.provider());
        let (sign, words): (El, &str) = match status {
            Status::Running | Status::Waiting => {
                let sign = mark(connection.provider(), 16., c);
                (
                    sign,
                    if status == Status::Waiting {
                        "Bekliyor"
                    } else {
                        "Çalışıyor"
                    },
                )
            }
            Status::Complete | Status::Idle => return None,
            Status::Failed => (glyph("warn", c.red, 15.), "Hata ile bitti"),
            Status::Stopped => (glyph("stop", tone(status, own, c), 15.), "Durduruldu"),
            Status::Lost => (
                glyph("warn", c.red, 15.),
                "Nasıl bittiği bilinmiyor, asistan artık ondan haber vermiyor",
            ),
        };
        let line = row![sign, small(words, c.muted)].spacing(9).align_y(Center);
        Some(line.into())
    }
}
#[cfg(test)]
mod tests;
