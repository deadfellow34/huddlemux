//! Messages that wait for the end of the turn, on the top edge of the
//! message box they came from.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    fit::fit,
    follow::{Action, Attachment, State},
    kit::{Look, SCROLL_LANE, press, scroll, sends, tip, writing},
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
fn on_way<'a>(f: &State, c: Ink) -> El<'a> {
    let seconds = f.sent_at.map_or(0, |at| at.elapsed().as_secs());
    let status = if f.live_upload.as_ref().is_some_and(|u| u.uploading()) {
        "Görseller yükleniyor…".to_owned()
    } else if seconds < 2 {
        "Yanıta iletiliyor".to_owned()
    } else {
        format!("Kabul bekleniyor · {seconds} sn")
    };
    container(small(status, c.muted))
        .padding(Padding::ZERO.right(8))
        .into()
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
/// What can be done with a waiting message. `up`: others come before it. `down`: others come
/// after it. `steers`: the answer that runs takes it.
fn tools<'a>(id: u64, up: bool, down: bool, steers: bool, roomy: bool, c: Ink) -> El<'a> {
    let tool = |sign, hint, action| small_tool(sign, hint, Msg::Queue(action), false, c);
    row![
        steers.then(|| {
            let hint = "Çalışan yanıta ilet";
            let go = Msg::Queue(Action::Into(id));
            let tone = c.link();
            let label = roomy.then(|| {
                text("Bu tura ilet")
                    .size(12)
                    .font(weight(Weight::Medium))
                    .color(tone)
            });
            let face = button(
                row![glyph("push", tone, 14.), label]
                    .spacing(5)
                    .height(Fill)
                    .align_y(Center),
            )
            .height(26)
            .padding([0, if roomy { 8 } else { 6 }])
            .style(move |t, s| {
                let mut style = control(t, s, false);
                if s == button::Status::Active {
                    style.background = Some(tone.scale_alpha(0.08).into());
                }
                style.border = style.border.width(1).color(tone.scale_alpha(0.27));
                style
            })
            .on_press(go.clone());
            tip(focusable(face.into(), go), hint, tooltip::Position::Top)
        }),
        // Keep the steering, edit and remove targets aligned down a wide queue.
        (roomy && !up && down).then(|| iced::widget::space().width(crate::navigation::SMALL)),
        up.then(|| tool("rise", "Öne al", Action::Earlier(id))),
        down.then(|| tool("down", "Bir aşağı taşı", Action::Later(id))),
        down.then(|| tool("queue", "Sona al", Action::End(id))),
        (roomy && up && !down).then(|| iced::widget::space().width(crate::navigation::SMALL)),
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
            let line = row![sign, line(text, c), on_way(f, c)].spacing(8);
            line.align_y(Center)
                .height(ROW)
                .padding(Padding::ZERO.left(8))
        });
        if rows.is_empty() {
            return sent.map(|line| drawer(line, c));
        }
        let remote = t.ssh.is_some();
        let uncertain = t.ssh.as_ref().filter(|s| s.delivery.queue_uncertain());
        let steers = t.accepts_directions() && !f.staged;
        let count = if rows.len() == 1 {
            "Sırada 1 mesaj".to_owned()
        } else {
            format!("Sırada {} mesaj", rows.len())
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
        let folded = self.height < 800. && !t.pending.is_empty();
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
                    c,
                );
            }
            let words = if f.staged {
                "Uzağa kaydet"
            } else if f.queue.paused {
                "Sırayı sürdür"
            } else {
                "Sırayı duraklat"
            };
            small_press(words, Msg::Queue(Action::Toggle), c)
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
                tip(small_press(FORCE, msg, c), hint, tooltip::Position::Top)
            } else {
                small_tool("bolt", hint, msg, false, c)
            }
        });
        let head = row![toggle, pause].spacing(2).align_y(Center).height(HEAD);
        let mut body = column![sent, head];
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
                        crate::ssh::message(crate::ssh::Ui::ReviewQueue(t.id)),
                        c
                    ),
                    small_press("İşlendi", resolve(false), c),
                    small_press("Tekrar gönder", resolve(true), c),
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
            let more = rows.len() as f32 > most;
            let lane = if more { SCROLL_LANE } else { 0. };
            let mut list = Column::new();
            for (i, entry) in rows.iter().enumerate() {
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
                } else if f.goes(entry.id) {
                    on_way(f, c)
                } else if f.wants_steer(entry.id) {
                    row![
                        small("Bu tura iletilecek", c.muted),
                        small_tool(
                            "queue",
                            "Yanıt bitince gönder",
                            Msg::Queue(Action::Keep(entry.id)),
                            false,
                            c
                        ),
                        small_tool(
                            "close",
                            "Sıradan çıkar",
                            Msg::Queue(Action::Remove(entry.id)),
                            false,
                            c
                        ),
                    ]
                    .spacing(4)
                    .align_y(Center)
                    .into()
                } else {
                    tools(
                        entry.id,
                        i > 0,
                        i + 1 < rows.len(),
                        steers && f.goes_in(entry),
                        self.chat_width() >= 560.,
                        c,
                    )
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
                small_press(title, pick, c)
            } else {
                small_tool("plus", title, pick, false, c)
            }
        });
        let read_action = if let Some(&key) = f.reading.last() {
            Some(small_press(
                "Okumayı iptal et",
                Msg::Queue(Action::CancelRead(key)),
                c,
            ))
        } else {
            f.retry_read.as_ref().map(|source| {
                small_press(
                    "Yeniden dene",
                    Msg::Queue(Action::Attach(source.clone())),
                    c,
                )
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
