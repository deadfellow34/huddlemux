//! How the list of a computer is laid out: what goes on there or waits for the user on top,
//! then what is pinned, the folders of the user and the projects, which fold like those of
//! this computer. One snapshot holds for the drawing, for the keys and for the way to the
//! next chat, so that all of them follow the order that is seen.
use super::{chats::Row, list::*, *};
use crate::{
    layout::{CARD, HEADER, Heights},
    permit::Want,
    sidebar::{
        LAMP, Standing,
        live::{Who, same},
        order,
    },
    stand::{Crew, Stand, job_words},
    theme::Ink,
    waiting::{Row as Waiting, Said},
};
use huddlemux_core::{model::Provider, time};
use std::{cmp::Reverse, collections::BTreeMap};

/// So many chats of a project stand in the list until the user asks for all.
const FEW: usize = 5;
/// After so many tries, half a minute, a lost connection is no short break any more.
const BREAK: u8 = 3;

/// What goes on in a chat on the other computer, as that computer tells it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct There {
    pub waits: Option<Want>,
    /// An assistant works on it over there.
    pub runs: bool,
    pub agents: usize,
    /// Commands go on beside an answer that can be read already.
    pub jobs: usize,
    /// Since when it runs, by the clock of that computer.
    pub since: Option<i64>,
    /// It broke off, or an answer has come to it, and nobody has seen that yet.
    pub failed: bool,
    pub news: bool,
}
impl There {
    pub fn of(r: &Row, others: &chats::Others) -> Self {
        Self {
            waits: r.waits.and_then(crate::stand::want),
            runs: r.runs,
            agents: r.agents,
            jobs: r.jobs,
            since: r.since,
            failed: others.failed(r),
            news: others.news(r),
        }
    }
    /// Nobody has heard from that computer for a while. What had ended is still true.
    pub fn unheard(self) -> Self {
        Self {
            failed: self.failed,
            news: self.news,
            ..Self::default()
        }
    }
    pub fn works(self) -> bool {
        self.waits.is_some() || self.runs || self.agents > 0 || self.jobs > 0
    }
    /// It has something for the user.
    pub fn calls(self) -> bool {
        self.waits.is_some() || self.failed || self.news
    }
    fn seconds(self) -> i64 {
        self.since.map_or(0, |at| (time::now() - at).max(0))
    }
    /// A chat with a tab says itself how it stands. Only what somebody else does in it is
    /// known there first.
    fn stand(self, tab: Option<&Tab>) -> Option<Stand> {
        tab.and_then(Tab::how).or(match () {
            _ if self.waits.is_some() => Some(Stand::Waits),
            _ if self.runs || self.agents > 0 => Some(Stand::Runs),
            _ if tab.is_some() => None,
            _ if self.failed => Some(Stand::Failed),
            _ if self.news => Some(Stand::Ready),
            _ if self.jobs > 0 => Some(Stand::Runs),
            _ => None,
        })
    }
    /// What the list says of them, when nothing else goes on.
    fn job_words(self) -> Option<String> {
        let more = self.waits.is_some() || self.runs || self.agents > 0 || self.failed;
        job_words(if more { 0 } else { self.jobs }, self.news)
    }
    pub fn standing(self, tab: bool, provider: Provider, c: Ink) -> Option<Standing> {
        let tone = c.provider(provider);
        if let Some(want) = self.waits {
            return Some(Standing::new(want.sign(), want.state(), c.gold));
        }
        if self.runs {
            let words = match self.seconds() {
                0..60 => "Çalışıyor".into(),
                secs => format!("Çalışıyor {}", time::age(secs)),
            };
            return Some(Standing::new(LAMP, words, tone));
        }
        if self.agents > 0 {
            let crew = Crew {
                agents: self.agents,
                seconds: self.seconds() as u64,
                apart: 0,
            };
            return Some(crew.standing(provider, c));
        }
        if let Some(words) = self.job_words().filter(|_| !tab) {
            return Some(match self.news {
                true => Standing::new("check", words, c.success),
                false => Standing::new(LAMP, words, tone),
            });
        }
        match (tab, self.failed, self.news) {
            (false, true, _) => Some(Standing::new("warn", "Hata", c.red)),
            (false, _, true) => Some(Standing::new("check", "Yanıt hazır", c.success)),
            _ => None,
        }
    }
}

/// The sorted chats and their visible order form one snapshot. Part indices
/// only point into this snapshot, never into a subsequent host response.
#[derive(Default)]
pub(super) struct ShelfList {
    pub shelves: Vec<Shelf>,
    pub sources: HashMap<String, Msg>,
    pub parts: Vec<Part>,
    pub heights: Heights,
    /// Those of "Etkin", with how they stand.
    pub calls: Vec<(Stand, Place)>,
}
/// A chat by its shelf and its place in it.
pub(super) type Place = (usize, usize);
impl std::ops::Deref for ShelfList {
    type Target = [Shelf];
    fn deref(&self) -> &[Shelf] {
        &self.shelves
    }
}
impl ShelfList {
    pub fn far(&self, (i, j): Place) -> &Far {
        &self.shelves[i].chats[j]
    }
    /// The chats in the order in which they are seen.
    pub fn seen(&self) -> impl Iterator<Item = &Far> {
        self.parts.iter().filter_map(|part| match part {
            Part::Chat(i, j) => Some(self.far((*i, *j))),
            _ => None,
        })
    }
}
pub(super) enum Part {
    Name(&'static str),
    /// A folder of the user: its name, how many chats, and whether it is open.
    Made(String, usize, bool),
    /// A project, by its shelf.
    Project(usize, usize, bool),
    /// So many more chats of the project of this shelf.
    More(usize, usize),
    Empty,
    Away(usize),
    Chat(usize, usize),
}
impl Part {
    pub fn height(&self) -> f32 {
        if matches!(self, Self::Chat(..)) {
            CARD
        } else {
            HEADER
        }
    }
}
/// Under this name the settings keep that a project of a computer is folded.
pub(super) fn fold_key(space: &str, project: &str) -> PathBuf {
    PathBuf::from(format!("{FOLD}{}#{project}", computer_of(space)))
}
const FOLD: &str = "ssh:";
/// Whether a folded project of the settings is one of another computer.
pub(crate) fn folds(dir: &std::path::Path) -> bool {
    dir.to_str().is_some_and(|dir| dir.starts_with(FOLD))
}
/// Where each chat stands.
#[derive(Default)]
struct Sorted<'a> {
    calls: Vec<(Stand, usize, Place)>,
    top: Vec<Place>,
    made: BTreeMap<&'a str, Vec<Place>>,
    /// Each project, and whether some of its chats stand elsewhere.
    projects: Vec<(usize, bool, Vec<Place>)>,
    away: Vec<Place>,
}

impl App {
    /// Classify rows only when the shelf cache changes. Scrolling and status
    /// updates just look up the visible range and rebuild its widgets.
    pub(super) fn layout_shelves(&self, mut shelves: Vec<Shelf>, own: &str) -> ShelfList {
        let sources = self.drop_sources(&mut shelves, own);
        for far in shelves.iter_mut().flat_map(|s| &mut s.chats) {
            let key = note_key(own, far.conn, &far.session);
            if let Some(name) = key.and_then(|k| self.notes.name(&k).map(str::to_owned)) {
                far.title = name
            }
        }
        let keys: Vec<Vec<Option<String>>> = shelves
            .iter()
            .map(|s| {
                let key = |far: &Far| note_key(own, far.conn, &far.session);
                s.chats.iter().map(key).collect()
            })
            .collect();
        let mut sorted = self.sort_shelves(&shelves, &keys);
        // Who waits comes first, and rows do not trade places while several answers run.
        sorted.calls.sort_by_key(|(stand, rank, _)| (*stand, *rank));
        let far = |(i, j): Place| &shelves[i].chats[j];
        sorted.top.sort_by_key(|&at| Reverse(far(at).last));
        let parts = self.shelf_parts(&shelves, &sorted, own);
        let mut heights = Heights::default();
        heights.rebuild(parts.iter().map(Part::height));
        let calls = sorted.calls.into_iter();
        ShelfList {
            calls: calls.map(|(stand, _, at)| (stand, at)).collect(),
            shelves,
            sources,
            parts,
            heights,
        }
    }
    /// A chat that goes on in another one has no row of its own. Its place is kept, so that
    /// the way back to it works.
    fn drop_sources(&self, shelves: &mut [Shelf], own: &str) -> HashMap<String, Msg> {
        let keys = shelves
            .iter()
            .flat_map(|s| &s.chats)
            .filter_map(|far| {
                // One that is open or at work has no time of its own yet.
                let now = far.tab.is_some() || far.there.works() || far.terminal;
                let last = if now { i64::MAX } else { far.last };
                Some((note_key(own, far.conn, &far.session)?, last))
            })
            .collect::<Vec<_>>();
        let previous = self.handoff_sources(keys.iter().map(|(key, last)| (&**key, *last)));
        let mut sources = HashMap::new();
        for shelf in shelves {
            shelf.chats.retain(|far| {
                let idle = far.tab.is_none() && !far.terminal && far.there.stand(None).is_none();
                let key = note_key(own, far.conn, &far.session).filter(|_| idle);
                match key.filter(|key| previous.contains(key.as_str())) {
                    Some(key) => {
                        sources.insert(key, far.msg.clone());
                        false
                    }
                    None => true,
                }
            })
        }
        sources
    }
    fn sort_shelves<'a>(
        &'a self,
        shelves: &[Shelf],
        keys: &'a [Vec<Option<String>>],
    ) -> Sorted<'a> {
        let mut sorted = Sorted::default();
        let mut who: Vec<Who> = Vec::new();
        for (i, shelf) in shelves.iter().enumerate() {
            let (mut lifted, mut ordinary) = (false, Vec::new());
            for (j, far) in shelf.chats.iter().enumerate() {
                let (at, key) = ((i, j), keys[i][j].as_deref());
                let tab = far.tab.and_then(|id| self.tabs.iter().find(|t| t.id == id));
                let me: Who = (far.tab, key.map(str::to_owned));
                let stand = far.there.stand(tab);
                // A press on a chat moves no row: it stays until another one is opened.
                let stood = self.ssh.stood.borrow();
                let stood = stood.iter().find(|(old, _)| far.current && same(old, &me));
                if let Some(stand) = stand.or(stood.map(|(_, stand)| *stand)) {
                    sorted.calls.push((stand, 0, at));
                    who.push(me);
                    lifted = true
                } else if !far.current && key.is_some_and(|k| self.shelved(k, far.last)) {
                    sorted.away.push(at)
                } else if self.pinned_as(tab, key).is_some() {
                    sorted.top.push(at);
                    lifted = true
                } else if let Some(folder) = key.and_then(|k| self.chat_folder(k)) {
                    sorted.made.entry(folder).or_default().push(at);
                    lifted = true
                } else {
                    ordinary.push(at)
                }
            }
            sorted.projects.push((i, lifted, ordinary))
        }
        let stands = sorted.calls.iter().map(|(stand, ..)| *stand);
        *self.ssh.stood.borrow_mut() = who.iter().cloned().zip(stands).collect();
        let ranks = self.ssh.ranks.borrow_mut().of(&who);
        for (call, rank) in sorted.calls.iter_mut().zip(ranks) {
            call.1 = rank
        }
        sorted
    }
    fn shelf_parts(&self, shelves: &[Shelf], sorted: &Sorted<'_>, own: &str) -> Vec<Part> {
        let mut parts = Vec::new();
        let chat = |&(i, j): &Place| Part::Chat(i, j);
        if !sorted.calls.is_empty() {
            parts.push(Part::Name(order::Section::Active.title()));
            parts.extend(sorted.calls.iter().map(|(_, _, at)| chat(at)))
        }
        if !sorted.top.is_empty() {
            parts.push(Part::Name(order::Section::Pinned.title()));
            parts.extend(sorted.top.iter().map(chat))
        }
        for (name, chats) in &sorted.made {
            let open = !self.prefs.closed.iter().any(|closed| closed == name);
            parts.push(Part::Made((*name).to_owned(), chats.len(), open));
            if open {
                parts.extend(chats.iter().map(chat))
            }
        }
        for (i, lifted, chats) in &sorted.projects {
            let key = fold_key(own, &shelves[*i].project);
            let is = |all: &[PathBuf]| all.contains(&key);
            let open = !is(&self.prefs.folded);
            parts.push(Part::Project(*i, chats.len(), open));
            if !open {
                continue;
            }
            if chats.is_empty() && !lifted {
                parts.push(Part::Empty)
            }
            // A line that stands for one chat takes no less room than the chat.
            let few = match is(&self.whole) || chats.len() <= FEW + 1 {
                true => chats.len(),
                false => FEW,
            };
            parts.extend(chats[..few].iter().map(chat));
            if few < chats.len() {
                parts.push(Part::More(*i, chats.len() - few))
            }
        }
        if !sorted.away.is_empty() {
            parts.push(Part::Away(sorted.away.len()));
            if self.shelf {
                parts.extend(sorted.away.iter().map(chat))
            }
        }
        parts
    }
    /// Everything besides the chats themselves that changes the layout.
    pub(super) fn layout_key(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.prefs.folded.hash(h);
        self.prefs.closed.hash(h);
        self.whole.hash(h);
        self.far_unheard().hash(h);
        for t in self.tabs.iter().filter(|t| t.ssh.is_some()) {
            t.how().hash(h)
        }
    }
    /// The computer in view has not answered for more than a short break, or the user has
    /// closed the connection. What it said last of its chats that run is not true for long.
    pub(super) fn far_unheard(&self) -> bool {
        self.ssh_link().is_some_and(|link| {
            let tries = self.ssh.auto_retries.get(&link.profile.id());
            link.pipe.closed() && tries.is_none_or(|(n, _)| *n > BREAK)
        })
    }
    /// What the digit `n` leads to in the list of the computer in view.
    pub(crate) fn far_nth(&self, n: usize) -> Option<Msg> {
        let shelves = self.shelves();
        shelves.seen().nth(n).map(|far| far.msg.clone())
    }
    /// The chats of the computer in view that say something which no tab says.
    pub(crate) fn far_said(&self) -> Vec<Said> {
        let Some(link) = self.ssh_link() else {
            return Vec::new();
        };
        let shelves = self.shelves();
        let calls = shelves.calls.iter().filter_map(|&(_, at)| {
            let far = shelves.far(at);
            let tab = far.tab.and_then(|id| self.tabs.iter().find(|t| t.id == id));
            if tab.is_some_and(|t| t.how().is_some()) {
                return None;
            }
            let stand = far.there.stand(tab)?;
            let shelf = &shelves.shelves[at.0];
            let own = format!("{}#{}", link.profile.id(), shelf.project);
            let row = Waiting {
                key: format!("far:{}:{:?}:{}", shelf.project, far.conn, far.session),
                chat: note_key(&own, far.conn, &far.session).unwrap_or_default(),
                stand,
                want: far.there.waits,
                state: far.there.job_words().unwrap_or_default(),
                agents: if far.there.runs { 0 } else { far.there.agents },
                since: far.there.since,
                title: far.title.clone(),
                project: shelf.name.clone(),
                place: link.profile.name.clone(),
                provider: far.conn.provider(),
            };
            let open = far.msg.clone();
            Some(Said { row, open })
        });
        calls.collect()
    }
    /// The next chat of that computer that has something for the user: the one below the
    /// open one, round the end of the list, and those that wait before those that are done.
    pub(crate) fn next_far(&self) -> Option<Msg> {
        let shelves = self.shelves();
        let calls: Vec<_> = shelves.calls.iter().collect();
        let here = calls.iter().position(|(_, at)| shelves.far(*at).current);
        let (before, after) = calls.split_at(here.map_or(0, |at| at + 1));
        let round = after.iter().chain(before);
        let round = round.filter(|(stand, at)| *stand != Stand::Runs && !shelves.far(*at).current);
        let kind = |stand: Stand| stand != Stand::Waits;
        let first = round.min_by_key(|(stand, _)| kind(*stand))?;
        Some(shelves.far(first.1).msg.clone())
    }
}

#[cfg(test)]
mod tests;
