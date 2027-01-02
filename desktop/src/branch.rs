//! A new chat that begins with a part of this one: an earlier message is written anew, or
//! the talk goes another way from there. The old chat stays as it is. The assistant copies
//! its own session up to that point. Where it cannot, quotes go along (transfer.rs).
use crate::{
    app::{App, Doc, Msg, Tab, blocking},
    composer::queue::{drawer, small_press},
    fit::fit,
    kit::{Look, press},
    pictures::Shot,
    reader::space_of,
    theme::Ink,
    toast::Toast,
    view::{El, glyph},
};
use huddlemux_core::{
    archive::story::{Entry, Part},
    chat::{Chat, Message},
    fork::{self, Fork},
    handoff::Transfer,
    model::Provider,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{
        Column, row,
        text_editor::{Action, Motion},
    },
};
use std::path::PathBuf;

pub(crate) const EDIT: &str = "Düzenle ve yeniden gönder";
pub(crate) const HERE: &str = "Buradan yeni sohbet";
pub(crate) const QUOTES: &str = "Alıntılarla sürdür";
const FRESH: &str = "Yeni sohbet";
const KNOWS: &str = "Asistan buraya kadarki konuşmayı biliyor. Eski sohbet olduğu gibi kalır.";
const STAYS: &str = "Dosyalar şu anki halinde, sonraki değişiklikler geri alınmadı.";
const LOST: &str = "Mesajındaki görseller bu bilgisayarda bulunamadı. Gerekiyorsa yeniden ekle.";

#[derive(Clone, Debug)]
pub enum Act {
    /// At this message of the user. True: the message itself is written anew.
    From(usize, bool),
    /// The same at the last one.
    Last(bool),
    /// Whether the assistant can copy its session up to there.
    Checked(Point, bool),
    /// Quotes go along instead with this message, which could not go out in a copy.
    Quotes(u64),
    /// Shows what the old chat changed after the point.
    Changes,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Branch(act)
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Act {
    /// The assistant said that it can write this message of the open chat anew.
    pub(crate) fn sure(app: &App, i: usize) -> Msg {
        let t = app.current();
        let point = Point {
            tab: t.id,
            key: t.docs[i].key,
            anew: true,
        };
        Self::Checked(point, true).into()
    }
}
/// A message of a chat, wherever it stands by now.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    tab: u64,
    key: u64,
    anew: bool,
}
/// Whether the assistant can copy its session up to a point.
pub(crate) enum Can {
    Known(bool),
    /// Finds it out and waits for it, so this is nothing for the thread of the window.
    Asks(Box<dyn FnOnce() -> bool + Send>),
}
/// Where a new chat begins in the old one.
pub(crate) struct Start {
    /// So many messages come before it.
    pub count: usize,
    anew: bool,
    /// The message that is written anew.
    text: String,
    pictures: Vec<Shot>,
    /// Its pictures are not here any more.
    bare: bool,
    /// The new chat takes the place of the open one, where nothing else is left.
    pub instead: bool,
}
impl Start {
    pub(crate) fn attachments(&self) -> usize {
        self.pictures.len()
    }
    /// Bytes that wait in the message box.
    pub fn written(&self) -> usize {
        self.text.len()
    }
}
/// What a chat that began that way says until its first message is sent.
#[derive(Clone, Copy)]
pub(crate) struct Origin {
    tab: u64,
    /// Configuration requests may run before the first actual message.
    pub(crate) sent: bool,
    /// This draft edits the original question.
    anew: bool,
    /// A turn of the old chat after the point that has changed files.
    changed: Option<u64>,
}

impl Doc {
    /// The same message for another chat, without the steps on the way to it.
    fn again(&self, chat: &Tab) -> Option<Self> {
        let text = self.handed().into_owned();
        if text.trim().is_empty() && self.pictures.is_empty() {
            return None;
        }
        let mut doc = Self::from_message(Message {
            user: self.user,
            text,
            at: self.at,
            pictures: self.unseen,
            mark: None,
        });
        doc.mark = chat.found(self);
        doc.hold(self.pictures.clone());
        Some(doc)
    }
    /// The answer goes to here, as its log says. A step alone is no place for a cut.
    pub(crate) fn reaches(&mut self, entry: &Entry) {
        if let (Part::Text(_), Some(at)) = (&entry.part, &entry.mark) {
            self.mark = Some(Fork {
                id: String::new(),
                at: Some(at.clone()),
            })
        }
    }
    fn turn_of(&self) -> Option<&str> {
        self.mark.as_ref()?.at.as_deref()
    }
}
impl Tab {
    /// The messages of the running turn can be cut here from now on. `None`: Claude Code
    /// has summarised the chat, and nothing before can be reached.
    pub(crate) fn marked(&mut self, mark: Option<Fork>) {
        let Some(mark) = mark else {
            self.docs.iter_mut().for_each(|d| d.mark = None);
            return;
        };
        let codex = self.chat.connection.provider() == Provider::Codex;
        if let Some(i) = self.response.filter(|_| self.open_attempt().is_some()) {
            // A turn of Codex begins with the question.
            let first = if codex { i.saturating_sub(1) } else { i };
            for d in &mut self.docs[first..=i] {
                d.mark = Some(mark.clone())
            }
        }
    }
    /// Where a message ends. One from the log of this chat does not name the session.
    fn found(&self, d: &Doc) -> Option<Fork> {
        let mark = d.mark.as_ref()?;
        let id = match mark.id.as_str() {
            "" => self.chat.id.as_deref()?,
            id => id,
        };
        Fork::new(id, mark.at.as_deref())
    }
    /// The first messages for another chat.
    fn repeated(&self, count: usize) -> Vec<Doc> {
        let docs = self.docs[..count].iter();
        let docs = docs.filter_map(|d| Some((Some(d.key), d.again(self)?)));
        self.lend(count, docs.collect())
    }
    /// How many messages stay when message `i` is written anew, or when the new chat goes on
    /// after its answer.
    fn kept(&self, i: usize, anew: bool) -> usize {
        if anew {
            return i;
        }
        let turn = self.docs[i].turn_of();
        let codex = self.chat.connection.provider() == Provider::Codex;
        let next = self.docs[i + 1..].iter().position(|d| {
            let same = codex && turn.is_some() && d.turn_of() == turn;
            d.asked() && !same
        });
        next.map_or(self.docs.len(), |n| i + 1 + n)
    }
    /// The point in the session after so many messages, if the assistant can find it.
    fn point(&self, count: usize) -> Option<Fork> {
        let last = self.docs.get(count.checked_sub(1)?)?;
        let (mark, after) = (self.found(last)?, &self.docs[count..]);
        let found = match self.chat.connection.provider() {
            // Only a whole turn goes along.
            Provider::Codex => after.first().is_none_or(|d| d.turn_of() != last.turn_of()),
            Provider::Claude => {
                // Claude Code cannot go back behind a summary.
                let summed =
                    |d: &Doc| d.recap || d.user && d.raw.trim_start().starts_with("/compact");
                !last.user && !after.iter().any(summed)
            }
            Provider::Acp(_) => false,
        };
        found.then_some(mark)
    }
    /// A copy that did not come to be, because the assistant cannot copy the old session.
    fn stuck(&self) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_ref());
        let why = last.and_then(|a| a.refusal.as_deref());
        self.chat.fork.is_some() && self.chat.id.is_none() && why.is_some_and(fork::stuck)
    }
    /// Such a one has nothing but its last message.
    fn spent(&self) -> bool {
        let written = !self.draft.text().trim().is_empty() || !self.pictures.is_empty();
        self.stuck() && !written && self.followups.queue.rows().is_empty()
    }
    /// The last turn after so many messages whose changes are still in the files.
    fn changed_after(&self, count: usize) -> Option<u64> {
        let changed = |d: &&Doc| {
            let touched = d.attempt.as_ref().and_then(|a| a.touched.as_ref());
            touched.is_some_and(|t| !t.all_back())
        };
        self.docs[count..].iter().rev().find(changed).map(|d| d.key)
    }
    fn begins_at(&self, i: usize, anew: bool) -> Start {
        let d = &self.docs[i];
        let taken = anew.then_some(d);
        let last = self.docs[i + 1..].iter().all(|d| !d.user);
        Start {
            anew,
            instead: anew && last && self.spent(),
            count: self.kept(i, anew),
            text: taken.map_or(String::new(), |d| d.raw.clone()),
            pictures: taken.map_or(Vec::new(), |d| crate::pictures::again(&d.pictures)),
            bare: anew && d.unseen > 0 && d.pictures.is_empty(),
        }
    }
}
/// The name of a copy: the next number that no chat has.
fn second(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = title.strip_suffix(')').and_then(|t| t.rsplit_once(" ("));
    let base = numbered.filter(|(_, n)| n.parse::<u32>().is_ok());
    let base = base.map_or(title, |(base, _)| base);
    let names = (2..).map(|n| format!("{base} ({n})"));
    names
        .take(99)
        .find(|name| !taken(name))
        .unwrap_or_else(|| title.into())
}

impl App {
    /// Why no chat can begin at the last message now.
    pub(crate) fn no_branch(&self, anew: bool) -> Option<&'static str> {
        let t = self.current();
        match t.docs.iter().rposition(Doc::asked) {
            _ if t.loading => Some("Geçmiş yükleniyor"),
            None => Some("Henüz mesajın yok"),
            Some(_) if !anew && (t.busy || t.runs_there()) => Some("Yanıt sürüyor"),
            Some(_) => None,
        }
    }
    pub(crate) fn branch_act(&mut self, act: Act) -> Task<Msg> {
        self.close_popup();
        self.menu = None;
        if matches!(act, Act::From(..) | Act::Quotes(_)) {
            self.tab().stays_behind()
        }
        match act {
            Act::From(i, anew) => self.branch_at(i, anew),
            Act::Last(anew) => {
                let last = self.current().docs.iter().rposition(Doc::asked);
                last.map_or_else(Task::none, |i| self.branch_at(i, anew))
            }
            Act::Checked(point, can) => self.branch_on(point, can),
            Act::Quotes(input) => {
                let t = self.current();
                let sent = |d: &Doc| d.user && d.input == Some(input);
                match t.docs.iter().position(sent).filter(|_| t.stuck()) {
                    Some(i) => self.quote_until(t.begins_at(i, true)),
                    None => Task::none(),
                }
            }
            Act::Changes => self.show_changes(),
        }
    }
    fn branch_at(&mut self, i: usize, anew: bool) -> Task<Msg> {
        match self.branch_from(i, anew) {
            Err(why) => self.toast(Toast::error(why)),
            Ok((point, Can::Known(can))) => self.branch_on(point, can),
            Ok((point, Can::Asks(ask))) => {
                blocking(ask, move |can| Act::Checked(point, can).into())
            }
        }
    }
    /// The place of this message in the chat in view, or why no chat can begin there now.
    pub(crate) fn branch_from(&self, i: usize, anew: bool) -> Result<(Point, Can), &'static str> {
        let t = self.current();
        let Some(d) = t.docs.get(i).filter(|d| d.asked()) else {
            return Err("Bu mesaj artık burada değil.");
        };
        let count = t.kept(i, anew);
        let last = t.docs[i + 1..].iter().all(|d| !d.asked());
        if t.loading {
            return Err("Geçmiş yükleniyor, birazdan yeniden dene.");
        }
        if !anew && last && (t.busy || t.runs_there()) {
            return Err("Bu mesajın yanıtı sürüyor. Bitince yeniden dene.");
        }
        if count == 0 && t.has_older() {
            return Err("Bundan önceki mesajlar henüz yüklenmedi. Yukarı kaydırıp yeniden dene.");
        }
        let point = Point {
            tab: t.id,
            key: d.key,
            anew,
        };
        let from = t.point(count).filter(|_| !t.stuck());
        let can = match from {
            // Nothing comes before it that anybody would have to know.
            None => Can::Known(count == 0),
            Some(from) if t.ssh.is_some() => match self.asks_there(&from) {
                Some(ask) => Can::Asks(ask),
                None => Can::Known(false),
            },
            Some(_) => {
                let chat = t.chat.clone();
                Can::Asks(Box::new(move || fork::precise(&chat)))
            }
        };
        Ok((point, can))
    }
    /// The same place after the messages of the chat in view were read again, as this message
    /// says it.
    pub(crate) fn branch_point(&self, point: Point, text: &str) -> Point {
        let docs = &self.current().docs;
        if docs.iter().any(|d| d.key == point.key) {
            return point;
        }
        let same = docs.iter().rev().find(|d| d.asked() && d.raw == text);
        Point {
            key: same.map_or(point.key, |d| d.key),
            ..point
        }
    }
    /// The new chat begins there. `can`: the assistant copies its session.
    fn branch_on(&mut self, point: Point, can: bool) -> Task<Msg> {
        let t = self.current();
        let i = t.docs.iter().position(|d| d.key == point.key);
        let Some(i) = i.filter(|_| t.id == point.tab) else {
            return Task::none();
        };
        let start = t.begins_at(i, point.anew);
        if start.count == 0 {
            return self.branch_off(start, None);
        }
        match t.point(start.count).filter(|_| can) {
            Some(from) => self.branch_off(start, Some(from)),
            None => self.quote_until(start),
        }
    }
    /// The same after a question that has told all of it, so quotes go along without another.
    pub(crate) fn branch_now(&mut self, point: Point, can: bool) -> Task<Msg> {
        self.tab().stays_behind();
        let offered = self.branch_on(point, can);
        if self.current().id != point.tab {
            return offered;
        }
        Task::batch([offered, self.takes_quotes()])
    }
    fn quote_until(&mut self, start: Start) -> Task<Msg> {
        let t = self.current();
        if t.busy || t.waiting() {
            let why = "Buradan yalnızca alıntılarla sürdürülebilir. Önce yanıtın bitmesini bekle veya durdur.";
            return self.toast(Toast::error(why));
        }
        self.quote_before(start)
    }
    /// The new chat with the messages up to the point. Nothing is sent, and the session of
    /// the assistant is copied with the first message.
    fn branch_off(&mut self, start: Start, from: Option<Fork>) -> Task<Msg> {
        let t = self.current();
        let docs = t.repeated(start.count);
        self.branch_tab(start, docs, |t| t.chat.fork = from)
    }
    /// The same with quotes, which go with the first message.
    pub(crate) fn branch_quoted(&mut self, start: Start, quotes: Option<Transfer>) -> Task<Msg> {
        let taken = quotes.iter().flat_map(|q| &q.excerpts);
        let docs = taken.filter(|e| e.selected);
        let docs = docs.map(|e| (e.source, Doc::new(e.user, e.text.clone())));
        let docs = self.current().lend(start.count, docs.collect());
        self.branch_tab(start, docs, |t| t.carry = quotes)
    }
    /// All of this chat in another folder, with what waits in its box. The assistant copies its
    /// session, or quotes go with the first message.
    pub(crate) fn branch_into(&mut self, dir: PathBuf, whole: Option<Fork>) -> Task<Msg> {
        let start = Start {
            anew: false,
            count: self.current().docs.len(),
            text: String::new(),
            pictures: Vec::new(),
            bare: false,
            instead: false,
        };
        let quotes = whole.is_none().then(|| self.quotes()).flatten();
        let quotes = quotes.map(|q| q.plan).filter(|plan| plan.count > 0);
        let old = self.tab();
        let draft = std::mem::take(&mut old.draft);
        let (pictures, along) = old.unload();
        let opening = old.opening.moved();
        let old = self.current();
        let docs: Vec<_> = match &quotes {
            Some(quotes) => {
                let taken = quotes.excerpts.iter().filter(|e| e.selected);
                let taken = taken.map(|e| (e.source, Doc::new(e.user, e.text.clone())));
                old.lend(start.count, taken.collect())
            }
            None if whole.is_none() => Vec::new(),
            None => old.repeated(start.count),
        };
        let kept = |t: &mut Tab| {
            // The copy of a project on another computer is a project of its own there.
            match (&mut t.ssh, space_of(&dir)) {
                (Some(s), Some(space)) => s.space = space.to_owned(),
                _ => t.chat.cwd = dir,
            }
            (t.chat.fork, t.carry) = (whole, quotes);
            (t.draft, t.pictures, t.along) = (draft, pictures, along);
            t.opening = opening
        };
        self.branch_tab(start, docs, kept)
    }
    fn branch_tab(
        &mut self,
        start: Start,
        docs: Vec<Doc>,
        more: impl FnOnce(&mut Tab),
    ) -> Task<Msg> {
        let old = self.current();
        let (connection, dir) = (old.chat.connection, old.chat.cwd.clone());
        let mut chat = match old.ssh {
            Some(_) => Chat::at(connection, dir, None).expect("a new chat"),
            // What it may do without asking is not taken over.
            None => self.fresh_chat(connection, dir),
        };
        if connection.profile().is_none() {
            chat.model.clone_from(&old.chat.model);
            chat.effort.clone_from(&old.chat.effort)
        }
        chat.native.clone_from(&old.chat.native);
        chat.account = old.chat.account;
        chat.thinking = old.chat.thinking;
        let instead = start.instead && old.spent() && old.held.is_none();
        let title = match docs.is_empty() {
            true => FRESH.into(),
            false if instead => old.title.clone(),
            false => second(&old.title, |name| self.has_chat(name)),
        };
        let mut next = Tab::new(self.serial + 1, chat, title);
        next.ssh = old.ssh.as_ref().map(|s| crate::ssh::Target {
            space: s.space.clone(),
            ..Default::default()
        });
        (next.show_hud, next.wrap) = (old.show_hud, old.wrap);
        (next.agent_limit, next.hands) = (old.agent_limit, old.hands);
        next.rights.plan = old.rights.plan;
        next.size = crate::size::State::of(old.size.picked());
        let origin = old.origin.filter(|_| instead);
        next.origin = Some(Origin {
            tab: origin.map_or(old.id, |o| o.tab),
            sent: false,
            anew: start.anew,
            changed: origin.map_or_else(|| old.changed_after(start.count), |o| o.changed),
        });
        // The first words are those of the old chat.
        next.named = !docs.is_empty();
        docs.into_iter().for_each(|d| next.add_doc(d));
        next.take_back(&start.text);
        next.draft.perform(Action::Move(Motion::DocumentEnd));
        next.pictures = start.pictures;
        if start.bare {
            next.notice = LOST.into()
        }
        more(&mut next);
        self.serial += 1;
        let sent = self.tab().goes_along().map(|held| {
            next.take_back(&held.text);
            next.pictures = held.pictures
        });
        // What is written anew does not go out in the old chat as well (renewed.rs).
        let old = self.tab();
        if !start.text.is_empty() && old.docs.iter().rposition(|d| d.user) == Some(start.count) {
            old.due = None
        }
        if instead {
            self.tabs[self.active] = next
        } else {
            self.active = self.tabs.len();
            self.tabs.push(next)
        }
        if self.behind {
            // The user is in another chat and stays there.
            self.tab().unread = true;
            self.arrange();
            return self.save();
        }
        let shown = self.activate();
        match sent {
            Some(()) => {
                let go = crate::held::Act::Go(self.current().id);
                Task::batch([shown, Task::done(go.into())])
            }
            None => shown,
        }
    }
    fn has_chat(&self, title: &str) -> bool {
        let mut rows = self.library.rows.iter();
        self.tabs.iter().any(|t| t.title == title) || rows.any(|r| r.title == title)
    }
    /// The turn after the point that changed files, while its chat is open.
    fn changed_there(&self) -> Option<(usize, usize)> {
        let origin = self.current().origin.as_ref()?;
        let tab = self.tabs.iter().position(|t| t.id == origin.tab)?;
        let docs = &self.tabs[tab].docs;
        let doc = docs.iter().position(|d| Some(d.key) == origin.changed)?;
        Some((tab, doc))
    }
    fn show_changes(&mut self) -> Task<Msg> {
        let Some((tab, doc)) = self.changed_there() else {
            return Task::none();
        };
        let there = self.update(Msg::Focus(self.tabs[tab].id));
        Task::batch([there, self.tab().show(doc)])
    }
    /// Above the message box, until the first message is sent.
    pub(crate) fn branched(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let origin = t.origin.as_ref().filter(|origin| !origin.sent)?;
        let line = |sign, words, more| told(sign, words, more, c);
        let attach = (origin.anew && self.no_pictures().is_none() && !t.makes())
            .then(|| small_press("Fotoğraf veya dosya ekle…", Msg::Attach(false)));
        let knows = if t.chat.fork.is_some() {
            Some(line("branch", KNOWS.to_owned(), attach))
        } else if origin.anew {
            Some(line("rename", EDIT.to_owned(), attach))
        } else {
            None
        };
        let returned = self.returned_line(c);
        let there = self.changed_there().filter(|_| returned.is_none());
        let files = there.map(|_| {
            let show = press(
                "Değişiklikleri göster",
                Look::Outline,
                Some(Act::Changes.into()),
            );
            line("diff", STAYS.to_owned(), Some(show))
        });
        let lines: Vec<_> = knows.into_iter().chain(returned).chain(files).collect();
        (!lines.is_empty()).then(|| drawer(Column::with_children(lines), c))
    }
}
/// A line of what stands above the box.
pub(crate) fn told(
    sign: &'static str,
    words: String,
    more: Option<El<'static>>,
    c: Ink,
) -> El<'static> {
    let words = fit(words).size(13.).color(c.fg).width(Fill);
    let line = row![glyph(sign, c.muted, 14.), words, more].spacing(8);
    line.align_y(Center).padding([4, 6]).into()
}

#[cfg(test)]
mod tests;
mod there;
