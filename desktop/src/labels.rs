//! Folders for chats, and labels in a colour. Both are Ortak's own notes; the logs of the
//! assistants stay where they are.
use crate::lang::text;
use crate::{
    app::{App, Msg, focus},
    dialog::Dialog,
    kit::{Look, field, press},
    layer::focusable,
    notes::TINTS,
    sidebar::act::Which,
    theme::{Ink, control, surface},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color, Task,
    widget::{Row, button, column, container, operation, row, space},
};

#[cfg(test)]
mod tests;

pub(crate) const TITLE: &str = "Klasör ve etiket…";
const FIELD: &str = "chat-folder";
/// Folders that are offered at a press.
const OFFERED: usize = 12;
const NAMES: [&str; TINTS as usize] = ["Kırmızı", "Turuncu", "Sarı", "Yeşil", "Mavi", "Mor"];

/// What is chosen for a chat until it is kept.
pub struct Labels {
    key: String,
    folder: String,
    tint: u8,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open(Which),
    /// By the name it has in the notes.
    Key(String),
    Folder(String),
    Tint(u8),
    Keep,
    Leave,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Labels(act)
    }
}
/// The colour of a label, to be seen on light and on dark.
pub(crate) fn tone(tint: u8) -> Option<Color> {
    Some(match tint {
        1 => Color::from_rgb8(0xE0, 0x4F, 0x4F),
        2 => Color::from_rgb8(0xE0, 0x82, 0x2F),
        3 => Color::from_rgb8(0xC9, 0x9A, 0x16),
        4 => Color::from_rgb8(0x2F, 0x9E, 0x5B),
        5 => Color::from_rgb8(0x3F, 0x82, 0xE0),
        6 => Color::from_rgb8(0x95, 0x62, 0xDB),
        _ => return None,
    })
}
/// What a search finds a label by.
pub(crate) fn name(tint: u8) -> &'static str {
    let at = usize::from(tint).checked_sub(1);
    at.and_then(|i| NAMES.get(i)).copied().unwrap_or("")
}

impl App {
    pub(crate) fn chat_folder(&self, key: &str) -> Option<&str> {
        self.notes.folder(key).or_else(|| self.remote_folder(key))
    }
    pub(crate) fn chat_tint(&self, key: &str) -> u8 {
        match self.notes.tint(key) {
            0 => self.remote_tint(key),
            tint => tint,
        }
    }

    /// Where the label of a chat is kept, wherever the chat is.
    pub(crate) fn label_key(&self, which: Which) -> Option<String> {
        let tab = which
            .tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id));
        self.key_of(which).or_else(|| self.far_key(tab?))
    }
    pub(crate) fn labels_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(which) => {
                self.close_popup();
                return match self.label_key(which) {
                    Some(key) => self.labels_act(Act::Key(key)),
                    None => focus(),
                };
            }
            Act::Key(key) => {
                self.close_popup();
                let folder = self.chat_folder(&key).unwrap_or_default().into();
                let tint = self.chat_tint(&key);
                self.labels = Some(Labels { folder, tint, key });
                return operation::focus(FIELD);
            }
            Act::Folder(name) => {
                if let Some(l) = &mut self.labels {
                    l.folder = name
                }
            }
            Act::Tint(tint) => {
                if let Some(l) = &mut self.labels {
                    l.tint = tint
                }
            }
            Act::Keep => {
                let Some(l) = self.labels.take() else {
                    return Task::none();
                };
                self.notes.file(&l.key, &l.folder, l.tint);
                let there = self.label_there(&l.key, l.tint, &l.folder);
                self.arrange();
                return Task::batch([focus(), self.save_notes(), there]);
            }
            Act::Leave => {
                self.labels = None;
                return focus();
            }
        }
        Task::none()
    }
    pub(crate) fn labels_form(&self, c: Ink) -> Option<El<'_>> {
        let l = self.labels.as_ref()?;
        let name = field("Klasör adı, boş bırakırsan klasörde durmaz", &l.folder)
            .id(FIELD)
            .on_input(|s| Act::Folder(s).into())
            .on_submit(Act::Keep.into());
        let known = self.notes.folders();
        let known = known.into_iter().take(OFFERED).map(|name| {
            let msg = Msg::from(Act::Folder(name.to_owned()));
            let chosen = l.folder == name;
            let face = button(small(name, c.fg))
                .padding([4, 10])
                .style(move |t, s| control(t, s, chosen))
                .on_press(msg.clone());
            focusable(face.into(), msg)
        });
        let known = Row::with_children(known).spacing(6).wrap();
        let tints = (0..=TINTS).map(|tint| {
            let msg = Msg::from(Act::Tint(tint));
            let dot = tone(tint).map(|tone| {
                let dot = space().width(12).height(12);
                container(dot).style(move |_| surface(tone, Color::TRANSPARENT, 6.))
            });
            let words = if tint == 0 { "Yok" } else { self::name(tint) };
            let words = row![dot, small(words, c.fg)].spacing(6).align_y(Center);
            let chosen = l.tint == tint;
            let face = button(words)
                .padding([5, 10])
                .style(move |t, s| control(t, s, chosen))
                .on_press(msg.clone());
            focusable(face.into(), msg)
        });
        let tints = Row::with_children(tints).spacing(4).wrap();
        let dialog = Dialog {
            sign: glyph("folder", c.fg, 18.),
            title: "Klasör ve etiket".into(),
            body: column![
                text("Klasör").size(13.5).color(c.fg),
                name,
                known.vertical_spacing(6),
                text("Etiket").size(13.5).color(c.fg),
                tints.vertical_spacing(6),
                small(
                    "Yalnızca Huddlemux’un listesini düzenler, dosyaların yerini değiştirmez.",
                    c.muted
                )
            ],
            bar: row![
                press("Vazgeç", Look::Outline, Some(Act::Leave.into())),
                press("Kaydet", Look::Primary, Some(Act::Keep.into()))
            ],
            width: 480.,
            leave: Act::Leave.into(),
        };
        Some(self.dialog(dialog, c))
    }
}
