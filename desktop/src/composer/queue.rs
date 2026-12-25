//! Messages that wait for the end of the turn, on the top edge of the
//! message box they came from.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    fit::fit,
    follow::Action,
    kit::{Look, SCROLL_LANE, press, scroll, sends, writing},
    layer::focusable,
    navigation::small_tool,
    pictures,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, Shrink},
    Padding,
    border::Radius,
    font::Weight,
    widget::{Column, button, column, container, row, text_editor},
};

/// The editor of a waiting message.
pub const EDITOR: &str = "queue-edit";
const HEAD: f32 = 30.;
const ROW: f32 = 30.;
/// How far the drawer stands in from the sides of the box.
const INSET: f32 = 14.;

/// A small button with a word, at the head of the drawer.
pub(crate) fn small_press<'a>(words: &'static str, msg: Msg, c: Ink) -> El<'a> {
    let words = text(words).size(12).font(weight(Weight::Medium));
    let face = button(container(words.color(c.muted)).center_y(Fill))
        .padding([0, 8])
        .height(24)
        .on_press(msg.clone())
        .style(|t, s| control(t, s, false));
    focusable(face.into(), msg)
}
/// What stands at the end of a message that the assistant has not read yet.
fn on_way<'a>(c: Ink) -> El<'a> {
    // Ends where the sign of a tool ends.
    container(small("Yanıta iletiliyor", c.muted))
        .padding(Padding::ZERO.right(8))
        .into()
}
/// A message without its lines.
fn line<'a>(text: &str, c: Ink) -> El<'a> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    fit(words).size(13.).color(c.fg).width(Fill).into()
}
/// What can be done with a waiting message. `up`: others come before it. `down`: others come
/// after it. `steers`: the answer that runs takes it.
fn tools<'a>(id: u64, up: bool, down: bool, steers: bool, c: Ink) -> El<'a> {
    let tool = |sign, hint, action| small_tool(sign, hint, Msg::Queue(action), false, c);
    row![
        steers.then(|| tool("push", "Çalışan yanıta ilet", Action::Into(id))),
        up.then(|| tool("rise", "Öne al", Action::Earlier(id))),
        down.then(|| tool("down", "Sona al", Action::Later(id))),
        tool("rename", "Düzenle", Action::Edit(id)),
        tool("close", "Sıradan çıkar", Action::Remove(id)),
    ]
    .spacing(4)
    .align_y(Center)
    .into()
}
/// Something that stands on the top edge of the message box.
pub(crate) fn drawer<'a>(body: impl Into<El<'a>>, c: Ink) -> El<'a> {
    let card = container(body).width(Fill).padding([2, 6]).style(move |_| {
        let mut style = surface(c.sunken, c.edge, 0.);
        style.border = Border {
            color: c.edge,
            width: 1.,
            radius: Radius::default().top(12),
        };
        style
    });
    container(card)
        .width(Fill)
        .padding(Padding::ZERO.horizontal(INSET))
        .into()
}

impl App {
    pub(super) fn queue_drawer(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let f = &t.followups;
        let rows = f.queue.rows();
        let sent = f.sent().map(|text| {
            let sign = container(glyph("push", c.muted, 14.)).width(14);
            let line = row![sign, line(text, c), on_way(c)].spacing(8);
            line.align_y(Center)
                .height(ROW)
                .padding(Padding::ZERO.left(8))
        });
        if rows.is_empty() {
            return sent.map(|line| drawer(line, c));
        }
        let remote = t.ssh.is_some();
        let steers = t.steers();
        let count = if rows.len() == 1 {
            "Sırada 1 mesaj".to_owned()
        } else {
            format!("Sırada {} mesaj", rows.len())
        };
        // The editor below says itself that the queue waits.
        let edited = f.editing.is_some();
        let state = if edited {
            ""
        } else if f.pending.is_some() {
            "Uzak sıra kaydediliyor…"
        } else if f.queue.paused {
            "Duraklatıldı"
        } else if remote {
            "Uzak bilgisayarda saklanır"
        } else {
            ""
        };
        // A request needs the room more, unless the window is a tall one.
        let folded = self.height < 800. && !t.pending.is_empty();
        let open = f.show && !folded;
        let still = folded || edited;
        let title = row![
            (!still).then(|| glyph(if open { "down" } else { "next" }, c.muted, 13.)),
            text(count)
                .size(13)
                .font(weight(Weight::Medium))
                .color(c.fg),
            small(state, if f.queue.paused { c.gold } else { c.muted }),
        ]
        .spacing(7)
        .align_y(Center)
        .height(Fill);
        let show = Msg::Queue(Action::Show);
        let toggle = button(title)
            .padding([0, 6])
            .height(HEAD - 4.)
            .width(Fill)
            .style(|t, s| control(t, s, false))
            .on_press_maybe((!still).then(|| show.clone()));
        let toggle = match still {
            true => toggle.into(),
            false => focusable(toggle.into(), show),
        };
        let pause = (!edited).then(|| {
            let words = if f.queue.paused {
                "Sürdür"
            } else {
                "Duraklat"
            };
            small_press(words, Msg::Queue(Action::Toggle), c)
        });
        let head = row![toggle, pause].spacing(2).align_y(Center).height(HEAD);
        let mut body = column![sent, head];
        if let Some((_, draft)) = &f.editing {
            body = body.push(self.queue_editor(draft, c))
        } else if open {
            // Three and a half rows say that there is more.
            let most = if self.height < 625. { 2.5 } else { 3.5 };
            let more = rows.len() as f32 > most;
            let lane = if more { SCROLL_LANE } else { 0. };
            let mut list = Column::new();
            for (i, entry) in rows.iter().enumerate() {
                let end = match f.goes(entry.id) {
                    true => on_way(c),
                    false => tools(
                        entry.id,
                        i > 0,
                        i + 1 < rows.len(),
                        steers && f.goes_in(entry),
                        c,
                    ),
                };
                let line = row![
                    container(small((i + 1).to_string(), c.muted)).width(14),
                    pictures::line(f.pictures(entry.id), c),
                    line(&entry.text, c),
                    end,
                ]
                .spacing(4)
                .align_y(Center)
                .height(ROW)
                .padding(Padding::ZERO.left(8).right(lane));
                list = list.push(line)
            }
            body = body.push(container(scroll(list).height(Shrink)).max_height(most * ROW))
        }
        Some(drawer(body, c))
    }
    fn queue_editor<'a>(&self, draft: &'a text_editor::Content, c: Ink) -> El<'a> {
        let enter = self.prefs.enter;
        let editor = writing(draft, EDITOR, c)
            .key_binding(move |event| sends(event, enter, Msg::Queue(Action::Save)))
            .height(66)
            .on_action(|a| Msg::Queue(Action::Text(a)));
        let answers = row![
            press("Vazgeç", Look::Outline, Some(Msg::Queue(Action::Leave))),
            press("Kaydet", Look::Primary, Some(Msg::Queue(Action::Save)))
        ]
        .spacing(8);
        let note = small("Düzenlerken sıra bekler.", Color { a: 0.9, ..c.muted });
        let bar = row![container(note).width(Fill), answers].align_y(Center);
        column![editor, bar]
            .spacing(6)
            .padding(Padding::from([4, 4]).bottom(8))
            .into()
    }
}
