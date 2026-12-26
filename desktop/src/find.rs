//! Looking for words in the open chat: the bar over its messages, the places
//! where the words stand, and the way from one to the next. The newest place
//! comes first, because a chat opens at its end and older messages may not be
//! read yet.
use crate::{
    app::{App, CODE_LINES, Doc, Msg, Tab, blocking, focus},
    kit::bare_field,
    layer,
    navigation::tool,
    prose::{self, Spot},
    steady,
    story::{Kind, first_block, past},
    theme::{Ink, raised},
    view::{El, glyph, icon, small},
};
use huddlemux_core::chat::Chat;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    keyboard::{Key, Modifiers, key::Named},
    widget::{container, operation, row, space},
};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

pub mod raw;
pub mod words;
use words::{BREAK, Sought, Words, plain};

const FIELD: &str = "find";
const WIDTH: f32 = 372.;
/// The words may still be typed, so older messages wait this long.
const PAUSE: Duration = Duration::from_millis(250);

/// What is looked for in a chat, and what was found.
#[derive(Default)]
pub struct Find {
    text: String,
    words: Words,
    /// Every message of the chat, in the form in which it is compared.
    read: Vec<Read>,
    found: Vec<Found>,
    here: Option<Place>,
    /// Older messages are being looked through.
    looking: bool,
    /// The chat was opened for the words and is still being read.
    coming: bool,
    /// The words stand in no message that is older than those in the list.
    done: bool,
    /// Tells a worker that what it looks for is no longer wanted.
    turn: Arc<AtomicUsize>,
}
struct Read {
    key: u64,
    /// Changes with what the message shows.
    state: u64,
    /// The parts that show text, by their place in the message.
    parts: Vec<(usize, String)>,
}
/// A part of a message in which the words stand.
#[derive(Debug, PartialEq)]
struct Found {
    key: u64,
    /// The place of the message in the list.
    doc: usize,
    part: usize,
    count: usize,
}
/// One of the places in a part.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    key: u64,
    part: usize,
    nth: usize,
}
#[derive(Clone, Debug)]
pub enum Ask {
    /// Opens the bar, or goes back into it.
    Open,
    Text(String),
    /// Opens the chat with this key at its last message with the words.
    In(String, String),
    /// To the next place, up to the older ones or down.
    Step(bool),
    /// A worker looked through older messages, up to where the list begins.
    Older(u64, usize, u64, Result<Option<Older>, String>),
    Close,
}
impl From<Ask> for Msg {
    fn from(ask: Ask) -> Self {
        Msg::Find(ask)
    }
}
/// Messages up to one with the words, and where still older ones end.
#[derive(Clone, Debug)]
pub struct Older {
    docs: past::Page,
    end: Option<u64>,
}

/// Reads back until the words stand in a message. None: in none of them.
fn look_back(
    chat: &Chat,
    mut end: u64,
    words: &Words,
    wanted: impl Fn() -> bool,
) -> Result<Option<Older>, String> {
    let path = chat.source.as_deref().ok_or("Geçmiş dosyası bulunamadı.")?;
    let mut pages = Vec::new();
    while wanted() {
        let page = past::read(path, chat, Some(end)).map_err(|e| e.to_string())?;
        let found = page.0.iter().any(|d| words.count(&text_of(d)) > 0);
        pages.push(page.0);
        if found {
            return Ok(Some(Older {
                docs: past::Page::new(pages.into_iter().rev().flatten().collect()),
                end: page.1,
            }));
        }
        match page.1.filter(|next| *next < end) {
            Some(next) => end = next,
            None => break,
        }
    }
    Ok(None)
}
pub(crate) fn text_of(d: &Doc) -> String {
    if d.user {
        return plain(&d.raw);
    }
    let texts = d.pieces.iter().map(|piece| match spoken(piece.kind) {
        true => plain(&piece.text),
        false => piece.inspect(&d.raw, |items| joined(&prose::read(items, Ink::new(true)))),
    });
    texts.collect()
}
fn joined(spots: &[Spot<'_>]) -> String {
    let mut text = String::new();
    for spot in spots {
        text.push_str(&plain(spot.text()));
        text.push(BREAK)
    }
    text
}

impl Find {
    /// All places in the messages of the list.
    fn total(&self) -> usize {
        self.found.iter().map(|f| f.count).sum()
    }
    /// Which one the reader is at. The newest is the first.
    fn number(&self) -> Option<usize> {
        let here = self.here?;
        let i = self.at(here)?;
        let newer: usize = self.found[i + 1..].iter().map(|f| f.count).sum();
        Some(newer + self.found[i].count - here.nth)
    }
    fn at(&self, place: Place) -> Option<usize> {
        let same = |f: &Found| (f.key, f.part) == (place.key, place.part) && place.nth < f.count;
        self.found.iter().position(same)
    }
    fn count(&mut self) {
        let words = &self.words;
        let parts = self.read.iter().enumerate().flat_map(|(doc, read)| {
            let parts = read.parts.iter();
            parts.map(move |(part, text)| (doc, read.key, *part, text))
        });
        self.found = parts
            .map(|(doc, key, part, text)| Found {
                key,
                doc,
                part,
                count: words.count(text),
            })
            .filter(|f| f.count > 0)
            .collect();
        self.here = self.here.filter(|here| self.at(*here).is_some())
    }
    /// The place beside the one the reader is at, None at an end.
    fn next(&self, older: bool) -> Option<Place> {
        let here = self.here?;
        let i = self.at(here)?;
        if older && here.nth > 0 {
            return Some(Place {
                nth: here.nth - 1,
                ..here
            });
        }
        if !older && here.nth + 1 < self.found[i].count {
            return Some(Place {
                nth: here.nth + 1,
                ..here
            });
        }
        if older {
            self.found[..i].last().map(newest)
        } else {
            self.found.get(i + 1).map(oldest)
        }
    }
    /// The place a reader of docs[doc] sees first on the way back.
    fn near(&self, doc: usize) -> Option<Place> {
        let above = self.found.iter().rfind(|f| f.doc <= doc);
        above.map(newest).or_else(|| self.found.first().map(oldest))
    }
}
fn newest(f: &Found) -> Place {
    Place {
        key: f.key,
        part: f.part,
        nth: f.count - 1,
    }
}
fn oldest(f: &Found) -> Place {
    Place {
        nth: 0,
        ..newest(f)
    }
}

/// Words of the user. They are shown as they were written, not as Markdown.
fn spoken(kind: Kind) -> bool {
    matches!(kind, Kind::Word | Kind::Reply)
}
impl App {
    /// The parts of a message whose text can be found: what the reader sees or
    /// can unfold.
    fn read_parts<'a>(&'a self, d: &'a Doc) -> impl Iterator<Item = usize> + 'a {
        let whole = d.asked().then_some(0);
        let shown = d.pieces.iter().enumerate().filter(move |(_, piece)| {
            let text = !matches!(piece.kind, Kind::Plan | Kind::Agents);
            !d.asked() && text && d.attempt.as_ref().is_none_or(|a| self.may(a, piece))
        });
        whole.into_iter().chain(shown.map(|(n, _)| n))
    }
    fn state_of(&self, d: &Doc) -> u64 {
        self.read_parts(d).fold(d.raw.len() as u64, |state, n| {
            let more = d.pieces.get(n).map_or(0, |p| p.text.len());
            state.rotate_left(9) ^ (more as u64 + 1).wrapping_mul(n as u64 + 3)
        })
    }
    fn read_doc(&self, d: &Doc, state: u64) -> Read {
        let c = self.ink();
        let live = d.attempt.as_ref().is_some_and(|turn| turn.end.is_none());
        let text = |n: usize| match d.pieces.get(n) {
            _ if d.asked() => plain(&d.raw),
            Some(piece) if spoken(piece.kind) => plain(&piece.text),
            Some(piece) if live => joined(&prose::read(piece.items(&d.raw), c)),
            Some(piece) => piece.inspect(&d.raw, |items| joined(&prose::read(items, c))),
            None => String::new(),
        };
        Read {
            key: d.key,
            state,
            parts: self.read_parts(d).map(|n| (n, text(n))).collect(),
        }
    }
    /// Reads messages that are new or have changed. True when there were any.
    fn read_chat(&self, find: &mut Find) -> bool {
        let docs = &self.current().docs;
        let same = find.read.len() == docs.len()
            && find
                .read
                .iter()
                .zip(docs)
                .all(|(read, d)| read.key == d.key && read.state == self.state_of(d));
        if same {
            return false;
        }
        let mut old: HashMap<u64, Read> = find.read.drain(..).map(|r| (r.key, r)).collect();
        let read = docs.iter().map(|d| {
            let state = self.state_of(d);
            let known = old.remove(&d.key).filter(|r| r.state == state);
            known.unwrap_or_else(|| self.read_doc(d, state))
        });
        find.read = read.collect();
        true
    }
    /// Keeps what was found in step with the chat. Older messages that were
    /// put before the others are what the reader waits for.
    pub(crate) fn find_on(&mut self) -> Task<Msg> {
        let Some(mut find) = self.tab().find.take() else {
            return Task::none();
        };
        let first = find.read.first().map(|r| r.key);
        let changed = !find.words.none() && self.read_chat(&mut find);
        if changed {
            find.count()
        }
        let came = changed && first.is_some() && first != find.read.first().map(|r| r.key);
        let on = came && std::mem::take(&mut find.looking);
        let there = !self.current().loading && std::mem::take(&mut find.coming);
        self.tab().find = Some(find);
        if on || there {
            self.go_to_next(true)
        } else {
            Task::none()
        }
    }
    /// Opens a chat with the bar over it. `find_on` goes to the words as soon
    /// as its messages are there.
    fn find_in(&mut self, key: &str, text: String) -> Task<Msg> {
        let Some(row) = self.library.rows.iter().position(|r| r.key == key) else {
            return Task::none();
        };
        let open = self.update(Msg::Open(row));
        let rows = &self.library.rows;
        if !rows
            .get(row)
            .is_some_and(|r| self.current().matches(&r.chat))
        {
            // It has a window of its own.
            return open;
        }
        self.show_chat();
        self.leave_find();
        let words = Words::new(&text);
        self.tab().find = Some(Box::new(Find {
            text,
            words,
            coming: true,
            ..Default::default()
        }));
        Task::batch([open, operation::focus(FIELD)])
    }
    pub(crate) fn find(&mut self, ask: Ask) -> Task<Msg> {
        match ask {
            Ask::Open => {
                self.menu = None;
                self.mention = None;
                self.close_popup();
                self.show_chat();
                self.tab().find.get_or_insert_default();
                Task::batch([operation::focus(FIELD), operation::select_all(FIELD)])
            }
            Ask::Text(text) => {
                let doc = self.reading();
                let Some(mut find) = self.tab().find.take() else {
                    return Task::none();
                };
                find.turn.fetch_add(1, Ordering::Relaxed);
                find.words = Words::new(&text);
                (find.text, find.looking, find.done) = (text, false, false);
                if !find.words.none() {
                    self.read_chat(&mut find);
                }
                find.count();
                let place = find.near(doc);
                let none = place.is_none() && !find.words.none();
                self.tab().find = Some(find);
                match place {
                    Some(place) => self.lead(place),
                    None if none => self.look(PAUSE),
                    None => Task::none(),
                }
            }
            Ask::In(key, text) => self.find_in(&key, text),
            Ask::Step(older) => self.go_to_next(older),
            Ask::Older(id, turn, end, older) => {
                let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
                    return Task::none();
                };
                let Some(find) = &mut t.find else {
                    return Task::none();
                };
                if find.turn.load(Ordering::Relaxed) != turn || t.end != Some(end) {
                    return Task::none();
                }
                match older {
                    Err(e) => {
                        find.looking = false;
                        t.error = e
                    }
                    Ok(None) => (find.looking, find.done) = (false, true),
                    // The chat is read again after every message (find_on).
                    Ok(Some(older)) => {
                        t.end = older.end;
                        t.put_before(older.docs.take());
                        return t.read_pictures();
                    }
                }
                Task::none()
            }
            Ask::Close => {
                self.leave_find();
                focus()
            }
        }
    }
    /// Closes the bar. False when it was not open.
    pub(crate) fn leave_find(&mut self) -> bool {
        let find = self.tab().find.take();
        if let Some(find) = &find {
            find.turn.fetch_add(1, Ordering::Relaxed);
        }
        find.is_some()
    }
    /// The last message in view.
    fn reading(&self) -> usize {
        let t = self.current();
        let here = t.find.as_ref().and_then(|find| find.here);
        let same = |place: Place| t.docs.iter().position(|d| d.key == place.key);
        here.and_then(same)
            .unwrap_or_else(|| t.visible(self.list_viewport()).1.saturating_sub(1))
    }
    fn go_to_next(&mut self, older: bool) -> Task<Msg> {
        let doc = self.reading();
        let t = self.current();
        let Some(find) = &t.find else {
            return Task::none();
        };
        if find.words.none() {
            return Task::none();
        }
        if find.here.is_none() && !find.found.is_empty() {
            let place = find.near(doc).expect("words were found");
            return self.lead(place);
        }
        if let Some(place) = find.next(older) {
            return self.lead(place);
        }
        if older && t.end.is_some() && !find.done {
            return self.look(Duration::ZERO);
        }
        // Behind the last place comes the first one again.
        let around = if older {
            find.found.last().map(newest)
        } else {
            find.found.first().map(oldest)
        };
        around.map_or_else(Task::none, |place| self.lead(place))
    }
    /// Looks through messages that are not in the list yet.
    fn look(&mut self, pause: Duration) -> Task<Msg> {
        let far = self.current().ssh.is_some();
        let t = self.tab();
        let Some(find) = &mut t.find else {
            return Task::none();
        };
        if find.looking || t.end.is_none() {
            return Task::none();
        }
        if far {
            // One page at a time comes over the link; find_on goes on.
            let task = self.load(false);
            let loads = self.current().loading;
            if let Some(find) = &mut self.tab().find {
                (find.looking, find.done) = (loads, !loads)
            }
            return task;
        }
        let Some(end) = t.end.filter(|_| t.chat.source.is_some()) else {
            find.done = true;
            return Task::none();
        };
        find.looking = true;
        let now = find.turn.fetch_add(1, Ordering::Relaxed) + 1;
        let (turn, words) = (find.turn.clone(), find.words.clone());
        let (id, chat) = (t.id, t.chat.clone());
        blocking(
            move || {
                std::thread::sleep(pause);
                look_back(&chat, end, &words, || turn.load(Ordering::Relaxed) == now)
            },
            move |older| Ask::Older(id, now, end, older).into(),
        )
    }
    /// Goes to a place: what is folded over it opens, and it comes into view.
    fn lead(&mut self, place: Place) -> Task<Msg> {
        let Some(i) = self.current().docs.iter().position(|d| d.key == place.key) else {
            return Task::none();
        };
        if let Some(find) = &mut self.tab().find {
            find.here = Some(place)
        }
        self.uncover(i, place.part);
        let down = self.turn_page(i, place);
        let viewport = self.list_viewport();
        let t = self.tab();
        let (start, end, ..) = t.visible(viewport);
        if !(start..end).contains(&i) {
            // The list has to draw the message before it is scrolled to it.
            let _ = t.show(i);
        }
        steady::lead_to(t.place(i), down)
    }
    /// Turns a long block of code to the page with the words, and unfolds a
    /// long question. How far into their text the words are, from 0 to 1.
    fn turn_page(&mut self, i: usize, place: Place) -> f32 {
        let c = self.ink();
        let t = self.tab();
        let Some(find) = &t.find else { return 0. };
        let part = |at: usize, all: usize| at as f32 / all.max(1) as f32;
        let d = &t.docs[i];
        let said = match d.pieces.get(place.part) {
            _ if d.asked() => Some(&d.raw),
            Some(piece) if spoken(piece.kind) => Some(&piece.text),
            _ => None,
        };
        if let Some(said) = said {
            let found = find.words.find(said);
            let Some(at) = found.get(place.nth).cloned() else {
                return 0.;
            };
            let folded = d.user && crate::story::head(said).is_some_and(|h| h.len() < at.end);
            let down = part(at.start, said.len());
            if folded {
                t.docs[i].open = true
            }
            return down;
        }
        if d.recap {
            t.docs[i].open = true
        }
        let Some(piece) = t.docs[i].pieces.get(place.part) else {
            return 0.;
        };
        let mut left = place.nth;
        for spot in prose::read(piece.items(&t.docs[i].raw), c) {
            let found = find.words.find(spot.text());
            let Some(at) = found.get(left) else {
                left -= found.len();
                continue;
            };
            let Spot::Code(number, code) = spot else {
                return part(at.start, spot.text().len());
            };
            let line = code[..at.start].matches('\n').count();
            let first = line / CODE_LINES * CODE_LINES;
            let shown = (code.lines().count() - first).min(CODE_LINES);
            let block = first_block(place.part) + number;
            t.docs[i].code_offset.insert(block, first);
            return part(line - first, shown);
        }
        0.
    }
    /// What part `part` of docs[i] is drawn with.
    pub(crate) fn sought(&self, i: usize, part: usize) -> Option<Sought<'_>> {
        let t = self.current();
        let find = t.find.as_ref().filter(|find| !find.words.none())?;
        let key = t.docs.get(i)?.key;
        let here = find.here.filter(|p| (p.key, p.part) == (key, part));
        Some(Sought::new(&find.words, here.map(|p| p.nth)))
    }

    /// The bar in the upper corner of the chat.
    pub(crate) fn find_bar(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let Some(find) = &t.find else {
            return space().into();
        };
        let more = t.end.is_some() && !find.done;
        let total = find.total();
        let note = match find.number() {
            _ if find.words.none() => String::new(),
            _ if find.looking => "Aranıyor…".into(),
            _ if total == 0 => "Bulunamadı".into(),
            None => format!("{total}{}", if more { "+" } else { "" }),
            Some(n) => format!("{n} / {total}{}", if more { "+" } else { "" }),
        };
        let field = bare_field("Bu sohbette ara", &find.text)
            .id(FIELD)
            .on_input(|text| Ask::Text(text).into())
            .width(Fill);
        let turn = |name, hint, older| -> El {
            if total == 0 {
                return container(icon(name, c.edge)).center(34).into();
            }
            tool(name, hint, Ask::Step(older).into(), c)
        };
        let bar = row![
            glyph("search", c.muted, 16.),
            layer::keyed(field.into(), keys),
            container(small(note, c.muted)).padding(Padding::ZERO.left(4).right(6)),
            turn("less", "Daha eski (Enter)", true),
            turn("down", "Daha yeni (Shift+Enter)", false),
            tool("close", "Aramayı kapat (Esc)", Ask::Close.into(), c)
        ]
        .align_y(Center);
        let width = WIDTH.min(self.pane_width() - 24.);
        let bar = container(bar)
            .width(width)
            .padding(Padding::from([3, 4]).left(12))
            .style(move |_| raised(c.layer, c.rim(), 12., true));
        container(bar)
            .align_right(Fill)
            .padding(Padding::ZERO.top(10).right(14))
            .into()
    }
}
/// What keys do in the field of the bar.
fn keys(key: &Key, held: Modifiers) -> Option<Msg> {
    let older = match key {
        Key::Named(Named::Enter) => !held.shift(),
        Key::Named(Named::ArrowUp) => true,
        Key::Named(Named::ArrowDown) => false,
        _ => return None,
    };
    Some(Ask::Step(older).into())
}
impl Tab {
    /// Puts older messages before the others.
    pub(crate) fn put_before(&mut self, mut docs: Vec<Doc>) {
        self.response = self.response.map(|i| i + docs.len());
        self.markdown_window.start += docs.len();
        self.markdown_window.end += docs.len();
        docs.append(&mut self.docs);
        self.docs = docs;
        let clocks = self.clocks();
        for doc in &mut self.docs {
            doc.fit_clock(clocks)
        }
        // An older page may end in the middle of a turn.
        self.reflow()
    }
}

#[cfg(test)]
mod tests;
