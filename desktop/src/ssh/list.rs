//! The chats of a computer as the list shows them: by folder, the one that was used last
//! on top, in the folders as well as among them. Which of them is open changes nothing in
//! that: only a message of the user or of an assistant moves a row.
use super::{
    chats::{Event, Others, Row, Want},
    computers::folder,
    *,
};
use crate::{
    app::Popup,
    layout::{CARD, HEADER, Heights},
    navigation::entry,
    sidebar::{
        LAMP, LIST_TOP, Line, Standing, act::Act, chat_row, fold, heading, name_card, order::when,
    },
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::{editors::plain, time};
use iced::{
    Length::Fill,
    Padding,
    widget::{Column, container, space},
};
use std::{cmp::Reverse, collections::BTreeMap};

/// Room of the longest menu of a row.
const MENU_H: f32 = 420.;

/// A chat on another computer.
#[derive(Clone)]
pub struct Far {
    pub title: String,
    pub conn: Connection,
    pub tab: Option<u64>,
    /// It runs in a terminal over there.
    pub terminal: bool,
    pub current: bool,
    pub msg: Msg,
    /// The name of its session, empty as long as it has none.
    session: String,
    /// An assistant works on it over there.
    runs: bool,
    /// An answer has come to it that was not seen yet.
    news: bool,
    /// When it was used last. The lowest number where nobody has told.
    last: i64,
}
/// A chat of the list whose menu is open.
#[derive(Debug)]
pub struct Chosen {
    open: Msg,
    session: String,
    title: String,
    last: i64,
    key: Option<String>,
}
pub(super) type Shelves = Arc<ShelfList>;

/// The sorted chats and their visible order form one snapshot. Part indices
/// only point into this snapshot, never into a subsequent host response.
#[derive(Default)]
pub(super) struct ShelfList {
    shelves: Vec<Shelf>,
    sources: HashMap<String, Msg>,
    parts: Vec<Part>,
    heights: Heights,
}
impl std::ops::Deref for ShelfList {
    type Target = [Shelf];
    fn deref(&self) -> &[Shelf] {
        &self.shelves
    }
}
enum Part {
    Name(String),
    Empty,
    Away(usize),
    Chat(usize, usize),
}
impl Part {
    fn height(&self) -> f32 {
        if matches!(self, Self::Chat(..)) {
            CARD
        } else {
            HEADER
        }
    }
}

/// A folder of the computer with its chats.
pub(super) struct Shelf {
    name: String,
    dir: String,
    project: String,
    chats: Vec<Far>,
}
impl Shelf {
    /// One without a chat is the open one, where the next begins.
    fn newest(&self) -> i64 {
        self.chats.first().map_or(i64::MAX, |far| far.last)
    }
}
/// Keep the first directory and encounter order of each project, even when times tie.
#[derive(Default)]
struct Projects<'a> {
    shelves: Vec<Shelf>,
    index: HashMap<&'a str, usize>,
    names: HashMap<&'a str, usize>,
}
impl<'a> Projects<'a> {
    fn shelf(&mut self, project: &'a str, dir: &'a str) -> &mut Vec<Far> {
        let i = self.index.entry(project).or_insert_with(|| {
            let name = folder(dir);
            *self.names.entry(name).or_default() += 1;
            self.shelves.push(Shelf {
                name: name.to_owned(),
                dir: dir.to_owned(),
                project: project.to_owned(),
                chats: Vec::new(),
            });
            self.shelves.len() - 1
        });
        &mut self.shelves[*i].chats
    }
    fn sorted(mut self) -> Vec<Shelf> {
        for shelf in &mut self.shelves {
            shelf.chats.sort_by_key(|far| Reverse(far.last));
            // Folders with the same name are told apart by where they are.
            if self.names[shelf.name.as_str()] > 1 {
                let dir = shelf.dir.trim_end_matches(['/', '\\']);
                let above = dir.rfind(['/', '\\']).map_or("", |i| folder(&dir[..i]));
                if !above.is_empty() {
                    shelf.name.push_str(" · ");
                    shelf.name.push_str(above);
                }
            }
        }
        self.shelves.sort_by_key(|shelf| Reverse(shelf.newest()));
        self.shelves
    }
}
/// The part that the connections to one computer share in their names.
pub(crate) fn computer_of(space: &str) -> &str {
    computer(space)
}
pub(crate) fn far_name(name: &str) -> &str {
    if name.is_empty() { "uzak" } else { name }
}
fn computer(space: &str) -> &str {
    space.rsplit_once('#').map_or(space, |(id, _)| id)
}

/// Where the notes of this window keep a chat of another computer.
pub(crate) fn note_key(space: &str, conn: Connection, session: &str) -> Option<String> {
    (!session.is_empty()).then(|| format!("{}/{conn}:{session}", computer(space)))
}
/// Where the notes keep an open chat of another computer.
pub(crate) fn tab_key(t: &Tab) -> Option<String> {
    let space = &t.ssh.as_ref()?.space;
    note_key(space, t.chat.connection, t.chat.id.as_deref()?)
}
impl App {
    pub(crate) fn far_key(&self, t: &Tab) -> Option<String> {
        tab_key(t)
    }
    /// The names that the user gave stay, whatever the host calls its chats.
    pub(crate) fn far_names(&mut self) {
        for t in self.tabs.iter_mut().filter(|t| t.ssh.is_some()) {
            if let Some(s) = &mut t.ssh
                && let Some(link) = self.ssh.links.get(&s.space)
            {
                s.modes = link.knows("modes");
                s.frees = link.knows(huddlemux_core::mode::AGENTS);
                s.hears = link.keeps_crews();
                s.rules = link.knows(huddlemux_core::remote::bridge::RULES)
            }
            let key = tab_key(t);
            if let Some(name) = key.as_deref().and_then(|key| self.notes.name(key))
                && t.title != name
            {
                t.title = name.to_owned()
            }
        }
    }
    /// What opens the chat of the connected computer that the notes keep under this key.
    pub(crate) fn far_opens(&self, key: &str) -> Option<Msg> {
        let space = &self.current().ssh.as_ref()?.space;
        let shelves = self.shelves();
        shelves
            .iter()
            .flat_map(|shelf| &shelf.chats)
            .find(|far| note_key(space, far.conn, &far.session).as_deref() == Some(key))
            .map(|far| far.msg.clone())
            .or_else(|| shelves.sources.get(key).cloned())
    }
    /// Both are on the same computer.
    pub(crate) fn neighbours(&self, one: &Tab, two: &Tab) -> bool {
        let space = |t: &Tab| t.ssh.as_ref().map(|s| computer(&s.space).to_owned());
        space(one) == space(two)
    }
    /// The menu of a chat that is not open here.
    pub(crate) fn far_menu(&self, c: Ink) -> Column<'_, Msg> {
        let mut items = Column::new().spacing(2);
        let Some(chosen) = &self.ssh.chosen else {
            return items;
        };
        let was = crate::pair::Act::Far(chosen.open.clone().into(), chosen.session.clone());
        items = items.push(entry("aside", crate::pair::TITLE, was.into(), false, c));
        if let Some(key) = chosen.key.clone() {
            let name = Act::NameFar(key.clone(), chosen.title.clone()).into();
            items = items.push(entry("rename", "Yeniden adlandır", name, false, c));
            items = items.push(self.pin_row(None, key.clone(), c));
            items = items.push(if self.shelved(&key, chosen.last) {
                let msg = Act::BringBack(key.clone()).into();
                entry("restore", "Arşivden çıkar", msg, false, c)
            } else {
                let msg = Act::AwayFar(key.clone()).into();
                entry("archive", "Arşivle", msg, false, c)
            });
            let msg = crate::labels::Act::Key(key).into();
            items = items.push(entry("folder", crate::labels::TITLE, msg, false, c))
        }
        items
    }
    /// The chat stands in the list of the computer that is in view.
    pub(crate) fn on_shelf(&self, t: &Tab) -> bool {
        let space = |t: &Tab| t.ssh.as_ref().map(|s| s.space.clone());
        let (Some(own), Some(here)) = (space(t), space(self.current())) else {
            return false;
        };
        computer(&own) == computer(&here) && self.ssh.links.contains_key(&own)
    }
    /// What was said in this window since the computer was asked last counts too. A chat
    /// that was only opened has no turn, so that its age stays what the host has told.
    fn used(&self, tab: Option<&Tab>, told: Option<i64>, others: Option<&Others>) -> Option<i64> {
        let heard = others.map_or(i64::MIN, |o| o.at);
        let own = tab.filter(|t| t.turn > 0 || t.busy);
        let own = own.map(|t| t.last_used().unwrap_or_else(time::now));
        own.filter(|at| told.is_none() || *at > heard).max(told)
    }
    fn tab_row(&self, t: &Tab, last: i64) -> Far {
        Far {
            title: t.title.clone(),
            conn: t.chat.connection,
            tab: Some(t.id),
            terminal: t.ssh.as_ref().is_some_and(|s| !s.terminal.is_empty()),
            current: self.current().id == t.id,
            msg: Msg::Focus(t.id),
            session: t.listed_id().unwrap_or_default().to_owned(),
            runs: false,
            news: false,
            last,
        }
    }
    fn far_row(&self, r: &Row, others: &Others, space: &str) -> Far {
        let space = format!("{}#{}", computer(space), r.chat.project);
        let tab = self.tabs.iter().find(|t| r.chat.is(t, &space));
        let last = self.used(tab, Some(r.last), Some(others));
        let last = last.unwrap_or(r.last);
        let runs = r.runs;
        if let Some(t) = tab {
            return Far {
                terminal: r.terminal,
                runs,
                ..self.tab_row(t, last)
            };
        }
        Far {
            title: r.title.clone(),
            conn: r.chat.conn,
            tab: None,
            terminal: r.terminal,
            current: false,
            msg: message(Ui::Chats(Event::Open(r.chat.clone()))),
            session: r.chat.session.clone(),
            runs,
            news: others.news(r),
            last,
        }
    }
    /// The chats of the open project from its own list, which also has those that are
    /// too new for a log. It does not say when they were used, only in which order.
    fn near_rows<'a>(
        &self,
        link: &Link,
        space: &str,
        others: Option<&'a Others>,
    ) -> (Vec<Far>, HashSet<&'a Want>) {
        let told = others.map_or(&[][..], |o| &o.rows);
        let told = told.iter().filter(|r| r.chat.project == link.root);
        let told: HashMap<_, _> = told
            .map(|r| ((r.chat.conn, r.chat.session.as_str()), r))
            .collect();
        let mut matched = HashSet::new();
        let mut below = i64::MIN;
        let mut rows = Vec::with_capacity(link.rows.len());
        for r in link.rows.iter().rev() {
            let key = number(r, "key");
            let Some(conn) = provider(&get(r, "provider")) else {
                continue;
            };
            let session = get(r, "session");
            let here = |t: &&Tab| {
                let far = t.ssh.as_ref().filter(|s| s.space == space);
                let same = t.chat.connection == conn
                    && !session.is_empty()
                    && t.listed_id() == Some(&session);
                far.is_some_and(|s| s.key == key || same)
            };
            let known = told.get(&(conn, session.as_str())).copied();
            let tab = if known.is_none() {
                self.tabs.iter().find(here)
            } else {
                None
            };
            // Nothing was ever said in it, and it is not open here.
            if r["silent"] == true && known.is_none() && tab.is_none() {
                continue;
            }
            let terminal = !get(r, "terminal").is_empty();
            let mut far = match (known, tab) {
                (Some(row), _) => {
                    matched.insert(&row.chat);
                    self.far_row(row, others.expect("told"), space)
                }
                (None, Some(t)) => self.tab_row(t, below),
                (None, None) => Far {
                    title: get(r, "title"),
                    conn,
                    tab: None,
                    terminal,
                    current: false,
                    msg: message(Ui::Open(key)),
                    session,
                    runs: false,
                    news: false,
                    last: below,
                },
            };
            far.terminal |= terminal;
            if known.is_none() {
                far.last = self.used(tab, None, others).unwrap_or(below)
            }
            if far.tab.is_none() {
                far.msg = message(Ui::Open(key))
            }
            // One that was just written to does not lift those that nothing is known about.
            below = below.max(known.map_or(i64::MIN, |r| r.last));
            rows.push(far)
        }
        rows.reverse();
        (rows, matched)
    }
    /// Fast hash of everything that affects SSH sidebar shelves ordering/state.
    fn shelves_key(&self, link: &Link, own: &Target, others: Option<&Others>) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        own.space.hash(&mut h);
        self.current().id.hash(&mut h);
        link.root.hash(&mut h);
        link.dir.hash(&mut h);
        link.rows.hash(&mut h);
        // Each accepted host snapshot has a new sequence number, even in the same second.
        others.map(|o| (o.at, o.heard)).hash(&mut h);
        self.tabs.len().hash(&mut h);
        for t in &self.tabs {
            if let Some(remote) = &t.ssh {
                (
                    t.id,
                    t.turn,
                    t.busy,
                    t.fresh,
                    t.unread,
                    &t.title,
                    &remote.space,
                    remote.key,
                    remote.terminal.is_empty(),
                    t.chat.connection,
                    t.listed_id(),
                )
                    .hash(&mut h);
                t.last_used().hash(&mut h);
                t.continuation
                    .as_ref()
                    .and_then(|p| p.source.as_ref())
                    .hash(&mut h);
                t.docs.is_empty().hash(&mut h);
                t.draft.is_empty().hash(&mut h);
            }
        }
        self.prefs.pinned.hash(&mut h);
        // Initial notes may arrive after SSH, still at revision zero.
        self.ready.hash(&mut h);
        self.notes.revision().hash(&mut h);
        self.shelf.hash(&mut h);
        h.finish()
    }
    /// Every chat of the computer that is in view, by folder (cached across 60fps frames).
    fn shelves(&self) -> Shelves {
        let Some((link, own)) = self.ssh_link().zip(self.current().ssh.as_ref()) else {
            return Shelves::default();
        };
        let others = self.ssh.chats.of.get(&link.profile.id());
        let key = self.shelves_key(link, own, others);
        if let Some((cached_key, ref cached)) = *self.ssh.shelf_cache.borrow()
            && cached_key == key
        {
            return cached.clone();
        }
        let (near, matched) = self.near_rows(link, &own.space, others);
        let mut all = Projects::default();
        *all.shelf(&link.root, &link.dir) = near;
        if let Some(others) = others {
            for r in &others.rows {
                if r.chat.project == link.root && matched.contains(&r.chat) {
                    continue;
                }
                let far = self.far_row(r, others, &own.space);
                all.shelf(&r.chat.project, &r.dir).push(far)
            }
        }
        // What has begun in this window is in no list of the host yet.
        let listed = all
            .shelves
            .iter()
            .flat_map(|s| &s.chats)
            .filter_map(|far| far.tab);
        let listed: HashSet<_> = listed.collect();
        for t in self.tabs.iter().filter(|t| self.on_shelf(t)) {
            let s = t.ssh.as_ref().expect("on a shelf");
            let empty = t.docs.is_empty() && s.key == 0 && !t.busy && t.draft.is_empty();
            let link = &self.ssh.links[&s.space];
            if !empty && !listed.contains(&t.id) {
                let last = t.last_used().unwrap_or_else(time::now);
                all.shelf(&link.root, &link.dir).push(self.tab_row(t, last))
            }
        }
        let all = Arc::new(self.layout_shelves(all.sorted(), &own.space));
        *self.ssh.shelf_cache.borrow_mut() = Some((key, all.clone()));
        all
    }
    /// The chats of the open project.
    pub fn ssh_chats(&self) -> Vec<Far> {
        let Some(link) = self.ssh_link() else {
            return Vec::new();
        };
        self.shelves()
            .iter()
            .find(|shelf| shelf.project == link.root)
            .map(|shelf| shelf.chats.clone())
            .unwrap_or_default()
    }
    /// Those of the other folders for the search, each with the name of its folder.
    pub(crate) fn ssh_others(&self) -> Vec<(String, Far)> {
        let Some(link) = self.ssh_link() else {
            return Vec::new();
        };
        self.shelves()
            .iter()
            .filter(|shelf| shelf.project != link.root)
            .flat_map(|shelf| {
                let name = folder(&shelf.dir);
                shelf
                    .chats
                    .iter()
                    .map(move |far| (name.to_owned(), far.clone()))
            })
            .collect()
    }
    pub fn ssh_archive(&self, c: Ink) -> El<'_> {
        let Some(link) = self.ssh_link() else {
            return small("Bağlantı kapalı", c.muted);
        };
        let mut col = Column::new()
            .width(Fill)
            .padding(Padding::ZERO.right(crate::kit::SCROLL_LANE));
        let lines = self.elsewhere(c);
        let mut above = 0.;
        if !lines.is_empty() {
            above += CARD * lines.len() as f32 + HEADER;
            col = col.push(heading("Başka yerlerde", c));
            col = lines
                .into_iter()
                .fold(col, |col, line| col.push(chat_row(line, c)))
        }
        col = self.shelf_rows(col, link, above, c);
        let list = crate::kit::scroll(col.push(self.ssh_shelf(link, c)))
            .height(Fill)
            .on_scroll(|v| Msg::ArchiveScroll(v.absolute_offset().y));
        crate::smooth::smooth(list, self.moves())
    }
    /// Classify rows only when the shelf cache changes. Scrolling and status
    /// updates just look up the visible range and rebuild its widgets.
    fn layout_shelves(&self, mut shelves: Vec<Shelf>, own: &str) -> ShelfList {
        let keys = shelves
            .iter()
            .flat_map(|s| &s.chats)
            .filter_map(|far| {
                // One that is open or at work has no time of its own yet.
                let now = far.tab.is_some() || far.runs || far.terminal;
                let last = if now { i64::MAX } else { far.last };
                Some((note_key(own, far.conn, &far.session)?, last))
            })
            .collect::<Vec<_>>();
        let previous = self.handoff_sources(keys.iter().map(|(key, last)| (&**key, *last)));
        let mut sources = HashMap::new();
        let mut parts = Vec::new();
        let mut filed: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
        let mut normal = Vec::with_capacity(shelves.len());
        let mut away = Vec::new();
        let mut top = Vec::new();
        for (i, shelf) in shelves.iter_mut().enumerate() {
            shelf.chats.retain(|far| {
                if far.tab.is_none()
                    && !far.terminal
                    && !far.runs
                    && !far.news
                    && let Some(key) = note_key(own, far.conn, &far.session)
                    && previous.contains(key.as_str())
                {
                    // Keep "previous chat" working even when its row is folded.
                    sources.insert(key, far.msg.clone());
                    return false;
                }
                true
            });
            let mut lifted = false;
            let mut ordinary = Vec::with_capacity(shelf.chats.len());
            for (j, far) in shelf.chats.iter_mut().enumerate() {
                let key = note_key(own, far.conn, &far.session);
                let key = key.as_deref();
                if let Some(name) = key.and_then(|k| self.notes.name(k)) {
                    name.clone_into(&mut far.title);
                }
                let row = (i, j);
                let tab = far.tab.and_then(|id| self.tabs.iter().find(|t| t.id == id));
                if !far.current && key.is_some_and(|k| self.shelved(k, far.last)) {
                    away.push(row);
                } else if self.pinned_as(tab, key).is_some() {
                    top.push(row);
                    lifted = true;
                } else if let Some(folder) = key.and_then(|k| self.chat_folder(k)) {
                    filed.entry(folder).or_default().push(row);
                    lifted = true;
                } else {
                    ordinary.push(row);
                }
            }
            normal.push((i, lifted, ordinary));
        }
        // What is pinned stands over all folders, the newest first.
        top.sort_by_key(|&(i, j)| Reverse(shelves[i].chats[j].last));
        let top = (!top.is_empty()).then_some(("Sabitlenenler", top));
        let chat = |(i, j)| Part::Chat(i, j);
        for (name, chats) in top.into_iter().chain(filed) {
            parts.push(Part::Name(name.to_owned()));
            parts.extend(chats.into_iter().map(chat));
        }
        for (i, lifted, chats) in normal {
            parts.push(Part::Name(shelves[i].name.clone()));
            if chats.is_empty() && !lifted {
                parts.push(Part::Empty)
            }
            parts.extend(chats.into_iter().map(chat));
        }
        if !away.is_empty() {
            parts.push(Part::Away(away.len()));
            if self.shelf {
                parts.extend(away.into_iter().map(chat));
            }
        }
        let mut heights = Heights::default();
        heights.rebuild(parts.iter().map(Part::height));
        ShelfList {
            shelves,
            sources,
            parts,
            heights,
        }
    }
    /// Only the rows that are in view become widgets: there can be hundreds.
    fn shelf_rows<'a>(
        &'a self,
        mut col: Column<'a, Msg>,
        link: &'a Link,
        above: f32,
        c: Ink,
    ) -> Column<'a, Msg> {
        let own = &self.current().ssh.as_ref().expect("a link").space;
        let shelves = self.shelves();
        let offset = self.archive_offset - above;
        let (range, before, after) = shelves.heights.window(offset, self.height, false);
        let now = time::now();
        col = col.push(space().height(before));
        let mut y = LIST_TOP + above + before - self.archive_offset;
        for part in &shelves.parts[range] {
            let at = y;
            y += part.height();
            col = col.push(match part {
                Part::Name(name) => heading(name, c),
                Part::Away(n) => fold("Arşiv", *n, self.shelf, Act::Shelf.into(), c),
                Part::Empty => container(small("Bu projede henüz sohbet yok.", c.muted))
                    .padding([0, 9])
                    .height(HEADER)
                    .into(),
                Part::Chat(i, j) => {
                    let shelf = &shelves[*i];
                    let far = &shelf.chats[*j];
                    let naming = self.naming.as_ref().filter(|n| {
                        let key = note_key(own, far.conn, &far.session);
                        !n.here
                            && (n.tab.is_some() && n.tab == far.tab
                                || n.key.is_some() && n.key == key)
                    });
                    match naming {
                        Some(naming) => name_card(naming, far.conn.provider(), c),
                        None => chat_row(self.shelf_line(far, (&shelf.dir, at), link, now, c), c),
                    }
                }
            })
        }
        col.push(space().height(after))
    }
    fn shelf_line(&self, far: &Far, (dir, y): (&str, f32), link: &Link, now: i64, c: Ink) -> Line {
        let space = self.current().ssh.as_ref().map_or("", |s| &s.space);
        let key = note_key(space, far.conn, &far.session);
        let tab = far.tab.and_then(|id| self.tabs.iter().find(|t| t.id == id));
        let route = self.handoff_label(tab, key.as_deref(), far.conn);
        let tint = key.as_ref().map_or(0, |key| self.chat_tint(key));
        let y = y.min(self.height - MENU_H).max(12.) as u32;
        let pin = self.pin_act(tab, key.as_deref());
        let works = far.runs || tab.is_some_and(|t| t.busy || t.waiting());
        let put = key.clone().filter(|_| !works).map(|key| {
            match (self.shelved(&key, far.last), far.tab) {
                (true, _) => (true, Act::BringBack(key).into()),
                (_, Some(tab)) => {
                    let tab = Some(tab);
                    (
                        false,
                        Act::PutAway(crate::sidebar::act::Which { tab, row: None }).into(),
                    )
                }
                _ => (false, Act::AwayFar(key).into()),
            }
        });
        let menu = match far.tab {
            Some(id) => Msg::Popup(Some(Popup::Row(Some(id), None, y))),
            None => {
                let chosen = Chosen {
                    open: far.msg.clone(),
                    session: far.session.clone(),
                    title: far.title.clone(),
                    last: far.last,
                    key,
                };
                message(Ui::Menu(Arc::new(chosen), y))
            }
        };
        let opens = match (&far.msg, &self.ssh.chats.want) {
            (Msg::Ssh(ui), Some(want)) => {
                matches!(&**ui, Ui::Chats(Event::Open(chat)) if chat == want)
            }
            _ => false,
        };
        let state = tab.and_then(|t| t.standing(c)).unwrap_or_else(|| {
            if opens {
                Standing::plain("Açılıyor…", c)
            } else if far.runs {
                Standing::new(LAMP, "Çalışıyor", c.provider(far.conn.provider()))
            } else if far.news {
                Standing::new("check", "Yanıt hazır", c.success)
            } else if far.terminal {
                Standing::plain("Terminalde", c)
            } else if far.last == i64::MIN {
                Standing::plain("", c)
            } else {
                Standing::plain(when(far.last, now), c)
            }
        });
        Line {
            tint: crate::labels::tone(tint),
            provider: far.conn.provider(),
            picked: false,
            number: None,
            hint: format!(
                "{}\n{} · {}\n{}",
                far.title,
                far.conn,
                link.profile.name,
                plain(dir)
            ),
            title: far.title.clone(),
            place: route.unwrap_or_else(|| short_name(far.conn).into()),
            apart: false,
            state,
            fresh: far.news || tab.is_some_and(Tab::calls),
            current: far.current,
            open: far.msg.clone(),
            pin,
            shelf: put,
            menu: Some(menu),
        }
    }
}

#[cfg(test)]
mod tests;
