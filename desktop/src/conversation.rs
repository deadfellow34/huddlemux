//! The editor stays in the same column and widget slot in both chat states.
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg, Page as Window, Tab, missed},
    clock,
    earlier::Earlier,
    fade::fade,
    kit::{Look, blank, ink, mark, press, scroll, tip},
    layout::GAP,
    navigation::{copying, tool},
    quote::hold,
    squeeze::squeeze,
    steady,
    theme::{Ink, surface},
    toast::Copied,
    view::{El, glyph, small},
    worker::Command,
};
use iced::{
    Alignment::{Center, End},
    Length::Fill,
    Padding,
    widget::{Column, button, column, container, row, sensor, space, stack, text_editor, tooltip},
};
/// Top padding of the message list.
const LIST_TOP: f32 = 18.;
/// The button that loads older messages, with the space under it.
const OLDER: f32 = 64.;
/// Room under a finished answer for its hover actions (copy, details).
const ACTIONS_H: f32 = 36.;
/// The round way back to the end, its room to the messages, and to the message box.
const BACK: f32 = 32.;
const BACK_NAME: &str = "back-to-the-end";
const NO_REPLY: &str = "Bu mesajdan sonra kaydedilmiş bir yanıt yok.";
const BESIDE: f32 = 8.;
const ABOVE: f32 = 10.;
/// The room for the messages that are out of view, among the names of the others.
const OVER: u64 = u64::MAX;
const UNDER: u64 = OVER - 1;
#[cfg(test)]
mod band;
impl Tab {
    /// Older logs can end with just the user's message. Only describe what
    /// is missing from the log once live work and delivery checks have settled.
    fn missing_reply(&self) -> bool {
        let Some(last) = self.docs.last() else {
            return false;
        };
        if !last.user || last.recap || last.input.is_some() || last.attempt.is_some() {
            return false;
        }
        if self.occupied()
            || self.runs_there()
            || self.response.is_some()
            || self.streaming
            || self.makes()
            || self.held.is_some()
            || self.followups.direction.is_some()
            || !self.followups.queue.rows().is_empty()
        {
            return false;
        }
        let Some(s) = &self.ssh else {
            return self.history_gen != 0 || self.chat.id.is_some() || self.chat.remote.is_some();
        };
        s.key != 0
            && !s.lost
            && !s.starting
            && !s.asks()
            && !s.polling
            && !s.uncertain
            && !s.unsure
            && s.terminal.is_empty()
            && s.follow.told()
            && !s.delivery.awaiting_receipt()
    }

    pub fn welcome(&self) -> bool {
        !self.busy
            && !self.loading
            && self.docs.is_empty()
            && self.chat.id.is_none()
            && self.chat.remote.is_none()
            && self.carry.is_none()
    }
    /// All messages are in view at once.
    pub(crate) fn fits(&self) -> bool {
        let above = LIST_TOP + if self.has_older() { OLDER } else { 0. };
        let below = crate::busy_line::list_bottom(self.live().is_some());
        above + self.heights.total() as f32 + below <= self.viewport
    }
}
/// Something above the composer, with the room below it. An empty slot is a
/// Shrink space: a Column drops a child that is nothing, and the composer
/// after it would lose its place.
fn slot(content: Option<El<'_>>) -> El<'_> {
    match content {
        Some(content) => container(content)
            .width(Fill)
            .padding(Padding::ZERO.bottom(8))
            .into(),
        None => space().into(),
    }
}
impl App {
    /// Height the message list is windowed for.
    pub(crate) fn list_viewport(&self) -> f32 {
        let t = self.current();
        if t.viewport > 0. {
            t.viewport
        } else {
            (self.height - 196.).max(120.)
        }
    }
    /// Builds the raw-view editors of the drawn messages only. "Ham kaynak"
    /// switches a whole turn, which can be long, and an editor shapes all of
    /// its text when it is built.
    pub(crate) fn raw_editors(&mut self) {
        let viewport = self.list_viewport();
        let t = self.tab();
        let (start, end, _, _) = t.visible(viewport);
        t.keep_markdown(start, end);
        for i in start..end {
            let waits = t.docs[i].raw_view && t.docs[i].selection.is_none();
            if waits && !t.hidden(i) {
                let text = text_editor::Content::with_text(&t.docs[i].raw);
                t.docs[i].selection = Some(text)
            }
        }
    }
    pub fn chat(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let empty = self.starts();
        let width = self.chat_width();
        let content: El = if empty {
            self.start_head(width, c)
        } else {
            let id = t.id;
            // The messages fade out above the box; the lane of the scroller does not.
            let beside = [(self.pane_width() - width) / 2.; 2];
            sensor(fade(self.messages(c, width), c.bg, beside, None))
                .key(id)
                .on_show(move |s| Msg::Viewport(id, s.height))
                .on_resize(move |s| Msg::Viewport(id, s.height))
                .into()
        };
        // What comes and goes above the composer has a slot of its own: iced
        // keeps widget state by position, and the editor must keep its focus.
        let error = (!t.error.is_empty()).then(|| {
            let strip = container(self.trouble(c));
            strip.padding(Padding::ZERO.top(ABOVE)).into()
        });
        // Floats over the list, so the list keeps its size when it comes.
        let latest: El = if empty || t.follow || t.docs.is_empty() {
            space().into()
        } else {
            self.latest(c)
        };
        let asked = self.asked_line(c).unwrap_or_else(|| space().into());
        let content = stack![content, latest, asked, self.find_bar(c)];
        // A long request may come close to the header, but does not touch it.
        let mut permit = self.permit(c);
        // Keep the request readable even with a queue and an SSH status bar.
        // The draft and pending messages stay on the tab.
        let reviewing = permit.is_some() && self.height < 600.;
        let question = match t.wants() {
            Some(crate::permit::Want::Answer) => permit.take(),
            _ => None,
        };
        // Nobody waits for these. They leave the conversation free.
        let permit = permit.or_else(|| self.open_questions(c));
        let content = stack![crate::layer::background(
            content.into(),
            question.is_some(),
            false
        )]
        .push(question.map(|card| {
            container(container(card).max_width(width.min(680.)))
                .padding(12)
                .center(Fill)
                .style(move |_| container::Style::default().background(c.veil()))
        }));
        let permit = permit.map(|card| container(card).padding(Padding::ZERO.top(8)).into());
        let below = match empty {
            true => 0.,
            false if self.height < 630. => 14.,
            false => 24.,
        };
        // It gives way, so the message box is always in view.
        let parts = [
            slot(error),
            slot(permit),
            if reviewing {
                space().into()
            } else {
                self.composer(c)
            },
            space().height(below).into(),
        ];
        let footer = container(squeeze(parts, 1, 0.)).width(width);
        let footer = container(footer).center_x(Fill);
        let after: El = if empty {
            self.start_ways(width, c)
        } else {
            space().into()
        };
        column![content, footer, after]
            .width(Fill)
            .height(Fill)
            .into()
    }
    /// What went wrong, and the page that helps when a provider was not reached.
    pub(crate) fn trouble(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let words = iced_selection::text(crate::lang::say(&t.error))
            .size(13)
            .wrapping(text::Wrapping::WordOrGlyph)
            .style(ink(c.fg))
            .width(Fill);
        // What is said of a chat that came back is no failure.
        let back = self.keep.told(t);
        let order = t.order.as_ref().filter(|order| t.error == missed(order));
        let again = order.filter(|_| !t.busy).map(|order| {
            let msg = Msg::Start(order.clone());
            press("Yeniden dene", Look::Outline, Some(msg))
        });
        let help = if order.is_some() {
            let page = Msg::Page(Window::Connections);
            Some(press("Bağlantılar", Look::Plain, Some(page)))
        } else if back && t.homeless() {
            Some(press("Klasör seç", Look::Outline, Some(Msg::Choose)))
        } else {
            None
        };
        let close = tool("close", "Kapat", Msg::Dismiss, c);
        let (sign, tone) = if back {
            ("info", c.gold)
        } else {
            ("warn", c.red)
        };
        let strip = row![glyph(sign, tone, 16.), words, help, again, close];
        container(strip.spacing(9).align_y(Center))
            .padding(Padding::from([4, 6]).left(14))
            .style(move |_| surface(tone.scale_alpha(0.1), tone.scale_alpha(0.35), 12.))
            .into()
    }
    /// Instead of messages: they are on their way, or the provider has them.
    fn no_messages(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let sign = mark(t.chat.connection.provider(), 26., c);
        let bottom = crate::busy_line::list_bottom(t.live().is_some());
        let room = (self.list_viewport() - LIST_TOP - bottom).max(150.);
        let page = if t.loading {
            blank(sign, "Son mesajlar yükleniyor…", "", None, c)
        } else if t.chat.remote.is_some() && !t.busy {
            let load = press(
                "Geçmişi yükle",
                Look::Primary,
                Some(Msg::Start(Command::Open(true))),
            );
            let more = "Huddlemux bu sohbetin yalnızca adını biliyor. Mesajları görmek için asistandan yükle.";
            blank(sign, "Mesajlar henüz burada değil", more, Some(load), c)
        } else {
            return space().into();
        };
        container(page).height(room).into()
    }
    /// The way back to the end. News wait there in words, over the middle of the list.
    /// Without any it is a sign beside the messages, where it covers nothing.
    fn latest(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let news = if t.unread {
            Some(("Yeni hata, mesaja git", c.red))
        } else if t.fresh {
            Some(("Yanıt hazır, sona git", c.success))
        } else {
            None
        };
        let floats = |face, corner: f32| {
            let face = button(face).style(crate::kit::floating(corner, c));
            face.on_press(Msg::Latest)
        };
        if let Some((title, tone)) = news {
            let words = row![glyph("down", tone, 15.), text(title).size(13).color(c.fg)]
                .spacing(7)
                .align_y(Center);
            let pill = floats(El::from(words), 17.).padding(Padding::from([7, 14]).left(10));
            let pill = crate::layer::focusable(pill.into(), Msg::Latest);
            return container(pill)
                .center_x(Fill)
                .align_bottom(Fill)
                .padding(Padding::ZERO.bottom(ABOVE))
                .into();
        }
        // While an answer is on its way its colour says so.
        let (tone, hint) = match t.busy {
            true => (
                c.provider(t.chat.connection.provider()),
                "Yanıt sürüyor, sona git",
            ),
            false => (c.fg, "En sona git"),
        };
        let sign = container(glyph("down", tone, 16.)).center(BACK - 2.);
        let round = floats(sign.into(), BACK / 2.).padding(1);
        let round = crate::layer::focusable(round.into(), Msg::Latest);
        let round = container(tip(round, hint, tooltip::Position::Top)).id(BACK_NAME);
        let gutter = (self.pane_width() - self.chat_width()) / 2.;
        let right = if gutter >= BESIDE + BACK + BESIDE / 2. {
            gutter - BESIDE - BACK
        } else {
            gutter
        };
        container(round)
            .align_right(Fill)
            .align_bottom(Fill)
            .padding(Padding::ZERO.bottom(ABOVE).right(right))
            .into()
    }
    fn messages(&self, c: Ink, width: f32) -> El<'_> {
        let t = self.current();
        let (start, end, above, below) = t.visible(self.list_viewport());
        let padding = Padding::ZERO
            .top(LIST_TOP)
            .bottom(crate::busy_line::list_bottom(t.live().is_some()));
        // GAP separates the header rows; the messages carry their own gaps.
        let mut docs = Column::new().width(width).spacing(GAP).padding(padding);
        if t.docs.is_empty() {
            docs = docs.push(self.no_messages(c))
        } else if t.has_older() {
            let (title, msg) = if t.reads_older() {
                ("Önceki mesajlar yükleniyor…", None)
            } else if t.busy && (t.ssh.is_none() || t.end.is_none()) {
                ("Yanıt bitince geçmiş yüklenebilir", None)
            } else {
                ("Önceki mesajları yükle", Some(Msg::History))
            };
            let older = container(press(title, Look::Outline, msg)).center_x(Fill);
            docs = docs.push(older.height(OLDER - GAP))
        }
        let mut list: Vec<(u64, El)> = Vec::new();
        if above > 0. {
            list.push((OVER, space().height(above).into()))
        }
        let id = t.id;
        let len = t.docs.len();
        let mut days = if self.prefs.clock {
            clock::day_breaks(
                &t.docs,
                start..end,
                |i| t.hidden(i),
                huddlemux_core::time::now(),
            )
        } else {
            Vec::new()
        }
        .into_iter();
        for (i, d) in t.docs.iter().enumerate().take(end).skip(start) {
            if t.hidden(i) {
                days.next();
                continue;
            }
            let msg = if d.recap {
                self.recap(i, d, c)
            } else if d.user {
                let line = self.question(i, d, c);
                let sent = d.at.filter(|_| self.prefs.clock);
                let content: El = match sent {
                    Some(at) => column![line, clock::bubble_clock(at, c)]
                        .align_x(End)
                        .into(),
                    None => line,
                };
                let content = container(content).align_right(Fill);
                let bubble: El = match d.came {
                    Some(at) => self.arrives_at(content, 12., Some(at)),
                    None => content.into(),
                };
                if i + 1 == len && t.missing_reply() {
                    let hint = row![glyph("info", c.muted, 14.), small(NO_REPLY, c.muted)]
                        .spacing(6)
                        .align_y(Center);
                    column![bubble, hint].spacing(8).into()
                } else {
                    bubble
                }
            } else {
                self.answer(i, d, c)
            };
            // The heading is part of the measured message, so the height
            // window stays exact.
            let opening = i == 0 && d.user && t.end.is_none() && t.continuation.is_none();
            // Where the earlier messages stand in this list there is nothing to open.
            let apart = matches!(t.earlier, Earlier::Unknown | Earlier::Lost(_));
            let source = (d.continued || opening)
                && apart
                && self.previous_chat().is_some()
                && t.continuation.as_ref().is_none_or(|p| i == p.through)
                && !t.docs[i + 1..].iter().any(|later| later.continued);
            let msg = if d.continued || source {
                let heading = if source {
                    let open = Msg::Transfer(t.id, crate::transfer::Act::Source);
                    let prior =
                        crate::kit::press_small("Önceki sohbeti aç", Look::Outline, Some(open));
                    row![crate::view::line(c), prior, crate::view::line(c)]
                        .spacing(12)
                        .align_y(Center)
                        .into()
                } else {
                    clock::heading("Önceki sohbetten devam".into(), c)
                };
                column![heading, msg].spacing(clock::HEADING_SPACING).into()
            } else {
                msg
            };
            let day = days.next().flatten();
            let msg = match day {
                Some(label) => column![clock::heading(label, c), msg]
                    .spacing(clock::HEADING_SPACING)
                    .into(),
                None => msg,
            };
            let msg = if let Some(pages) = t.skipped_pages.get(&t.place(i)) {
                let load = crate::find::Ask::Fill(t.place(i), pages[0]);
                let button = press("Atlanan mesajları yükle", Look::Outline, Some(load.into()));
                column![container(button).center_x(Fill), msg]
                    .spacing(12)
                    .into()
            } else {
                msg
            };
            // The gap sits outside the sensor: Heights entry i is the gap
            // plus the measured height. Whatever is laid out is measured, also
            // out of view: the spacers must match what is drawn.
            list.push((
                t.place(i),
                container(
                    sensor(msg)
                        .key((id, i, len))
                        .on_show(move |s| Msg::Measure(id, len, i, s.height))
                        .on_resize(move |s| Msg::Measure(id, len, i, s.height))
                        .anticipate(f32::INFINITY),
                )
                .id(steady::name(t.place(i)))
                .padding(Padding::ZERO.top(t.gap(i)))
                .into(),
            ))
        }
        if below > 0. {
            list.push((UNDER, space().height(below).into()))
        }
        if !t.docs.is_empty() {
            docs = docs.push(hold(list, self.marked_bar(c), t.id, &self.marking))
        }
        let body = container(docs).center_x(Fill);
        let list = scroll(body)
            .anchor_bottom()
            .auto_scroll(true)
            .id(steady::LIST)
            .height(Fill)
            .width(Fill)
            .on_scroll(|v| Msg::Scrolled(v.absolute_offset_reversed().y, v.absolute_offset().y));
        let list = crate::smooth::turning(list, self.moves(), Some(Msg::Wheel));
        steady::steady(list, !t.follow)
    }
    fn answer<'a>(&'a self, i: usize, d: &'a Doc, c: Ink) -> El<'a> {
        let t = self.current();
        let mut doc = self.story(i, d, c);
        doc = doc.push(self.turn_files(d, i + 1 == t.docs.len(), c));
        if let Some(a) = &d.attempt
            && a.failure.is_some()
            && a.end.is_some()
        {
            doc = doc.push(self.failure_row(a, c, i));
        } else if d.answered()
            && d.attempt.as_ref().is_none_or(|a| a.end.is_some())
            && t.ends_turn(i)
        {
            // Only the last answer of a turn reserves the band; its actions
            // act on the whole turn.
            let actions = row![
                copying(
                    "Yanıtı kopyala",
                    Msg::Copy(i),
                    self.just_copied(Copied::Message(t.id, i)),
                    c
                ),
                self.dots(i, "Yanıt seçenekleri", c)
            ];
            let base = column![doc, self.footer_band(clock::footer(d), d, c)];
            return self.uncovered(i, base, container(actions).align_bottom(Fill));
        }
        if d.attempt.as_ref().is_some_and(|a| a.end.is_none()) && (d.answered() || self.prefs.clock)
        {
            // Keep the band the finished turn gets (a text answer's actions, a
            // tools-only turn's clock) so its end does not move the list.
            return column![doc, space().height(ACTIONS_H)].into();
        }
        if clock::bare_turn(d) && self.prefs.clock {
            // Empty when the end was not observed, so it still matches.
            return column![doc, self.footer_band(clock::bare_footer(d), d, c)].into();
        }
        doc.into()
    }
    /// The answer's action band. What it used and the clock sit right, clear of the
    /// hover actions on the left.
    fn footer_band<'a>(&self, footer: Option<String>, d: &Doc, c: Ink) -> El<'a> {
        let footer = footer.filter(|_| self.prefs.clock);
        let spent = d.spent.as_deref().map(|spent| spent.words(c));
        let between = (footer.is_some() && spent.is_some()).then(|| small(" · ", c.muted));
        let footer = footer.map(|s| small(s, c.muted));
        row![space().width(Fill), spent, between, footer]
            .height(ACTIONS_H)
            .align_y(Center)
            .into()
    }
}

#[cfg(test)]
mod tests;
