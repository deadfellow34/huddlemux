//! What goes with the words of a message without standing in the box: notes on
//! lines of a diff, long texts that were pasted, and earlier chats. They wait over the
//! box until the message is sent, and the assistant reads them behind the words.
mod finds;
mod paste;
mod pick;
mod remark;
#[cfg(feature = "visual-test")]
mod scenes;
pub(crate) mod talk;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    app::{App, Msg, Page, Tab, focus},
    composer::MOST,
    toast::Toast,
};
pub use finds::{Finds, Named};
use huddlemux_core::json::Value;
use iced::{
    Task,
    widget::text_editor::{Action, Content, Motion},
};
pub use paste::{Kept, Paste};
pub(crate) use pick::between;
pub use remark::Remark;
#[cfg(feature = "visual-test")]
pub(crate) use scenes::SCENES;
use std::{ops::Range, path::PathBuf};
pub use talk::Talk;
pub(crate) use view::Board;

/// The field of the note that is being written.
pub(crate) const FIELD: &str = "line-note";
/// As many notes as one message takes.
const REMARKS: usize = 50;
/// Stands in the message before the notes.
const HEAD: &str = "Farktaki satırlara notlarım:";

/// In the order in which they were written.
#[derive(Clone, Debug, Default, Hash, PartialEq)]
pub struct Along {
    remarks: Vec<Remark>,
    pastes: Vec<Paste>,
    talks: Vec<Talk>,
}
/// The note that is being written. Its words stand in the note as well, so they
/// are never only in a field that somebody leaves.
pub struct Noting {
    key: u64,
    words: Content,
    /// The words before. None for a new note.
    was: Option<String>,
    /// It is about lines for a question to an API. The key is the last of them.
    pub(crate) picks: bool,
    /// Escape was pressed in the field. The window hears of that key as well.
    left: bool,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Opens the field under some lines.
    New(Box<Remark>),
    /// The same for the lines that are selected, if there are any.
    Selected(Option<Box<Msg>>),
    Ask,
    /// Chooses lines for a question to an API, changes what is asked about the
    /// ones that end here, or lets go of them.
    Pick(Range<usize>),
    Asked(usize),
    Unpick(usize),
    Change(u64),
    Write(Action),
    /// The field closes, and its note stays or is as it was before.
    Done,
    Undo,
    /// Escape in the field, which `leave_note` answers.
    Leave,
    Drop(u64),
    /// Opens the window with all of them, or closes it.
    List(bool),
    Clear,
    /// Notes of a chat that were taken away are there again.
    Back(u64, Box<Along>),
    /// Back to the message that they go with.
    Go,
    /// The findings of a review with their lines, by the folder and its job.
    Finds(PathBuf, usize, Vec<Remark>),
    /// Takes a finding into the message, or passes it.
    Find(u64, bool),
    /// Shows this finding in the diff, or the first one.
    ToFind(Option<u64>),
    FindsOver,
    /// Something is done with a pasted text.
    Paste(u64, Kept),
    /// The same with an earlier chat.
    Talk(talk::Do),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Along(act)
    }
}

/// Words that are typed into the open field.
#[cfg(any(test, feature = "visual-test"))]
pub(crate) fn typed(words: &str) -> Msg {
    let words = iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(words.into()));
    Act::Write(Action::Edit(words)).into()
}

/// A note about one line, for the tests of those who keep it.
#[cfg(test)]
pub(crate) fn sample(words: &str) -> Along {
    let file = crate::diff::File::created("src/a.rs", "bir\niki");
    let mut along = Along::default();
    along.add(Remark {
        text: words.into(),
        ..Remark::new("src/a.rs", &file.page(), 1..2)
    });
    along
}

impl Along {
    pub fn is_empty(&self) -> bool {
        let laid = self.pastes.is_empty() && self.talks.is_empty();
        laid && self.written().next().is_none()
    }
    /// An earlier chat is still being read.
    pub fn reads(&self) -> bool {
        !self.talks.iter().all(Talk::read)
    }
    /// Leaves out what is part of a message with these words.
    pub(crate) fn went(&mut self, text: &str) {
        let gone = |remark: &Remark| !remark.is_blank() && text.contains(&remark.spoken());
        self.remarks.retain(|remark| !gone(remark));
        self.pastes.retain(|paste| !text.contains(&paste.spoken()));
        self.talks.retain(|talk| !talk.went(text))
    }
    /// All of the other is here as well, as it was.
    pub(crate) fn holds(&self, other: &Self) -> bool {
        other.written().all(|remark| self.remarks.contains(remark))
            && other.pastes.iter().all(|paste| self.pastes.contains(paste))
            && other.talks.iter().all(|talk| self.talks.contains(talk))
    }
    /// The notes that say something. A field may have been opened just now.
    pub fn written(&self) -> impl Iterator<Item = &Remark> {
        self.remarks.iter().filter(|remark| !remark.is_blank())
    }
    /// "3 satır notu"
    fn noted(&self) -> String {
        format!("{} satır notu", self.written().count())
    }
    /// The same with the pasted texts and the chats, for whoever says what there is.
    pub fn told(&self) -> String {
        let mut all = Vec::new();
        if self.written().next().is_some() {
            all.push(self.noted())
        }
        if !self.pastes.is_empty() {
            all.push(format!("{} yapıştırılan metin", self.pastes.len()))
        }
        if !self.talks.is_empty() {
            all.push(format!("{} eski sohbet", self.talks.len()))
        }
        let last = all.pop().unwrap_or_else(|| self.noted());
        match all.is_empty() {
            true => last,
            false => format!("{} ve {last}", all.join(", ")),
        }
    }
    /// The words of a message with everything that goes with them.
    pub fn spoken(&self, text: String) -> String {
        if self.is_empty() {
            return text;
        }
        let mut parts = vec![text.trim_end().to_owned()];
        parts.retain(|part| !part.is_empty());
        parts.extend(self.pastes.iter().map(Paste::spoken));
        parts.extend(self.notes());
        if parts.is_empty() {
            parts.push(talk::LOOK.into())
        }
        let cuts = self.cuts(text.trim_end().len());
        let read = self.talks.iter().zip(cuts).filter(|(talk, _)| talk.read());
        parts.extend(read.map(|(talk, cut)| talk.spoken(cut)));
        parts.join("\n\n")
    }
    /// So many quotes each chat gives up at its start beside so many bytes of words. The
    /// longest gives way first, and the last quote of each stays.
    fn cuts(&self, words: usize) -> Vec<usize> {
        let size = |i: usize, cut| self.talks[i].size(cut) + 2;
        let mut cuts = vec![0; self.talks.len()];
        let room = MOST.saturating_sub(words + self.fixed() + talk::LOOK.len());
        while cuts
            .iter()
            .enumerate()
            .map(|(i, &cut)| size(i, cut))
            .sum::<usize>()
            > room
        {
            let more = |i: &usize| cuts[*i] + 1 < self.talks[*i].count();
            let long = (0..cuts.len())
                .filter(more)
                .max_by_key(|&i| size(i, cuts[i]));
            let Some(long) = long else {
                break;
            };
            cuts[long] += 1
        }
        cuts
    }
    /// The notes with their heading.
    fn notes(&self) -> Vec<String> {
        let notes = self.written().map(Remark::spoken);
        let mut all: Vec<_> = std::iter::once(HEAD.to_owned()).chain(notes).collect();
        all.truncate(if all.len() > 1 { all.len() } else { 0 });
        all
    }
    /// How much longer a message of so many bytes is with them. This is asked with every
    /// frame, so the pasted texts know it.
    pub fn size(&self, words: usize) -> usize {
        let cuts = self.cuts(words).into_iter();
        let talks = self.talks.iter().zip(cuts);
        self.fixed() + talks.map(|(talk, cut)| talk.size(cut) + 2).sum::<usize>()
    }
    /// Break up the same budget used for sending. Only text already in memory
    /// is counted. In particular, old chats contribute only their retained lines.
    pub(crate) fn text_sizes(&self, words: usize) -> Vec<(String, usize)> {
        let mut parts = Vec::new();
        for (i, paste) in self.pastes.iter().enumerate() {
            let label = crate::lang::pick("Yapıştırılan metin", "Pasted text");
            parts.push((format!("{label} {}", i + 1), paste.size() + 2));
        }
        for (i, note) in self.written().enumerate() {
            let header = if i == 0 { HEAD.len() + 2 } else { 0 };
            let path = note.path.rsplit(['/', '\\']).next().unwrap_or_default();
            parts.push((
                format!(
                    "{} · {}",
                    path.chars().take(28).collect::<String>(),
                    note.line()
                ),
                note.spoken().len() + 2 + header,
            ));
        }
        for (i, (talk, cut)) in self.talks.iter().zip(self.cuts(words)).enumerate() {
            let label = crate::lang::pick("Sohbet", "Chat");
            parts.push((format!("{label} {}", i + 1), talk.size(cut) + 2));
        }
        parts
    }

    /// The order here matches text_sizes, including its omission of blank notes.
    pub(crate) fn remove_text_part(&mut self, index: usize) -> bool {
        if index < self.pastes.len() {
            self.pastes.remove(index);
            return true;
        }
        let index = index - self.pastes.len();
        let key = self.written().nth(index).map(|note| note.key);
        if let Some(key) = key {
            self.drop(key);
            return true;
        }
        let index = index - self.written().count();
        if index < self.talks.len() {
            self.talks.remove(index);
            return true;
        }
        false
    }

    /// The same without the chats, which give way to all others.
    fn fixed(&self) -> usize {
        let pastes = self.pastes.iter().map(Paste::size);
        let notes = self.notes().into_iter().map(|note| note.len());
        pastes.chain(notes).map(|size| size + 2).sum()
    }
    /// What fits into this much room. A chat goes first, and the notes stay longest.
    pub fn within(mut self, room: usize) -> Self {
        let words = MOST.saturating_sub(room);
        while self.size(words) > room && !self.talks.is_empty() {
            self.talks.pop();
        }
        while self.fixed() > room && !self.pastes.is_empty() {
            self.pastes.pop();
        }
        if self.fixed() > room {
            Self::default()
        } else {
            self
        }
    }
    /// Both of them, `self` first and nothing twice.
    pub fn join(mut self, other: Self) -> Self {
        let new = |remark: &Remark| Remark {
            key: 0,
            ..remark.clone()
        };
        let known: Vec<_> = self.remarks.iter().map(new).collect();
        for remark in other.remarks {
            if !known.contains(&new(&remark)) {
                self.add(remark);
            }
        }
        for paste in other.pastes {
            if !self.pastes.iter().any(|known| known.same(&paste)) {
                self.lay(paste)
            }
        }
        self.take_in(other.talks);
        self
    }
    pub(crate) fn take_in(&mut self, talks: Vec<Talk>) {
        for mut talk in talks {
            if !self.talks.iter().any(|known| known.same(&talk)) {
                talk.key = self.next();
                self.talks.push(talk)
            }
        }
    }
    fn next(&self) -> u64 {
        let remarks = self.remarks.iter().map(|remark| remark.key);
        let pastes = self.pastes.iter().map(|paste| paste.key);
        let talks = self.talks.iter().map(|talk| talk.key);
        remarks.chain(pastes).chain(talks).max().unwrap_or(0) + 1
    }
    /// Lays a pasted text beside the words.
    pub(crate) fn lay(&mut self, mut paste: Paste) {
        paste.key = self.next();
        self.pastes.push(paste)
    }
    fn take(&mut self, key: u64) -> Option<Paste> {
        let at = self.pastes.iter().position(|paste| paste.key == key)?;
        Some(self.pastes.remove(at))
    }
    fn add(&mut self, remark: Remark) -> u64 {
        let key = self.next();
        self.remarks.push(Remark { key, ..remark });
        key
    }
    fn find(&mut self, key: u64) -> Option<&mut Remark> {
        self.remarks.iter_mut().find(|remark| remark.key == key)
    }
    fn drop(&mut self, key: u64) {
        self.remarks.retain(|remark| remark.key != key)
    }
    pub fn encode(&self) -> String {
        let remarks: Vec<_> = self.written().map(Remark::encode).collect();
        let pastes: Vec<_> = self.pastes.iter().map(Paste::encode).collect();
        let read = self.talks.iter().filter(|talk| talk.read());
        let talks: Vec<_> = read.map(Talk::encode).collect();
        let (remarks, pastes) = (remarks.join(","), pastes.join(","));
        let talks = talks.join(",");
        format!(r#"{{"remarks":[{remarks}],"pastes":[{pastes}],"talks":[{talks}]}}"#)
    }
    /// What a file has of them. An older one has none.
    pub fn decode(v: &Value<'_>) -> Self {
        let remarks = v["remarks"].items().iter().take(REMARKS);
        let pastes = v["pastes"].items().iter().take(paste::COUNT);
        let talks = v["talks"].items().iter().take(talk::COUNT);
        Self::of(
            remarks.filter_map(Remark::decode),
            pastes.filter_map(Paste::decode),
            talks.filter_map(Talk::decode),
        )
    }
    /// The way a file gives them back, so that they can be found in it again.
    pub fn settled(&self) -> Self {
        let read = self.talks.iter().filter(|talk| talk.read());
        Self::of(
            self.written().cloned(),
            self.pastes.iter().cloned(),
            read.cloned(),
        )
    }
    fn of(
        remarks: impl Iterator<Item = Remark>,
        pastes: impl Iterator<Item = Paste>,
        talks: impl Iterator<Item = Talk>,
    ) -> Self {
        let mut along = Self::default();
        for remark in remarks {
            along.add(remark);
        }
        pastes.for_each(|paste| along.lay(paste));
        along.take_in(talks.collect());
        along
    }
}

impl Tab {
    /// Something goes with the words that stand in the box.
    pub(crate) fn laden(&self) -> bool {
        !self.pictures.is_empty() || !self.along.is_empty()
    }
    /// It was sent, or it goes on somewhere else.
    pub(crate) fn unload(&mut self) -> (Vec<crate::pictures::Shot>, Along) {
        (self.noting, self.pasted) = (None, None);
        let pictures = std::mem::take(&mut self.pictures);
        (pictures, std::mem::take(&mut self.along))
    }
    /// This message is on its way, and with it whatever is part of it. What came after
    /// it stays for the next one.
    pub(crate) fn went(&mut self, text: &str) {
        let along = &mut self.along;
        along.went(text);
        let open = |noting: &Noting| along.remarks.iter().any(|r| r.key == noting.key);
        self.noting = self.noting.take().filter(open);
        let pastes = along.pastes.iter().map(|paste| paste.key);
        let keys: Vec<_> = pastes
            .chain(along.talks.iter().map(|talk| talk.key))
            .collect();
        self.pasted = self.pasted.take().filter(|key| keys.contains(key))
    }
    /// The field closes. A note without words was only a look at it.
    fn close_note(&mut self) {
        self.noting = None;
        self.along.remarks.retain(|remark| !remark.is_blank())
    }
    fn open(&mut self, key: u64, new: bool) {
        self.settle_but(key);
        let Some(remark) = self.along.find(key) else {
            return;
        };
        let mut words = Content::with_text(&remark.text);
        words.perform(Action::Move(Motion::DocumentEnd));
        let was = (!new).then(|| remark.text.clone());
        self.noting = Some(Noting {
            key,
            words,
            was,
            picks: false,
            left: false,
        })
    }
    fn settle_but(&mut self, key: u64) {
        self.noting = None;
        self.along
            .remarks
            .retain(|remark| remark.key == key || !remark.is_blank())
    }
}
impl App {
    pub(crate) fn along_act(&mut self, act: Act) -> Task<Msg> {
        let t = self.tab();
        match act {
            Act::New(remark) if remark.is_void() => {}
            Act::New(remark) => return self.begin_note(*remark),
            Act::Ask => return view::selected(),
            Act::Selected(Some(msg)) => return self.update(*msg),
            Act::Selected(None) => {
                return self.toast(Toast::new(
                    "Önce Git sayfasında veya bir yanıtın değişikliklerinde satır seç.",
                ));
            }
            Act::Pick(lines) => {
                if t.take_lines(lines) {
                    return crate::layer::take(FIELD);
                }
                let words = "Bu satırlar gizli olabilir, seçilemez.";
                return self.toast(Toast::error(words));
            }
            Act::Asked(i) => {
                t.ask_line(i, false);
                return crate::layer::take(FIELD);
            }
            Act::Unpick(i) => t.unpick(i),
            Act::Change(key) => {
                t.open(key, false);
                return crate::layer::take(FIELD);
            }
            Act::Write(action) => {
                if let Some(noting) = &mut t.noting {
                    noting.words.perform(action);
                    let (key, text) = (noting.key, noting.words.text());
                    if noting.picks {
                        t.note_line(key as usize, &text)
                    } else if let Some(remark) = t.along.find(key) {
                        remark.text = text
                    }
                }
            }
            Act::Done => t.close_note(),
            Act::Leave => {
                if let Some(noting) = &mut t.noting {
                    noting.left = true
                }
            }
            Act::Undo => {
                if let Some(Noting {
                    key, was, picks, ..
                }) = t.noting.take()
                {
                    if picks {
                        match was {
                            Some(was) => t.note_line(key as usize, &was),
                            None => t.unpick(key as usize),
                        }
                        return Task::none();
                    }
                    let Some(remark) = t.along.find(key) else {
                        return Task::none();
                    };
                    if let Some(was) = was {
                        remark.text = was;
                        return Task::none();
                    }
                    let old = remark.clone();
                    t.along.drop(key);
                    if !old.is_blank() {
                        let old = Along {
                            remarks: vec![old],
                            ..Along::default()
                        };
                        return self.taken_away(old);
                    }
                }
            }
            Act::Drop(key) => {
                t.noting.take_if(|noting| noting.key == key);
                let old = t.along.find(key).cloned();
                t.along.drop(key);
                // An empty window would only be in the way.
                t.listing &= t.along.written().next().is_some();
                if let Some(old) = old {
                    return self.taken_away(Along {
                        remarks: vec![old],
                        ..Along::default()
                    });
                }
            }
            Act::List(open) => {
                t.close_note();
                t.listing = open && t.along.written().next().is_some();
                if !t.listing {
                    return focus();
                }
            }
            Act::Clear => {
                let old = Along {
                    remarks: std::mem::take(&mut t.along.remarks),
                    ..Along::default()
                };
                (t.noting, t.listing) = (None, false);
                return Task::batch([self.taken_away(old), focus()]);
            }
            Act::Back(tab, old) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                    // What is there keeps its key: a field or a window may show it.
                    t.along = std::mem::take(&mut t.along).join(*old)
                }
            }
            Act::Paste(key, act) => return self.paste_act(key, act),
            Act::Talk(act) => return self.talk_act(act),
            Act::Finds(dir, job, all) => self.finds_came(&dir, job, all),
            Act::Find(key, takes) => return self.find_done(key, takes),
            Act::ToFind(key) => return self.show_find(key),
            Act::FindsOver => self.finds_over(),
            Act::Go => {
                t.close_note();
                t.lines = None;
                return self.activate();
            }
        }
        Task::none()
    }
    /// Says that notes are gone, and offers them once more.
    fn taken_away(&mut self, old: Along) -> Task<Msg> {
        let words = format!("{} silindi.", old.told());
        let back = Act::Back(self.current().id, Box::new(old)).into();
        self.toast(Toast::new(words).action("Geri al", back))
    }
    fn begin_note(&mut self, remark: Remark) -> Task<Msg> {
        let t = self.tab();
        let mut known = t.along.remarks.iter();
        // A second press on the same lines goes on with their note.
        if let Some(key) = known.find(|old| old.about_same(&remark)).map(|old| old.key) {
            let own = |noting: &Noting| noting.key == key && !noting.picks;
            let same = t.noting.as_ref().is_some_and(own);
            if !same {
                let new = t.along.find(key).is_some_and(|remark| remark.is_blank());
                t.open(key, new)
            }
            return crate::layer::take(FIELD);
        }
        t.close_note();
        if t.along.remarks.len() >= REMARKS {
            return self.toast(Toast::error("Bir mesaja en fazla 50 satır notu sığar."));
        }
        let key = t.along.add(remark);
        t.open(key, true);
        crate::layer::take(FIELD)
    }
    /// Escape closes one thing: the field, or the window when none is open. Whoever
    /// pressed it in the field gives up what stands there. From elsewhere it stays.
    pub(crate) fn leave_note(&mut self) -> Option<Task<Msg>> {
        let shown = self.notable();
        let t = self.tab();
        if t.pasted.take().is_some() {
            return Some(focus());
        }
        if let Some(noting) = t.noting.as_ref().filter(|_| shown || t.listing) {
            if noting.left {
                return Some(self.along_act(Act::Undo));
            }
            t.close_note();
            return Some(Task::none());
        }
        std::mem::take(&mut t.listing).then(focus)
    }
    /// The page shows lines that somebody can write a note on.
    pub(crate) fn notable(&self) -> bool {
        let beside = self.page == Page::Chat && self.panel_shows(crate::panel::Tab::Changes);
        self.page == Page::Git || beside || self.current().lines.is_some()
    }
}
