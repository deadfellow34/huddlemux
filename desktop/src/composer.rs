//! The message box: an editor with its controls, what stands on its top edge,
//! and one line of facts below it.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab},
    busy_line::{self, BLOCK_SPACING},
    fit::fit,
    follow::Action,
    kit::{Look, press},
    layer::{anchor, focusable},
    permit::Act,
    pictures,
    shortcuts::types,
    theme::{Ink, raised},
    view::{El, glyph},
};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, Shrink},
    Padding,
    keyboard::{Key, key::Named},
    widget::{button, column, container, row, space, text_editor},
};
pub(crate) mod cheaper;
mod chips;
pub(crate) mod commands;
mod foot;
pub(crate) mod habit;
pub(crate) mod later;
mod limits;
mod mention;
pub(crate) mod menu;
pub(crate) mod modes;
pub(crate) mod next;
mod picks;
pub(crate) mod queue;
mod recall;
pub(crate) mod tidy;
pub(crate) mod tint;
pub(crate) mod usual;
pub(crate) mod waiting;
pub(crate) use commands::{Line, spoken, taken};
pub(crate) use foot::{FOOT_H, TRACK, lasting, tone};
use habit::Stroke;
pub(crate) use later::Later;
pub use mention::{Listing, Mention};
pub use menu::{Choice, effort_name};
pub(crate) use menu::{Sign, under};
pub use modes::Rights;
pub use recall::Recall;
pub(crate) use usual::begin;

/// Corner of the box, room at its sides, width of a round button.
pub(crate) const CORNER: f32 = 18.;
const BESIDE: f32 = 10.;
const ROUND: f32 = 32.;
/// The most one message may hold.
pub const MOST: usize = 96 * 1024;
/// Below this chat width the controls keep only what is needed.
const NARROW: f32 = 480.;

pub(crate) fn placed<'a>(content: Option<El<'a>>) -> El<'a> {
    content.unwrap_or_else(|| space().into())
}
pub(crate) fn round<'a>(name: &str, solid: bool, msg: Option<Msg>, c: Ink) -> El<'a> {
    let off = msg.is_none();
    let ink = match (off, solid) {
        (true, _) => c.muted,
        (_, true) => c.bg,
        _ => c.fg,
    };
    let face = button(container(glyph(name, ink, 17.)).center(ROUND))
        .padding(0)
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (fill, edge) = match (off, solid) {
                (true, true) => (c.edge.scale_alpha(0.7), Color::TRANSPARENT),
                (_, true) => (
                    c.send.scale_alpha(if hot { 0.84 } else { 1. }),
                    Color::TRANSPARENT,
                ),
                _ if hot => (c.active, c.strong),
                _ => (Color::TRANSPARENT, c.strong),
            };
            button::Style {
                background: Some(fill.into()),
                border: Border::default().rounded(ROUND / 2.).width(1).color(edge),
                ..Default::default()
            }
        })
        .on_press_maybe(msg.clone());
    match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    }
}

/// How close a message comes to the most that one can hold, or how far it goes over that.
/// Whatever is part of it: this is the only place that says so.
fn limit_words(size: usize) -> Option<String> {
    let (size, most) = (size.div_ceil(1024), MOST / 1024);
    match size {
        n if n > most => Some(format!(
            "Mesaj çok uzun: {n} KB, en fazla {most} KB olabilir. Bir kısmını çıkar."
        )),
        n if n >= most * 9 / 10 => Some(format!("Mesaj sınırına yaklaştın: {n} / {most} KB")),
        _ => None,
    }
}

impl Tab {
    /// The text begins a command.
    pub(crate) fn slash(&self) -> bool {
        let first = self.draft.line(0);
        first.is_some_and(|l| l.text.starts_with('/') && !l.text.starts_with("//"))
    }
}
impl App {
    fn draft_size(&self) -> (usize, bool) {
        let draft = &self.current().draft;
        let mut size = draft.line_count().saturating_sub(1);
        let mut filled = false;
        for line in draft.lines() {
            size += line.text.len();
            filled |= !line.text.trim().is_empty();
        }
        let along = &self.current().along;
        let filled = filled || self.current().laden();
        (size + along.size(size), filled)
    }
    pub(crate) fn writes(&self) -> bool {
        let (size, filled) = self.draft_size();
        filled && size <= MOST && !self.current().along.reads()
    }
    pub fn composer(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let compact = self.height < 625.;
        let size = self.draft_size().0;
        let budget = limit_words(size).map(|words| crate::view::small(words, c.gold));
        let delayed = t.opening.delayed().then(|| {
            row![
                fit("Okuma bitince gönderilecek")
                    .size(13.)
                    .width(Fill)
                    .color(c.fg),
                queue::small_press("Vazgeç", pictures::Act::CancelSend(t.id).into()),
            ]
            .align_y(Center)
            .into()
        });
        let words = column![
            placed(delayed),
            placed(budget),
            placed(self.attached(c)),
            placed(self.beside_words(c)),
            self.writing(c)
        ];
        let body = column![words, self.controls(c)].spacing(if compact { 6 } else { 10 });
        let pad = Padding::from([8., BESIDE]).top(if compact { 10 } else { 14 });
        let box_ = container(body)
            .width(Fill)
            .padding(pad)
            .style(move |_| raised(c.layer, c.edge, CORNER, false));
        // iced keeps widget state by child position: every slot is always
        // there, so the editor (focus, IME) never moves to another index. An
        // idle slot is a Shrink space, laid out 0 px high: a Column drops a
        // child with a fixed 0 size, which would shift the box again.
        let line = self.busy_line().map(|line| {
            container(busy_line::view(
                line,
                t.chat.connection.provider(),
                self.lit(),
                c,
            ))
            .padding(Padding::ZERO.bottom(BLOCK_SPACING))
            .into()
        });
        let stacked = column![
            placed(self.branched(c)),
            placed(self.carried(c)),
            placed(self.due_line(c)),
            placed(self.held_line(c)),
            placed(self.cheaper_line(c)),
            placed(self.rounds_line(c)),
            placed(self.queue_drawer(c)),
            placed(self.tidy_card(c)),
            box_
        ];
        let above = if t.ssh.is_some() {
            let lines = column![self.ssh_status(c), self.chores_line(c)];
            Some(lines.spacing(BLOCK_SPACING).into())
        } else {
            t.there(c).or_else(|| self.chores_line(c))
        };
        let above = above.map(|line| {
            container(line)
                .padding(Padding::from([0, 14]).bottom(BLOCK_SPACING))
                .into()
        });
        column![
            placed(above),
            column![
                placed(line),
                anchor(stacked.into(), t.id, t.composer_bounds)
            ],
            self.foot(c)
        ]
        .into()
    }
    /// The quotes of an earlier chat that go with the first message.
    fn carried(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let carry = t.carry.as_ref()?;
        let words = match &t.continuation {
            Some(previous) => {
                let (from, to) = self.both_ends(previous, carry.to);
                format!(
                    "{} → {} · İlk mesaja {} alıntı eklenecek",
                    from, to, carry.count
                )
            }
            None => format!(
                "İlk mesaja önceki sohbetten {} alıntı eklenecek",
                carry.count
            ),
        };
        // Also what the user took out of the list.
        let missed = carry.missed + carry.messages().saturating_sub(carry.chosen());
        let missed = match (missed, carry.older) {
            (0, false) => None,
            (0, true) => Some("daha eski mesajlar dışarıda kalıyor".to_owned()),
            (n, false) => Some(format!("{} mesaj dışarıda kalıyor", n)),
            (n, true) => Some(format!("en az {} mesaj dışarıda kalıyor", n)),
        };
        // Goes below the words before one of the two is cut.
        let words = row![
            fit(words).size(13.).color(c.fg),
            missed.map(|missed| fit(missed).size(13.).color(c.muted))
        ];
        let words = words.width(Fill).spacing(8).wrap().vertical_spacing(2);
        let review = t.continuation.as_ref().map(|_| {
            let msg = Msg::Transfer(t.id, crate::transfer::Act::Review);
            press("İncele", Look::Outline, Some(msg))
        });
        let line = row![
            glyph("chat", c.muted, 14.),
            words,
            review,
            press("Alıntıları çıkar", Look::Outline, Some(Msg::RemoveContext))
        ]
        .spacing(8)
        .align_y(Center)
        .padding([4, 6]);
        Some(queue::drawer(line, c))
    }
    fn writing(&self, c: Ink) -> El<'_> {
        let t = self.current();
        // The arrows move through an open list, then through what was sent.
        let free = self.menu.is_none();
        let listed = free && self.picker().is_some();
        let (earlier, later) = (free && t.walks(true), free && t.walks(false));
        // Digits and Enter in an empty box answer the question above it.
        let asked = self.asked().filter(|_| t.draft.is_empty() && !listed);
        let go = asked.filter(|_| self.settled());
        let go = go.map(|(key, _)| Msg::Permit(key, Act::Go));
        // A list takes Enter for what is chosen in it, and an empty box has no lines.
        let enter = self.prefs.enter;
        let picks = go.is_some() || self.chosen().is_some() || listed && t.slash();
        let steps = asked.filter(|(_, q)| !q.options.is_empty());
        let steps = steps.map(|(key, q)| (key, q.many));
        let digits = asked.map_or(0, |(_, q)| (q.options.len() + 1).min(9));
        let digits: Vec<_> = (1..=digits)
            .filter_map(|n| Some((n.to_string(), self.digit(&n.to_string())?)))
            .collect();
        let walks = self.walks();
        let written = !t.draft.is_empty();
        let plans = t.plans();
        let hint = match asked {
            Some((_, q)) if q.secret => "Yanıtını yukarıdaki alana yaz…",
            Some((_, q)) if q.options.is_empty() => "Yanıtını yaz…",
            Some(_) => "Yukarıdan seç veya kendi yanıtını yaz…",
            None if self.only_read() => crate::ssh::READS,
            None if t.busy && self.prefs.direct && t.accepts_directions() => {
                "Yanıta iletmek için yaz…"
            }
            None if t.busy => "Sıraya eklemek için yaz…",
            None if t.proposed().is_some() => "Planda ne değişsin? Buraya yaz…",
            None if plans && t.rights.plan => "Neyin planlanacağını yaz…",
            // The files of another computer cannot be listed yet.
            None if t.ssh.is_some() => "Mesaj yaz, / ile komut ekle…",
            None => "Mesaj yaz, @ ile dosya veya sohbet, / ile komut ekle…",
        };
        let tone = c.provider(t.chat.connection.provider());
        let next = self.next_hint().filter(|_| asked.is_none());
        let offered = next.is_some();
        let hint = next.unwrap_or_else(|| crate::lang::say(hint).into());
        let editor = text_editor(&t.draft).id("composer").placeholder(hint);
        // Without an action it takes no text and shows no caret.
        let editor = match self.hidden_answer() {
            Some(_) => editor,
            None if t.makes() => editor,
            None => editor.on_action(Msg::Edit),
        };
        editor
            .key_binding(move |event| {
                use text_editor::Binding::Custom;
                let focused = matches!(event.status, text_editor::Status::Focused { .. });
                // In some layouts a digit needs Shift.
                let typed = event.text.as_ref().filter(|_| types(event.modifiers));
                let digit = typed.and_then(|typed| digits.iter().find(|(n, _)| typed == n));
                if let (true, Some((_, pick))) = (focused, digit) {
                    return Some(Custom(pick.clone()));
                }
                let shift = event.modifiers.shift();
                if focused && plans && shift && event.key == Key::Named(Named::Tab) {
                    return Some(Custom(modes::Act::Plan.into()));
                }
                let bare = event.modifiers.is_empty();
                if focused && offered && bare && event.key == Key::Named(Named::Tab) {
                    return Some(Custom(next::take()));
                }
                let walk = crate::walk::pressed(&event.key, event.modifiers, !written);
                if let Some(act) = walk.filter(|_| focused && walks && !listed) {
                    return Some(Custom(act.into()));
                }
                if focused && !shift {
                    if let Some((key, many)) = steps {
                        let act = match event.key {
                            Key::Named(Named::ArrowUp) => Some(Act::Step(false)),
                            Key::Named(Named::ArrowDown) => Some(Act::Step(true)),
                            Key::Named(Named::Space) if many => Some(Act::Mark),
                            _ => None,
                        };
                        if let Some(act) = act {
                            return Some(Custom(Msg::Permit(key, act)));
                        }
                    }
                    match event.key {
                        Key::Named(Named::ArrowUp) if listed => {
                            return Some(Custom(Msg::Navigate(false)));
                        }
                        Key::Named(Named::ArrowDown) if listed => {
                            return Some(Custom(Msg::Navigate(true)));
                        }
                        Key::Named(Named::ArrowUp) if earlier => {
                            return Some(Custom(Msg::Recall(true)));
                        }
                        Key::Named(Named::ArrowDown) if later => {
                            return Some(Custom(Msg::Recall(false)));
                        }
                        _ => {}
                    }
                }
                let raw = shift && event.modifiers.command() && !event.modifiers.alt();
                if focused && raw && matches!(event.key.as_ref(), Key::Character("v" | "V")) {
                    return Some(Custom(pictures::Act::Plain.into()));
                }
                let plain = picks && !shift && !event.modifiers.command();
                let stroke = habit::stroke(enter || plain, &event.key, event.modifiers);
                match stroke.filter(|_| focused) {
                    Some(Stroke::Send) => return Some(Custom(go.clone().unwrap_or(Msg::Send))),
                    Some(Stroke::Other) => return Some(Custom(Msg::Queue(Action::Now))),
                    None => {}
                }
                match text_editor::Binding::from_key_press(event) {
                    // It can also be a picture.
                    Some(text_editor::Binding::Paste) => Some(Custom(pictures::Act::Paste.into())),
                    other => other,
                }
            })
            .highlight_with::<tint::Tint>(tone, tint::format)
            .size(self.prefs.font as f32)
            .line_height(1.45)
            .height(Shrink)
            .min_height(26)
            .max_height((self.height / 3. - 74.).max(32.))
            .wrapping(text::Wrapping::WordOrGlyph)
            .padding([1, 6])
            .style(move |_, _| text_editor::Style {
                background: c.layer.into(),
                border: Border::default(),
                placeholder: c.muted,
                value: c.fg,
                selection: tone.scale_alpha(0.24),
            })
            .into()
    }
}

#[cfg(test)]
mod tests;
