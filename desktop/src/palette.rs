//! One field that finds everything: commands, chats, projects and settings.
//! A command can open a list of its own in place of the first one.
mod far_hunt;
#[cfg(not(feature = "visual-test"))]
mod hunt;
#[cfg(feature = "visual-test")]
pub mod hunt;
mod orders;
mod remote_hunt;
mod talks;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    app::{App, Msg, Popup, focus},
    free,
    layer::take,
    notes,
    seek::{Query, plain},
    sidebar::order::{above, folder_name},
};
use huddlemux_core::{model::Provider, time};
use hunt::{Hunt, Quote, Round, Trail};
use iced::{
    Task,
    widget::{operation, scrollable},
};

/// The field, and the list under it.
pub const FIELD: &str = "palette";
const LIST: &str = "palette-list";
/// Typed first, it leaves only the commands.
const ONLY_ORDERS: char = '>';
/// Rows of each kind: the last chats before anything is typed, then what a
/// search may show of a kind when chats were found too, and when not.
const RECENT: usize = 12;
const CHATS: usize = 20;
const BESIDE: usize = 4;
const ALONE: usize = 8;
/// Rows of a list that shows one kind only.
pub(crate) const MOST: usize = 100;
/// Chats found by their names, when messages may be found under them.
const NAMES: usize = 10;

/// What the list holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Something of everything.
    #[default]
    All,
    Chats,
    Projects,
    Filter,
    Providers,
    Themes,
    Computers,
    Editors,
    Branches,
    /// The branches again, to merge one into the open one.
    Merge,
    /// The repositories below the project.
    Nested,
    /// The projects again, for a chat that has none.
    Carry,
    /// The files of the project, to read one of them.
    Files,
    /// What the user has written in this chat.
    Own,
    /// The chats again, to let one go with the message.
    Talks,
}
impl Level {
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "Komutlar",
            Self::Chats => "Sohbetler",
            Self::Projects => "Projeler",
            Self::Filter => "Proje filtresi",
            Self::Providers => "Yeni sohbet",
            Self::Themes => "Tema",
            Self::Computers => "Bilgisayarlar",
            Self::Editors => "Düzenleyiciler",
            Self::Branches => "Dallar",
            Self::Merge => "Birleştirilecek dal",
            Self::Nested => "Git depoları",
            Self::Carry => "Taşınacağı proje",
            Self::Files => "Dosya aç",
            Self::Own => crate::walk::TITLE,
            Self::Talks => "Eklenecek sohbet",
        }
    }
    /// The words in the empty field.
    fn ask(self) -> &'static str {
        match self {
            Self::All => "Komut, sohbet, proje veya ayar ara",
            Self::Chats => "Başlıklarda ve mesajlarda ara",
            Self::Projects | Self::Filter => "Proje ara",
            Self::Providers => "Asistan ara",
            Self::Themes => "Tema ara",
            Self::Computers => "Bilgisayar ara",
            Self::Editors => "Düzenleyici ara",
            Self::Branches => "Dal ara veya yeni dalın adını yaz",
            Self::Merge => "Dal ara",
            Self::Nested => "Depo, klasör veya dal ara",
            Self::Carry => "Proje ara",
            Self::Files => "Dosyanın adını veya yolunu yaz",
            Self::Own => "Bu sohbette yazdıklarında ara",
            Self::Talks => "Sohbet ara",
        }
    }
}
#[derive(Clone, Debug)]
pub enum Move {
    /// Opens a list with this in the field. The list that is open closes.
    Open(Level, String),
    Typed(String),
    /// The pointer moved onto a row.
    Over(usize),
    /// One row down or up, and further.
    Step(bool),
    Leap(bool),
    Run(usize),
    Enter,
    /// To the list before this one; the first list stays.
    Back,
    /// The same, but it closes the first one.
    Leave,
    Scrolled(f32),
    /// Messages with the words were found, or a part of the chats has none.
    Hunted(Trail, Round),
    /// The same from another computer.
    FarHunted(far_hunt::Trail, Result<(far_hunt::Round, usize), String>),
    MoreHits,
    SearchHost,
    HostResults(remote_hunt::RemoteResults),
    RetryHunt,
}
impl From<Move> for Msg {
    fn from(event: Move) -> Self {
        Msg::Palette(event)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    Icon(&'static str),
    Mark(Provider),
    Theme(u8),
}
/// What stands at the end of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Nothing,
    Keys(&'static str),
    Text(String),
    /// The state of an open chat, else its age.
    Chat(Option<u64>, i64),
    /// The chat that is in view.
    Here,
    /// This one is in use.
    On,
}
#[derive(Clone, Debug)]
pub enum Go {
    Say(Box<Msg>),
    /// The same, and the list stays open.
    Stay(Box<Msg>),
    Into(Level),
    /// The same, and what was typed goes along.
    With(Level),
    /// Cannot be done now, and why.
    Not(&'static str),
}
#[derive(Clone, Debug)]
pub struct Item {
    /// Tells a row when the list is built again.
    pub id: String,
    /// The heading of its group.
    pub head: &'static str,
    pub sign: Sign,
    pub title: String,
    pub note: String,
    pub end: End,
    /// What was said in a chat that was found by its messages.
    pub quote: Option<Quote>,
    pub go: Go,
}
impl Item {
    /// Its title is what somebody named: a chat or a folder.
    pub(super) fn named(&self) -> bool {
        self.quote.is_some()
            || matches!(self.end, End::Chat(..))
            || self.id.starts_with("in:")
            || self.id.starts_with("dir:")
    }
    pub(crate) fn new(sign: Sign, title: impl Into<String>, go: Go) -> Self {
        let title = title.into();
        Self {
            id: title.clone(),
            head: "",
            sign,
            title,
            note: String::new(),
            end: End::Nothing,
            quote: None,
            go,
        }
    }
    pub(crate) fn say(sign: Sign, title: impl Into<String>, msg: Msg) -> Self {
        Self::new(sign, title, Go::Say(Box::new(msg)))
    }
    fn can(&self) -> bool {
        !matches!(self.go, Go::Not(_))
    }
}
/// An item with the names it is found by, and what each name weighs.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    item: Item,
    names: Vec<(String, f32)>,
}
impl Entry {
    pub(crate) fn new(item: Item) -> Self {
        let mut names = vec![(plain(&item.title), 1.)];
        // Found by the words that are shown, and by the Turkish ones too.
        if let std::borrow::Cow::Owned(title) = crate::lang::say(&item.title) {
            names.push((plain(&title), 1.))
        }
        Self { item, names }
    }
    pub(crate) fn also(mut self, words: &str, weight: f32) -> Self {
        if !words.is_empty() {
            self.names.push((plain(words), weight))
        }
        self
    }
}

#[derive(Default)]
pub struct Palette {
    pub typed: String,
    pub level: Level,
    /// The lists that led here, with what had been typed in them.
    way: Vec<(Level, String)>,
    pub items: Vec<Item>,
    /// The highlighted row.
    pub at: usize,
    /// How many more were found than are shown.
    pub rest: usize,
    /// An answer has named a file, maybe at a line, and more than one has that name. The one
    /// that is picked opens as if all of its path had stood there.
    pub(crate) picks: Option<(String, Option<u32>)>,
    offset: f32,
    /// The words are looked for in messages too.
    hunt: Option<Hunt>,
    far: Option<far_hunt::FarHunt>,
    remote_hunt: Option<remote_hunt::RemoteHunt>,
    chats: Vec<Entry>,
    projects: Vec<Entry>,
    settings: Vec<Entry>,
    /// What the list of ones own messages was made from.
    pub(crate) own: crate::walk::Own,
}

impl Palette {
    /// The messages are looked through as well.
    fn hunts(&self) -> bool {
        self.hunt.is_some() || self.far.is_some()
    }
    /// Messages are still being looked through.
    fn hunting(&self) -> bool {
        self.hunt.as_ref().is_some_and(|hunt| hunt.on)
            || self.far.as_ref().is_some_and(|far| far.on)
    }
}

/// A group of rows that were found, and how well the best one fits.
struct Group {
    best: f32,
    items: Vec<Item>,
    rest: usize,
}
/// The entries that fit, best first; equal ones keep their order.
fn search(
    entries: &[Entry],
    query: &Query,
    guess: bool,
    most: usize,
    head: &'static str,
) -> Option<Group> {
    let rate = |e: &Entry| {
        let names: Vec<_> = e.names.iter().map(|(n, w)| (n.as_str(), *w)).collect();
        if guess {
            query.guess(&names)
        } else {
            query.score(&names)
        }
    };
    let mut hits: Vec<_> = entries.iter().filter_map(|e| Some((rate(e)?, e))).collect();
    // What cannot be done now stands behind what can.
    hits.sort_by(|(a, x), (b, y)| {
        let can = y.item.can().cmp(&x.item.can());
        can.then(b.total_cmp(a))
    });
    let best = hits.first()?.0;
    let items = hits.iter().take(most).map(|(_, e)| Item {
        head,
        ..e.item.clone()
    });
    Some(Group {
        best,
        items: items.collect(),
        rest: hits.len().saturating_sub(most),
    })
}

impl App {
    pub(crate) fn palette_open(&self) -> bool {
        self.popup == Some(Popup::Palette)
    }
    pub(crate) fn palette_event(&mut self, event: Move) -> Task<Msg> {
        match event {
            Move::Open(level, typed) => {
                let same = self.palette_open() && self.palette.level == level;
                self.close_popup();
                if same && typed.is_empty() {
                    return focus();
                }
                self.menu = None;
                self.projects = false;
                if self.width < 990. && level != Level::Filter {
                    self.left = false
                }
                self.popup = Some(Popup::Palette);
                self.palette = Palette {
                    level,
                    typed,
                    ..Default::default()
                };
                self.look_again();
                return Task::batch([
                    take(FIELD),
                    operation::move_cursor_to_end(FIELD),
                    self.hunt(),
                    self.fetch_level(),
                ]);
            }
            Move::FarHunted(trail, told) => return self.far_hunted(trail, told),
            _ if !self.palette_open() => {}
            // The field tells of a Backspace in an empty field this way.
            Move::Typed(s) if s.is_empty() && self.palette.typed.is_empty() => {
                return self.palette_back(false);
            }
            Move::Typed(s) => {
                self.palette.remote_hunt = None;
                self.palette.typed = s;
                let hunt = self.hunt();
                self.find_items();
                return Task::batch([self.palette_top(), hunt]);
            }
            Move::Over(i) => self.palette.at = i.min(self.palette.items.len().saturating_sub(1)),
            Move::Step(down) => return self.palette_move(if down { 1 } else { -1 }, true),
            Move::Leap(down) => return self.palette_move(if down { 8 } else { -8 }, false),
            Move::Enter => return self.palette_run(self.palette.at),
            Move::Run(i) => return self.palette_run(i),
            Move::Back => return self.palette_back(false),
            Move::Leave => return self.palette_back(true),
            Move::Scrolled(y) => self.palette.offset = y,
            Move::SearchHost => return self.search_host(),
            Move::HostResults(result) => self.host_results(result),
            Move::MoreHits => return self.more_hits(),
            Move::RetryHunt => {
                (self.palette.hunt, self.palette.far) = (None, None);
                let task = self.hunt();
                self.refill();
                return task;
            }
            Move::Hunted(trail, round) => return self.hunted(&trail, round),
        }
        Task::none()
    }
    /// Shows the files that a name can mean.
    pub(crate) fn picks_file(&mut self, name: String, line: Option<u32>) -> Task<Msg> {
        self.toast = None;
        let shown = self.palette_event(Move::Open(Level::Files, name.clone()));
        self.palette.picks = Some((name, line));
        self.refill();
        shown
    }
    fn palette_top(&mut self) -> Task<Msg> {
        self.palette.offset = 0.;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y: 0. })
    }
    /// Back to the list that led here. `out` closes the first one.
    fn palette_back(&mut self, out: bool) -> Task<Msg> {
        let before = self.palette.way.pop();
        if before.is_none() && out {
            self.close_popup();
            return focus();
        }
        if before.is_none() && self.palette.level == Level::All {
            return Task::none();
        }
        let (level, typed) = before.unwrap_or_default();
        let left = self.palette.level;
        self.palette.remote_hunt = None;
        self.palette.picks = None;
        self.palette.level = level;
        self.palette.typed = typed;
        let hunt = self.hunt();
        self.find_items();
        // The command that had led away is highlighted again.
        let leads = |i: &Item| matches!(i.go, Go::Into(l) | Go::With(l) if l == left);
        self.palette.at = self.palette.items.iter().position(leads).unwrap_or(0);
        Task::batch([
            take(FIELD),
            operation::move_cursor_to_end(FIELD),
            self.palette_reveal(),
            hunt,
        ])
    }
    fn palette_move(&mut self, by: isize, round: bool) -> Task<Msg> {
        let count = self.palette.items.len() as isize;
        if count == 0 {
            return Task::none();
        }
        let next = self.palette.at as isize + by;
        let next = if round {
            next.rem_euclid(count)
        } else {
            next.clamp(0, count - 1)
        };
        self.palette.at = next as usize;
        self.palette_reveal()
    }
    fn palette_run(&mut self, i: usize) -> Task<Msg> {
        let Some(item) = self.palette.items.get(i) else {
            return Task::none();
        };
        match item.go.clone() {
            Go::Not(_) => {
                self.palette.at = i;
                Task::none()
            }
            Go::Into(level) => {
                let from = self.palette.level;
                let typed = std::mem::take(&mut self.palette.typed);
                self.palette.way.push((from, typed));
                self.palette.remote_hunt = None;
                self.palette.level = level;
                self.find_items();
                let fetch = self.fetch_level();
                Task::batch([take(FIELD), self.palette_top(), fetch])
            }
            Go::With(level) => {
                let (from, typed) = (self.palette.level, self.palette.typed.clone());
                self.palette.way.push((from, typed));
                self.palette.remote_hunt = None;
                self.palette.level = level;
                let hunt = self.hunt();
                self.find_items();
                Task::batch([take(FIELD), self.palette_top(), hunt])
            }
            Go::Stay(msg) => Task::batch([take(FIELD), self.update(*msg)]),
            Go::Say(msg) => {
                self.close_popup();
                // The command may give the keyboard to a field of its own.
                focus().chain(self.update(*msg))
            }
        }
    }

    /// Asks for what the open list shows, when it is not at hand.
    fn fetch_level(&mut self) -> Task<Msg> {
        match self.palette.level {
            Level::Files => self.read_files(false),
            Level::Branches | Level::Merge => self.read_branches(),
            Level::Nested => self.read_nested(),
            _ => Task::none(),
        }
    }
    /// Reads the chats and projects anew.
    pub(crate) fn look_again(&mut self) {
        let chats = if self.current().ssh.is_some() {
            self.far_chats()
        } else {
            self.near_chats()
        };
        self.palette.chats = chats;
        self.palette.projects = self.places();
        self.palette.settings = self.setting_entries();
        self.refill()
    }
    /// Fills the list again and keeps the highlighted row.
    pub(crate) fn refill(&mut self) {
        let id = self
            .palette
            .items
            .get(self.palette.at)
            .map(|i| i.id.clone());
        self.find_items();
        let same = |i: &Item| Some(&i.id) == id.as_ref();
        if let Some(i) = self.palette.items.iter().position(same) {
            self.palette.at = i
        }
    }
    /// The chats of this computer, last used first. The one in view is among them:
    /// who looks for it should see that it is already open.
    fn near_chats(&self) -> Vec<Entry> {
        let rows = &self.library.rows;
        let current = self.current().id;
        let mut taken = vec![false; rows.len()];
        let mut found = Vec::new();
        let home = |chat: &huddlemux_core::chat::Chat| self.home_of(&chat.cwd).to_owned();
        for (t, record) in self
            .tabs
            .iter()
            .zip(self.tab_records())
            .filter(|(t, _)| t.ssh.is_none())
        {
            if let Some(i) = record {
                taken[i] = true;
            }
            let started = t.chat.id.is_some() || !t.docs.is_empty() || t.busy || t.waiting();
            if !started {
                continue;
            }
            let last = t.last_used().max(record.map(|i| rows[i].last));
            let last = last.unwrap_or_else(time::now);
            let go = Msg::Focus(t.id);
            let key = notes::key(&t.chat).unwrap_or_else(|| format!("tab:{}", t.id));
            found.push((
                last,
                chat_entry(
                    key,
                    &t.title,
                    (&t.chat, &home(&t.chat)),
                    go,
                    Some(t.id),
                    last,
                ),
            ))
        }
        for (i, r) in rows.iter().enumerate() {
            if !taken[i] {
                let go = Msg::Open(i);
                let home = home(&r.chat);
                let entry = chat_entry(r.key.clone(), &r.title, (&r.chat, &home), go, None, r.last);
                found.push((r.last, entry))
            }
        }
        found.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
        let away = |e: &mut Entry, last| {
            if matches!(e.item.end, End::Chat(Some(id), _) if id == current) {
                e.item.end = End::Here
            } else if self.notes.away(&e.item.id, last) {
                e.item.end = End::Text("Arşivde".into())
            }
        };
        let filed = found.into_iter().map(|(last, mut e)| {
            away(&mut e, last);
            let folder = self.notes.folder(&e.item.id).unwrap_or_default();
            let tint = crate::labels::name(self.notes.tint(&e.item.id));
            e.also(folder, 0.7)
                .also(tint, 0.6)
                .also(&crate::lang::say(tint), 0.6)
        });
        filed.collect()
    }
    /// The chats of another computer, those of the open project first.
    fn far_chats(&self) -> Vec<Entry> {
        let entry = |r: crate::ssh::Far| {
            let item = Item {
                id: format!("{:?}{}", r.msg, r.title),
                note: crate::view::short_name(r.conn).into(),
                end: match r.tab {
                    _ if r.current => End::Here,
                    Some(id) => End::Chat(Some(id), 0),
                    None => End::Nothing,
                },
                ..Item::say(Sign::Mark(r.conn.provider()), r.title, r.msg)
            };
            Entry::new(item).also(r.conn.label(), 0.4)
        };
        let other = |(folder, r): (String, crate::ssh::Far)| {
            let mut found = entry(r).also(&folder, 0.4);
            found.item.id += &folder;
            found.item.note = folder;
            found
        };
        let near = self.ssh_chats().into_iter().map(entry);
        let others = self.ssh_others().into_iter().map(other);
        near.chain(others).collect()
    }
    /// The folders that had a chat. A new one starts there.
    fn places(&self) -> Vec<Entry> {
        if self.current().ssh.is_some() {
            return Vec::new();
        }
        let place = |(dir, chats, _): (&std::path::Path, usize, i64)| {
            let up = above(dir);
            let go = Msg::Project(Some(dir.to_owned()));
            let item = Item {
                id: format!("dir:{}", dir.display()),
                note: up.clone(),
                end: match chats {
                    0 => End::Nothing,
                    n => End::Text(format!("{n} sohbet")),
                },
                ..Item::say(Sign::Icon("folder"), folder_name(dir), go)
            };
            Entry::new(item).also(&up, 0.2)
        };
        let known = self.known_projects().into_iter();
        let known = known.filter(|(dir, ..)| dir.is_absolute() && !free::is(dir));
        let mut all: Vec<_> = known.map(place).collect();
        let item = Item {
            id: "free".into(),
            note: free::NOTE.into(),
            ..Item::say(Sign::Icon("chat"), free::TITLE, free::Act::Begin.into())
        };
        all.push(Entry::new(item).also("klasörsüz genel hızlı soru", 0.4));
        all
    }

    /// Fills the list with what fits to the field.
    fn find_items(&mut self) {
        let typed = self.palette.typed.trim_start();
        let orders_only = typed.starts_with(ONLY_ORDERS);
        let query = Query::new(typed.trim_start_matches(ONLY_ORDERS));
        let (mut items, rest) = match self.palette.level {
            Level::All if orders_only => {
                let orders = self.orders();
                if query.is_empty() {
                    (headed(orders.into_iter().map(|(_, e)| e), "Komutlar"), 0)
                } else {
                    let orders: Vec<_> = orders.into_iter().map(|(_, e)| e).collect();
                    one_kind(&orders, &query, "Komutlar", MOST)
                }
            }
            Level::All if query.is_empty() => {
                let first = self.orders().into_iter().filter(|(first, _)| *first);
                let mut items = headed(first.map(|(_, e)| e), "Öneriler");
                let kept = |e: &&Entry| !matches!(e.item.end, End::Text(_) | End::Here);
                let chats = self.palette.chats.iter().filter(kept).take(RECENT);
                items.extend(headed(chats.cloned(), "Son sohbetler"));
                (items, 0)
            }
            Level::All => {
                let (mut items, rest) = self.everything(&query);
                if self.can_hunt(typed) {
                    items.push(Item {
                        id: "hunt".into(),
                        head: hunt::HEAD,
                        ..Item::new(
                            Sign::Icon("search"),
                            format!("“{}” geçen mesajları bul", typed.trim_end()),
                            Go::With(Level::Chats),
                        )
                    })
                }
                (items, rest)
            }
            Level::Chats if self.palette.hunts() => {
                let mut hits = self.hits();
                hits.extend(self.far_hits());
                let over = !self.palette.hunting();
                let most = if hits.is_empty() && over { MOST } else { NAMES };
                let chats = &self.palette.chats;
                let (mut items, rest) = one_kind(chats, &query, "Sohbetler", most);
                items.extend(hits);
                (items, rest)
            }
            Level::Files => self.file_items(typed),
            level => {
                let head = "";
                let entries = self.level_entries(level);
                // The first question of a long chat is wanted as well.
                let most = match level {
                    Level::Own => 4 * MOST,
                    Level::Filter => entries.len(),
                    _ => MOST,
                };
                let (mut items, rest) = if query.is_empty() {
                    let rest = entries.len().saturating_sub(most);
                    (headed(entries.into_iter().take(most), head), rest)
                } else {
                    one_kind(&entries, &query, head, most)
                };
                match level {
                    Level::Branches => items.extend(self.new_branch(typed)),
                    Level::Own => items.extend(self.older_own()),
                    _ => {}
                }
                (items, rest)
            }
        };
        if !orders_only {
            self.host_rows(&mut items);
            items.extend(self.hunt_behind());
        }
        self.palette.items = items;
        self.palette.rest = rest;
        // The first one that can be used, or the one in use of a short list. The chat
        // in view comes last: a press on it leads nowhere.
        let items = &self.palette.items;
        let on = items.iter().position(|i| i.end == End::On);
        let on = on.filter(|_| query.is_empty());
        let other = |i: &Item| i.can() && i.end != End::Here;
        let first = on.or_else(|| items.iter().position(other));
        let first = first.or_else(|| items.iter().position(Item::can));
        self.palette.at = first.unwrap_or(0)
    }
    fn level_entries(&self, level: Level) -> Vec<Entry> {
        match level {
            Level::All | Level::Files => Vec::new(),
            Level::Chats => self.palette.chats.clone(),
            Level::Filter => self
                .known_projects()
                .into_iter()
                .map(|(dir, _, _)| {
                    let item = Item {
                        id: format!("dir:{}", dir.display()),
                        note: above(dir),
                        end: if self.prefs.scope.as_deref() == Some(dir) {
                            End::On
                        } else {
                            End::Nothing
                        },
                        ..Item::say(
                            Sign::Icon("folder"),
                            folder_name(dir),
                            Msg::Only(Some(dir.to_owned())),
                        )
                    };
                    Entry::new(item).also(&dir.to_string_lossy(), 0.4)
                })
                .collect(),
            Level::Projects => {
                let mut all = self.palette.projects.clone();
                let sign = Sign::Icon("folder-plus");
                let other = Item::say(sign, "Başka bir klasör aç…", Msg::Choose);
                // Always among the rows that are shown.
                all.insert(all.len().min(MOST - 1), Entry::new(other));
                all
            }
            Level::Providers => self.provider_entries(),
            Level::Themes => self.theme_entries(),
            Level::Computers => self.computer_entries(),
            Level::Editors => self.editor_entries(),
            Level::Branches => self.branch_entries(),
            Level::Merge => self.merge_entries(),
            Level::Nested => self.nested_entries(),
            Level::Carry => self.carry_entries(),
            Level::Own => self.own_entries(),
            Level::Talks => self.talk_entries(),
        }
    }
    /// Commands, chats, projects and settings that fit, the best group on top.
    fn everything(&self, query: &Query) -> (Vec<Item>, usize) {
        let mut orders: Vec<_> = self.orders().into_iter().map(|(_, e)| e).collect();
        // What stands in the lists behind a command is found at once. One or
        // two letters fit too many of them.
        let deeper = query.letters() > 2;
        let providers = deeper.then(|| self.provider_entries());
        let themes = deeper.then(|| self.theme_entries());
        orders.extend(providers.into_iter().flatten().map(|mut e| {
            e.item.title = format!("{} ile yeni sohbet", e.item.title);
            e
        }));
        orders.extend(themes.into_iter().flatten().map(|mut e| {
            e.item.title = format!("Tema: {}", e.item.title);
            e.item.end = End::Nothing;
            e.also("tema görünüm renk", 0.6)
        }));
        let find = |guess| {
            let chats = search(&self.palette.chats, query, guess, CHATS, "Sohbetler");
            let most = if chats.is_some() { BESIDE } else { ALONE };
            let projects = &self.palette.projects;
            let settings = &self.palette.settings;
            let settings = if deeper { settings.as_slice() } else { &[] };
            [
                search(&orders, query, guess, most, "Komutlar"),
                chats,
                search(projects, query, guess, most, "Projede yeni sohbet"),
                search(settings, query, guess, most, "Ayarlar"),
            ]
        };
        let mut groups: Vec<_> = find(false).into_iter().flatten().collect();
        if groups.is_empty() {
            groups = find(true).into_iter().flatten().collect()
        }
        groups.sort_by(|a, b| b.best.total_cmp(&a.best));
        let rest = groups.iter().map(|g| g.rest).sum();
        (groups.into_iter().flat_map(|g| g.items).collect(), rest)
    }
}
fn headed(entries: impl Iterator<Item = Entry>, head: &'static str) -> Vec<Item> {
    entries.map(|e| Item { head, ..e.item }).collect()
}
fn one_kind(
    entries: &[Entry],
    query: &Query,
    head: &'static str,
    most: usize,
) -> (Vec<Item>, usize) {
    let found = search(entries, query, false, most, head);
    let found = found.or_else(|| search(entries, query, true, most, head));
    found.map_or((Vec::new(), 0), |g| (g.items, g.rest))
}
fn chat_entry(
    key: String,
    title: &str,
    (chat, home): (&huddlemux_core::chat::Chat, &std::path::Path),
    go: Msg,
    tab: Option<u64>,
    last: i64,
) -> Entry {
    let place = folder_name(home);
    let model = chat.model.as_deref().unwrap_or_default();
    let who = format!("{} {model}", chat.connection);
    // Providers name a session by letters and digits; its start finds it.
    let session = key.rsplit(':').next().unwrap_or_default().to_owned();
    let item = Item {
        id: key,
        note: place.clone(),
        end: End::Chat(tab, last),
        ..Item::say(Sign::Mark(chat.connection.provider()), title, go)
    };
    Entry::new(item)
        .also(&place, 0.5)
        .also(&who, 0.4)
        .also(&session, 0.3)
}
