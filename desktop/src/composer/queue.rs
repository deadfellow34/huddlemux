//! Messages that wait for the end of the turn, on the top edge of the
//! message box they came from.
use super::waiting::Lanes;
use crate::lang::text;
use crate::{
    app::{App, Msg, Popup},
    fit::fit,
    follow::{Action, Attachment, State},
    kit::{Look, SCROLL_LANE, press, press_small, scroll, sends, tip, writing},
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
    widget::{Column, button, column, container, row, text_editor, tooltip},
};

/// The editor of a waiting message.
pub const EDITOR: &str = "queue-edit";
const HEAD: f32 = 32.;
const ROW: f32 = 34.;
/// How far the drawer stands in from the sides of the box.
const INSET: f32 = 14.;
pub(super) const FORCE: &str = "Durdur ve gönder";
pub(super) const FORCE_HINT: &str = "Çalışan yanıtı durdurur. Durunca mesajı yeni turda gönderir.";

/// A small button with a word, in a strip above the message box.
pub(crate) fn small_press<'a>(words: &'static str, msg: Msg) -> El<'a> {
    press_small(words, Look::Raised, Some(msg))
}
/// The one that leads on. A strip has one of them at most.
pub(crate) fn small_main<'a>(words: &'static str, msg: Msg) -> El<'a> {
    press_small(words, Look::Primary, Some(msg))
}
/// A message without its lines.
fn line<'a>(text: &str, c: Ink) -> El<'a> {
    // Only shape a row's worth of text, even for a large pasted log.
    let mut words = String::with_capacity(text.len().min(1024));
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            space = !words.is_empty();
            continue;
        }
        if words.len() >= 1024 {
            words.push('…');
            break;
        }
        if space {
            words.push(' ');
            space = false;
        }
        words.push(ch);
    }
    crate::fit::raw(words)
        .size(13.)
        .color(c.fg)
        .width(Fill)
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
        // One on its way into the answer stands in the chat, and only there. So does the one
        // that began it.
        let began = t.watched_first().filter(|_| t.busy);
        let waits = || {
            let rows = rows.iter().filter(|row| !f.goes(row.id));
            rows.filter(move |row| began != Some(row.id))
        };
        let many = waits().count();
        if many == 0 {
            return None;
        }
        let remote = t.ssh.is_some();
        let uncertain = t.ssh.as_ref().filter(|s| s.delivery.queue_uncertain());
        let steers = t.accepts_directions() && !f.staged;
        let count = if many == 1 {
            "Sırada 1 mesaj".to_owned()
        } else {
            format!("Sırada {many} mesaj")
        };
        // The editor below says itself that the queue waits.
        let edited = f.editing.is_some();
        let uploading = t.uploading_head();
        let state = if edited {
            ""
        } else if f.pending.is_some() {
            "Uzak sıra kaydediliyor…"
        } else if f.staged {
            "Duraklatıldı · bu cihazda"
        } else if rows.iter().any(|r| f.missing_files(r)) {
            "Eksik ekler var"
        } else if f.queue.paused {
            "Duraklatıldı"
        } else if remote && rows.iter().any(|row| !f.pictures(row.id).is_empty()) {
            "Metin uzakta, ekler bu cihazda"
        } else if remote {
            "Uzak bilgisayarda saklanır"
        } else {
            ""
        };
        // A request needs the room more, unless the window is a tall one.
        let folded = self.height < 800. && t.front().is_some();
        let open = f.show && !folded;
        let still = folded || edited;
        let title = row![
            (!still).then(|| glyph(if open { "down" } else { "next" }, c.muted, 13.)),
            text(count)
                .size(13)
                .font(weight(Weight::Semibold))
                .color(c.fg),
            (!state.is_empty()).then(|| fit(state)
                .size(12.)
                .width(Fill)
                .color(if f.queue.paused { c.gold } else { c.muted })),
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
        let pause = (uncertain.is_none()
            && !edited
            && !uploading
            && !(f.staged && (t.busy || f.pending.is_some())))
        .then(|| {
            if t.detached_queue() || !remote && t.carry.is_some() && f.queue.paused {
                return small_press(
                    "İlkini taslağa al",
                    Msg::Queue(Action::DraftHead(t.id, rows[0].id)),
                );
            }
            let words = if f.staged {
                "Uzağa kaydet"
            } else if f.queue.paused {
                "Sırayı sürdür"
            } else {
                return small_press("Sırayı duraklat", Msg::Queue(Action::Toggle));
            };
            small_main(words, Msg::Queue(Action::Toggle))
        });
        // Both local and remote delivery claim only the first row.
        let mut force = (uncertain.is_none()
            && open
            && self.offers_interrupt()
            && !f.missing_files(&rows[0])
            && State::ordinary(&rows[0].text)
            && (f.pictures(rows[0].id).is_empty() || self.no_pictures().is_none()))
        .then(|| {
            let msg = Msg::Queue(Action::Interrupt(t.id, t.turn, Some(rows[0].id)));
            let hint = "Çalışan yanıtı durdurur. Durunca sıradaki ilk mesajı yeni turda gönderir.";
            if self.chat_width() >= 560. {
                tip(small_press(FORCE, msg), hint, tooltip::Position::Top)
            } else {
                small_tool("bolt", hint, msg, false, c)
            }
        });
        let head = row![toggle, pause].spacing(2).align_y(Center).height(HEAD);
        let mut body = column![head];
        if let Some(s) = uncertain {
            let resolve = |retry| {
                Msg::Queue(Action::Resolve(
                    t.id,
                    rows[0].id,
                    s.queue_version.clone(),
                    retry,
                ))
            };
            body = body.push(
                row![
                    small_press(
                        "Geçmişi incele",
                        crate::ssh::message(crate::ssh::Ui::ReviewQueue(t.id))
                    ),
                    small_press("İşlendi", resolve(false)),
                    small_press("Tekrar gönder", resolve(true)),
                ]
                .spacing(3),
            );
        }
        if let Some(s) = &t.ssh
            && !s.queue_changes.is_empty()
        {
            body = body.push(small(s.queue_changes.clone(), c.gold));
        }
        if open || edited {
            body = body.push(crate::view::line(c));
        }
        if let Some((_, draft)) = &f.editing {
            body = body.push(self.queue_editor(draft, c))
        } else if open {
            // Keep the receipt and the controls of the last visible row readable.
            let most = if self.height < 500. {
                2.
            } else if self.height < 625. {
                3.
            } else {
                4.
            };
            let more = many as f32 > most;
            let lane = if more { SCROLL_LANE } else { 0. };
            let mut list = Column::new();
            let lanes = Lanes {
                steers: steers && waits().any(|row| f.wants_steer(row.id) || f.goes_in(row)),
                moves: many > 1,
                roomy: self.chat_width() >= 560.,
            };
            for (i, entry) in waits().enumerate() {
                let end = if i == 0 && uncertain.is_some() {
                    small("Teslim belirsiz", c.gold)
                } else if uploading {
                    iced::widget::space().into()
                } else if f.interrupt.is_some() {
                    let label = if i == 0 {
                        "Yanıt durunca gönderilecek"
                    } else {
                        ""
                    };
                    small(label, c.muted)
                } else {
                    let open = self.popup == Some(Popup::Waiting(entry.id));
                    lanes.tools(f, entry, open, c)
                };
                let line = row![
                    container(small((i + 1).to_string(), c.muted))
                        .center(20)
                        .style(move |_| surface(c.layer, Color::TRANSPARENT, 6.)),
                    f.missing_files(entry).then(|| {
                        let n = entry.expected_files.unwrap_or_default();
                        small(
                            format!(
                                "{n} {}",
                                crate::lang::pick("ek bekleniyor", "attachments expected")
                            ),
                            c.gold,
                        )
                    }),
                    pictures::line(f.pictures(entry.id), c),
                    line(&entry.text, c),
                    force.take(),
                    end,
                ]
                .spacing(8)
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
        let f = &self.current().followups;
        let saving = matches!(f.pending, Some(Action::Save));
        let reading = !f.reading.is_empty();
        let can_save = !reading && f.pending.is_none();
        let attached = pictures::edit_attachment_row(
            &f.edit_pictures,
            |i| Msg::Queue(Action::RemovePicture(i)),
            c,
        );
        let editor = writing(draft, EDITOR, c)
            .key_binding(
                move |event| match sends(event, enter, Msg::Queue(Action::Save)) {
                    Some(text_editor::Binding::Paste) => Some(text_editor::Binding::Custom(
                        Msg::Queue(Action::Attach(Attachment::Paste)),
                    )),
                    other => other,
                },
            )
            .height(if attached.is_some() { 54 } else { 66 })
            .on_action(|a| Msg::Queue(Action::Text(a)));
        let missing = f.edit_missing();
        let (save_label, save) = match (missing, &self.current().ssh) {
            (Some(id), Some(s)) if f.edit_pictures.is_empty() => (
                "Yalnız metni kaydet",
                Action::SaveText(self.current().id, id, s.queue_version.clone()),
            ),
            _ => ("Kaydet", Action::Save),
        };
        let answers = row![
            press(
                "Vazgeç",
                Look::Outline,
                (!saving).then_some(Msg::Queue(Action::Leave))
            ),
            press(
                save_label,
                Look::Primary,
                can_save.then_some(Msg::Queue(save))
            )
        ]
        .spacing(8);
        let status = if reading {
            "Dosyalar okunuyor…"
        } else if f.pending.is_some() {
            "Uzak sıra kaydediliyor…"
        } else if missing.is_some() && f.edit_pictures.is_empty() {
            "Eksik ekleri yeniden seç."
        } else {
            "Düzenlerken sıra bekler."
        };
        let note = small(status, Color { a: 0.9, ..c.muted });
        let images = self.no_pictures().is_none();
        let attach = (!saving && !reading && (images || self.reads_files())).then(|| {
            let pick = Msg::Queue(Action::Attach(Attachment::Pick));
            let title = if images {
                "Fotoğraf veya dosya ekle…"
            } else {
                "Dosya ekle…"
            };
            if self.chat_width() >= 530. {
                small_press(title, pick)
            } else {
                small_tool("plus", title, pick, false, c)
            }
        });
        let read_action = if let Some(&key) = f.reading.last() {
            Some(small_press(
                "Okumayı iptal et",
                Msg::Queue(Action::CancelRead(key)),
            ))
        } else {
            f.retry_read.as_ref().map(|source| {
                small_press("Yeniden dene", Msg::Queue(Action::Attach(source.clone())))
            })
        };
        let bar = row![attach, read_action, container(note).width(Fill), answers]
            .spacing(6)
            .align_y(Center);
        column![attached, editor, bar]
            .spacing(6)
            .padding(Padding::from([4, 4]).bottom(8))
            .into()
    }
}
