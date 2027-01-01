//! The chats of all open folders of a computer. A press on one of another folder opens its
//! project in this window first: a connection is always about one project.
use super::*;
use crate::{
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::{remote::bridge::chats::FEATURE, stands::Mood, time};
use iced::{
    Length::Fill,
    widget::{Column, container},
};

mod reach;

/// More rows and folders than any host sends.
const ROWS: usize = 1000;
const FOLDERS: usize = 256;
/// So long after an answer the list is asked for again.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(5);
/// If a chat-list request gets stuck (e.g. sleep/wake drop), recover after this long.
const STALE_ASK: std::time::Duration = std::time::Duration::from_secs(120);
const GONE: &str =
    "Bu klasör orada artık açık değil. Orada, klasörde huddlemux remote allow çalıştır.";
pub(super) const UNLISTED: &str = "Bu sohbet artık listede yok. Sohbetleri yenileyip yeniden dene.";

/// A chat by what stays the same from one connection to the next.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Want {
    pub(super) project: String,
    pub(super) conn: Connection,
    pub(super) session: String,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub chat: Want,
    pub dir: String,
    pub title: String,
    pub last: i64,
    pub terminal: bool,
    /// An assistant works on it.
    pub runs: bool,
    /// It stands on top of the lists there, or was put away there.
    pub pin: bool,
    pub away: bool,
    /// Colour label (0..=6) and folder synced from the remote host.
    pub tint: u8,
    pub folder: String,
    /// What it waits for there, and when it broke off.
    pub waits: Option<Mood>,
    failed: Option<i64>,
    /// Sub-agents at work, and since when it runs.
    pub agents: usize,
    /// Commands that go on after the answer and come to an end.
    pub jobs: usize,
    pub since: Option<i64>,
    /// When its last answer was complete, if that was not long ago.
    answered: Option<i64>,
}
impl Want {
    /// The tab has this chat open.
    pub(super) fn is(&self, t: &Tab, space: &str) -> bool {
        let there = t.ssh.as_ref().is_some_and(|s| s.space == space);
        there && t.chat.connection == self.conn && t.listed_id() == Some(&self.session)
    }
}
/// What one computer has told.
#[derive(Default)]
pub(super) struct Others {
    pub rows: Vec<Row>,
    /// Every open project there with its folder, also one without a chat.
    pub projects: Vec<(String, String)>,
    /// Index into the current snapshot. Marks may change in place between snapshots.
    by_key: HashMap<String, usize>,
    cache: crate::fast_cache::ChatCache,
    /// When they were told, by the clock of this computer.
    pub at: i64,
    /// The answers that were seen, or were there before anybody looked.
    seen: HashMap<Want, i64>,
    /// The last answers of the tabs with a chat of it.
    own: HashMap<Want, reach::Own>,
    /// Older ones were left out.
    more: bool,
    /// How often it was asked, and which of the questions was answered last.
    pub asked: u64,
    pub(super) heard: u64,
    pub since: Option<Instant>,
    failed: bool,
    /// The version of an Ortak that cannot tell.
    old: Option<String>,
}
#[derive(Default)]
pub struct Chats {
    pub(super) of: HashMap<String, Others>,
    /// The chat that is being opened, and the tab and page where it was pressed.
    pub(super) want: Option<Want>,
    pub(super) result_ticket: Option<String>,
    pub(super) from: Option<(u64, Page)>,
    /// A chat that was found by its messages, and the words. They are shown when it is open.
    pub(super) words: Option<(Want, String)>,
}
/// Why a project did not open.
#[derive(Clone)]
pub enum Miss {
    /// The computer was not reached.
    Way(String),
    Project(String),
}
#[derive(Clone)]
pub enum Event {
    Cached(String, Option<Value>),
    /// The answer of a computer to one of the questions.
    Listed(String, u64, Result<Value, String>),
    Open(Want),
    /// The project of the wanted chat, on a connection of its own.
    Arrived(u64, Result<(Arc<Pipe>, Value, Value), Miss>),
    /// Its project was connected already. This is its list as it is now.
    Found(u64, String, Result<Value, String>),
    /// A chat that was found by these words in its messages.
    Hit(Want, String),
    /// The list of a project did not have the wanted chat. This is the answer about it.
    Sought(u64, String, Result<Value, String>),
}

impl Others {
    /// An answer has come to the chat that nobody has seen yet.
    pub fn news(&self, r: &Row) -> bool {
        let seen = self.seen.get(&r.chat).copied().unwrap_or(i64::MIN);
        !r.runs && r.answered.is_some_and(|at| at > seen)
    }
    /// It broke off, and nobody has seen that yet.
    pub fn failed(&self, r: &Row) -> bool {
        let seen = self.seen.get(&r.chat).copied().unwrap_or(i64::MIN);
        !r.runs && r.failed.is_some_and(|at| at > seen)
    }
    /// Takes what was told.
    fn hear(&mut self, v: &Value) {
        let rows = read(v);
        if self.rows != rows {
            self.by_key.clear();
            for (index, row) in rows.iter().enumerate() {
                let key = crate::notes::key_of(row.chat.conn, &row.chat.session);
                self.by_key.entry(key).or_insert(index);
            }
            self.rows = rows;
        }
        self.projects = projects(v);
        self.more = v["more"] == true;
        let first = self.at == 0;
        self.at = time::now();
        for r in self.rows.iter().filter(|_| first) {
            if let Some(at) = r.answered.max(r.failed) {
                self.seen.insert(r.chat.clone(), at);
            }
        }
    }
}
impl State {
    /// The user goes on with something else: no chat may come over it later.
    pub(crate) fn stay(&mut self) {
        if self.chats.want.is_some() {
            self.abort()
        }
    }
    /// Nothing may be written on this computer any more without a new word of the user.
    pub(super) fn revoke(&mut self, id: &str) {
        let own = |space: &String| space.rsplit_once('#').is_some_and(|(of, _)| of == id);
        self.granted.retain(|space| !own(space))
    }
}
/// Whether the Ortak over there knows about more than one project.
pub(super) fn tells(hello: &Value) -> bool {
    items(&hello["features"]).iter().any(|f| f == FEATURE)
}
pub(super) fn version(hello: &Value) -> String {
    get(hello, "version").chars().take(24).collect()
}
fn projects(v: &Value) -> Vec<(String, String)> {
    let all = items(&v["projects"]).iter().take(FOLDERS);
    let all = all.map(|p| (get(p, "id"), get(p, "dir")));
    all.filter(|(id, dir)| safe_id(id) && !dir.is_empty())
        .collect()
}
fn read(v: &Value) -> Vec<Row> {
    let dirs: HashMap<_, _> = projects(v).into_iter().collect();
    let row = |r: &Value| {
        let project = get(r, "project");
        Some(Row {
            dir: dirs.get(&project)?.clone(),
            chat: Want {
                project,
                conn: provider(&get(r, "provider"))?,
                session: Some(get(r, "session")).filter(|id| safe_id(id))?,
            },
            title: get(r, "title").chars().take(240).collect(),
            last: r["last"].as_i64()?,
            terminal: r["terminal"] == true,
            runs: r["runs"] == true,
            pin: r["pin"] == true,
            away: r["away"] == true,
            tint: (r["tint"].as_u64().unwrap_or(0) as u8).min(6),
            folder: get(r, "folder").chars().take(80).collect(),
            waits: Mood::parse(&get(r, "waits")).filter(|mood| mood.waits()),
            failed: r["failed"].as_i64(),
            agents: r["agents"].as_u64().unwrap_or(0).min(999) as usize,
            jobs: r["jobs"].as_u64().unwrap_or(0).min(999) as usize,
            since: r["since"].as_i64(),
            answered: r["answered"].as_i64(),
        })
    };
    let rows = items(&v["rows"]).iter().take(ROWS);
    rows.filter_map(row).collect()
}
/// Connects to a project. A closed one is told apart from a computer that is away.
pub(super) fn reach(p: &Profile, stop: Cancel) -> Result<(Arc<Pipe>, Value, Value), Miss> {
    let (pipe, hello) = Pipe::connect(p, stop).map_err(Miss::Way)?;
    if !items(&hello["projects"]).iter().any(|x| x["id"] == p.last) {
        return Err(Miss::Project(GONE.into()));
    }
    let ask = json!({"op":"select","project":p.last});
    let (_, data) = pipe.exchange(ask).map_err(Miss::Project)?;
    Ok((pipe, hello, data))
}

impl App {
    /// Asks a computer for the chats of all its open folders. It answers one question
    /// after the other, so this is asked when nothing else is waited for.
    pub(super) fn ssh_look(&mut self, space: &str) -> Task<Msg> {
        let links = &self.ssh.links;
        let Some(own) = links.get(space) else {
            return Task::none();
        };
        let id = own.profile.id();
        // One that is older than the Ortak over there cannot tell. Another one may.
        let able = |l: &&Link| l.tells && !l.pipe.closed() && l.profile.id() == id;
        let link = std::iter::once(own).chain(links.values()).find(able);
        let Some(pipe) = link.map(|l| l.pipe.clone()) else {
            return Task::none();
        };
        let Some(others) = self.ssh.chats.of.get_mut(&id) else {
            return Task::none();
        };
        others.asked += 1;
        others.since = Some(Instant::now());
        let n = others.asked;
        blocking(
            move || pipe.exchange(json!({"op":FEATURE})).map(|(_, v)| v),
            move |r| message(Ui::Chats(Event::Listed(id.clone(), n, r))),
        )
    }
    /// Asks again from time to time, while the connection has nothing else to do: what is
    /// written in a terminal over there moves the list as well.
    pub(super) fn ssh_look_again(&mut self) -> Task<Msg> {
        let Some((link, own)) = self.ssh_link().zip(self.current().ssh.as_ref()) else {
            return Task::none();
        };
        if !link.tells || link.pipe.closed() || Arc::strong_count(&link.pipe) > 1 {
            return Task::none();
        }
        let host_id = link.profile.id();
        let space = own.space.clone();
        let wait = if self.focused { AGAIN } else { 4 * AGAIN };
        let due = if let Some(o) = self.ssh.chats.of.get_mut(&host_id) {
            if o.asked != o.heard && o.since.is_some_and(|since| since.elapsed() >= STALE_ASK) {
                o.heard = o.asked;
            }
            o.asked == o.heard && o.since.is_none_or(|since| since.elapsed() >= wait)
        } else {
            false
        };
        if !due {
            return Task::none();
        }
        self.ssh_look(&space)
    }
    /// Immediately syncs SSH chat lists, wakes live follow on the active SSH chat, and
    /// resets sleep-exhausted auto-reconnect backoff when the window regains focus.
    pub(crate) fn ssh_sync_now(&mut self) -> Task<Msg> {
        let has_ssh = !self.ssh.links.is_empty() || self.tabs.iter().any(|t| t.ssh.is_some());
        if !has_ssh {
            return Task::none();
        }
        let any_lost = self.ssh.links.values().any(|l| l.pipe.closed())
            || self
                .tabs
                .iter()
                .any(|t| t.ssh.as_ref().is_some_and(|s| s.lost));
        if any_lost && !self.ssh.testing {
            // What only the user can mend, such as a changed key, is not tried again.
            let ssh = &mut self.ssh;
            ssh.auto_retries.retain(|_, (n, _)| *n == super::GIVEN_UP);
            let given_up = |id: &String| ssh.auto_retries.contains_key(id);
            ssh.retry_errors.retain(|id, _| given_up(id));
            if self.ssh.flaw.is_none() && self.ssh.retry_errors.is_empty() {
                self.ssh.settle();
            }
        }
        let mut tasks = Vec::new();
        let mut seen_hosts = std::collections::HashSet::new();
        let spaces: Vec<(String, String)> = self
            .ssh
            .links
            .iter()
            .filter(|(_, l)| l.tells && !l.pipe.closed() && Arc::strong_count(&l.pipe) == 1)
            .map(|(space, l)| (space.clone(), l.profile.id()))
            .collect();
        for (space, host_id) in spaces {
            if !seen_hosts.insert(host_id.clone()) {
                continue;
            }
            let entry = self.ssh.chats.of.entry(host_id).or_default();
            if entry.asked != entry.heard
                && entry
                    .since
                    .is_some_and(|s| s.elapsed() >= std::time::Duration::from_secs(15))
            {
                entry.heard = entry.asked;
            }
            if entry.asked == entry.heard {
                tasks.push(self.ssh_look(&space));
            }
        }
        let current_id = self.current().id;
        tasks.push(self.ssh_wake_tab(current_id));
        tasks.push(self.ssh_pulse());
        Task::batch(tasks)
    }
    /// The connection to the computer of this chat, and the chat as that computer calls it.
    /// None where its Ortak keeps no pins: then this window does.
    fn marker(&self, key: &str) -> Option<(Arc<Pipe>, String, Connection, String)> {
        let (id, own) = key.rsplit_once('/')?;
        let (name, session) = own.split_once(':')?;
        let conn = *Connection::ALL.iter().find(|c| c.to_string() == name)?;
        let able = |l: &&Link| {
            l.profile.id() == id && !l.pipe.closed() && l.knows(huddlemux_core::marks::FEATURE)
        };
        let link = self.ssh.links.values().find(able)?;
        Some((link.pipe.clone(), id.to_owned(), conn, session.to_owned()))
    }
    pub(crate) fn marks_there(&self, key: &str) -> bool {
        self.marker(key).is_some()
    }
    /// The other computer keeps a mark of this chat, and nobody can change it there now.
    pub(crate) fn marked_out_of_reach(&self, key: &str) -> bool {
        self.told(key).is_some_and(|r| r.pin || r.away) && !self.marks_there(key)
    }
    fn told(&self, key: &str) -> Option<&Row> {
        let (id, own) = key.rsplit_once('/')?;
        let host = self.ssh.chats.of.get(id)?;
        host.rows.get(*host.by_key.get(own)?)
    }
    /// The chat stands on top of its list. A pin on another computer is one here as well.
    pub(crate) fn pinned(&self, key: &str) -> bool {
        self.prefs.pinned.iter().any(|k| k == key) || self.told(key).is_some_and(|r| r.pin)
    }
    /// The pin that lifts a chat: its own, or that of the chat it goes on with after a
    /// change of the assistant. The row of the earlier one is folded into it.
    pub(crate) fn pinned_as(&self, tab: Option<&Tab>, key: Option<&str>) -> Option<String> {
        let source = tab
            .and_then(|t| t.continuation.as_ref())
            .and_then(|p| p.source.as_deref());
        let before = |key: &str| self.notes.previous(key);
        let mut next = key.or(source);
        // Old notes may hold a circle.
        for _ in 0..32 {
            let this = next?;
            if self.pinned(this) {
                return Some(this.to_owned());
            }
            next = match key == Some(this) {
                true => source.or_else(|| before(this)),
                false => before(this),
            };
        }
        None
    }
    /// Whether a row is pinned, and what a press on its pin does.
    pub(crate) fn pin_act(&self, tab: Option<&Tab>, key: Option<&str>) -> Option<(bool, Msg)> {
        use crate::sidebar::act::Act;
        match self.pinned_as(tab, key) {
            Some(pin) => Some((true, Act::Pin(pin).into())),
            None => Some((false, Act::Pin(key?.to_owned()).into())),
        }
    }
    /// The chat was put away, here or on its computer.
    pub(crate) fn shelved(&self, key: &str, last: i64) -> bool {
        self.notes.away(key, last) || self.told(key).is_some_and(|r| r.away)
    }
    /// Tells the computer of a chat that it is pinned or put away. The phone and every
    /// other window that look at this computer see it then.
    pub(crate) fn mark_there(&mut self, key: &str, what: &'static str, on: bool) -> Task<Msg> {
        let Some((pipe, id, conn, session)) = self.marker(key) else {
            return Task::none();
        };
        let rows = self.ssh.chats.of.get_mut(&id).map(|o| &mut o.rows);
        let same = |r: &&mut Row| r.chat.conn == conn && r.chat.session == session;
        if let Some(row) = rows.and_then(|rows| rows.iter_mut().find(same)) {
            match what {
                "pin" => row.pin = on,
                _ => row.away = on,
            }
            // The host sequence number is unchanged until the next snapshot.
            self.ssh.shelf_cache.get_mut().take();
        }
        let mut ask = json!({"op":huddlemux_core::marks::FEATURE,"provider":conn.provider().bin(),"session":session});
        ask[what] = json!(on);
        blocking(
            move || pipe.exchange(ask).map(|_| ()),
            |done| match done {
                Ok(()) => Msg::Seen,
                Err(e) => Msg::Say(Toast::error(e)),
            },
        )
    }
    /// Syncs a chat's colour tag and folder name to the remote host if supported.
    pub(crate) fn label_there(&mut self, key: &str, tint: u8, folder: &str) -> Task<Msg> {
        let Some((pipe, id, conn, session)) = self.marker(key) else {
            return Task::none();
        };
        let rows = self.ssh.chats.of.get_mut(&id).map(|o| &mut o.rows);
        let same = |r: &&mut Row| r.chat.conn == conn && r.chat.session == session;
        if let Some(row) = rows.and_then(|rows| rows.iter_mut().find(same)) {
            row.tint = tint.min(6);
            row.folder = folder.trim().chars().take(80).collect();
            self.ssh.shelf_cache.get_mut().take();
        }
        let ask = json!({
            "op": huddlemux_core::marks::FEATURE,
            "provider": conn.provider().bin(),
            "session": session,
            "tint": tint,
            "folder": folder,
        });
        blocking(
            move || pipe.exchange(ask).map(|_| ()),
            |done| match done {
                Ok(()) => Msg::Seen,
                Err(e) => Msg::Say(Toast::error(e)),
            },
        )
    }
    /// Remote colour tag synced from the chat's host, if any.
    pub(crate) fn remote_tint(&self, key: &str) -> u8 {
        self.told(key).map_or(0, |r| r.tint)
    }
    /// Remote folder synced from the chat's host, if any.
    pub(crate) fn remote_folder(&self, key: &str) -> Option<&str> {
        self.told(key)
            .map(|r| r.folder.as_str())
            .filter(|f| !f.is_empty())
    }
    pub(super) fn preload_cached_chats(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        for profile in &self.ssh.profiles {
            let id = profile.id();
            let entry = self.ssh.chats.of.entry(id.clone()).or_default();
            if entry.heard == 0 && entry.rows.is_empty() {
                tasks.push(blocking(
                    move || {
                        let list = crate::fast_cache::load_ssh_chats(&id);
                        (id, list)
                    },
                    |(id, list)| message(Ui::Chats(Event::Cached(id, list))),
                ));
            }
        }
        Task::batch(tasks)
    }
    /// The same for a connection that is new.
    pub(super) fn ssh_meet(&mut self, space: &str) -> Task<Msg> {
        let Some(link) = self.ssh.links.get(space) else {
            return Task::none();
        };
        let old = (!link.tells).then(|| version(&self.ssh.hello));
        let host_id = link.profile.id();
        let others = self.ssh.chats.of.entry(host_id.clone()).or_default();
        if old.is_some() {
            *others = Others::default()
        }
        others.old = old;
        self.ssh_look(space)
    }
    /// Ortak was updated over there, but a connection from before still talks to the old
    /// one. It ends for the new one, unless something runs on it.
    pub(super) fn ssh_outgrow(&mut self, space: &str) -> Task<Msg> {
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed());
        let hello = &self.ssh.hello;
        let newer = |l: &Link| install::older(&l.version, &version(hello));
        let Some(link) = link.filter(|l| !l.tells && tells(hello) || newer(l)) else {
            return Task::none();
        };
        if self.space_runs(space) {
            return Task::none();
        }
        link.pipe.close();
        self.ssh_pulse()
    }
    pub(super) fn in_view(&self) -> Option<(u64, Page)> {
        Some((self.current().id, self.page))
    }
    pub(super) fn chats_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Cached(id, cached) => {
                if let Some(cached) = cached
                    && self.ssh.saved(&id).is_some()
                    && let Some(entry) = self.ssh.chats.of.get_mut(&id)
                    && entry.heard == 0
                    && entry.rows.is_empty()
                    && entry.old.is_none()
                {
                    entry.hear(&cached);
                    entry.at = 0;
                    self.ssh.shelf_cache.get_mut().take();
                }
                Task::none()
            }
            Event::Listed(id, n, answer) => {
                let looks = self.focused && self.page == Page::Chat;
                let looks = looks.then_some(self.current().id);
                let known = self.ssh.chats.of.get_mut(&id);
                let Some(others) = known.filter(|o| n > o.heard) else {
                    return Task::none();
                };
                others.heard = n;
                others.failed = answer.is_err();
                if let Ok(v) = answer {
                    others.hear(&v);
                    others.reach(&id, &mut self.tabs, looks);
                    others.cache.save(id, n, v);
                }
                if self.palette_open() {
                    self.look_again()
                }
                Task::none()
            }
            Event::Open(want) => {
                self.ssh.chats.words = None;
                self.ssh_visit(want, None)
            }
            Event::Hit(want, words) => self.ssh_visit_at(want, words),
            Event::Arrived(turn, _) | Event::Found(turn, ..) | Event::Sought(turn, ..)
                if turn != self.ssh.generation =>
            {
                Task::none()
            }
            Event::Arrived(..) | Event::Found(..) | Event::Sought(..)
                if self.ssh.chats.from != self.in_view() =>
            {
                self.ssh.abort();
                Task::none()
            }
            Event::Arrived(turn, there) => self.ssh_arrived(turn, there),
            Event::Sought(_, space, told) => self.ssh_sought(&space, told),
            Event::Found(_, space, answer) => {
                let want = self.ssh.chats.want.take();
                let link = self.ssh.links.get_mut(&space);
                let found = answer.map(|v| {
                    if let Some(link) = link {
                        link.rows = items(&v["sessions"]).to_vec()
                    }
                });
                match found {
                    Ok(()) => {
                        let ticket = self.ssh.chats.result_ticket.take();
                        self.ssh_land(&space, want, ticket)
                    }
                    Err(e) => self.toast(Toast::error(e)),
                }
            }
        }
    }
    /// Opens a chat of another folder. What is in view stays until it is there.
    pub(super) fn ssh_visit(&mut self, want: Want, ticket: Option<String>) -> Task<Msg> {
        let Some(link) = self.ssh_link() else {
            return Task::none();
        };
        let mut profile = link.profile.clone();
        profile.last.clone_from(&want.project);
        let space = format!("{}#{}", profile.id(), want.project);
        let link = self.ssh.links.get(&space);
        let there = link.filter(|l| !l.pipe.closed()).map(|l| l.pipe.clone());
        if there.is_some() && self.ssh_row(&space, &want).is_some() {
            return self.ssh_land(&space, Some(want), ticket);
        }
        if let Some(pipe) = there {
            let turn = self.ssh_wants(Some(want.clone()), ticket);
            let ask = json!({"op":"list","project":want.project});
            return blocking(
                move || pipe.exchange(ask).map(|(_, v)| v),
                move |r| message(Ui::Chats(Event::Found(turn, space.clone(), r))),
            );
        }
        self.ssh_reach(profile, Some(want), ticket)
    }
    /// What is to be opened when its project is there. Whatever was on its way is given up.
    fn ssh_wants(&mut self, want: Option<Want>, ticket: Option<String>) -> u64 {
        let from = self.in_view();
        let s = &mut self.ssh;
        s.abort();
        s.chats.want = want;
        s.chats.result_ticket = ticket;
        s.chats.from = from;
        s.generation
    }
    /// Connects to another project of the computer. What is in view stays until it is there.
    pub(super) fn ssh_reach(
        &mut self,
        profile: Profile,
        want: Option<Want>,
        ticket: Option<String>,
    ) -> Task<Msg> {
        let turn = self.ssh_wants(want, ticket);
        let s = &mut self.ssh;
        s.error.clear();
        s.flaw = None;
        s.edit = None;
        s.guide = false;
        s.direct = true;
        s.testing = true;
        s.form = profile.clone();
        let stop = Cancel::default();
        s.cancel = Some(stop.clone());
        blocking(
            move || reach(&profile, stop),
            move |r| message(Ui::Chats(Event::Arrived(turn, r))),
        )
    }
    fn ssh_arrived(
        &mut self,
        turn: u64,
        there: Result<(Arc<Pipe>, Value, Value), Miss>,
    ) -> Task<Msg> {
        let want = self.ssh.chats.want.take();
        let project = self.ssh.form.last.clone();
        match there {
            // The chat in view stays: the other computer is only away for now.
            Err(Miss::Way(e)) if transport::passes(&e) => {
                let words = format!(
                    "{} yanıt vermiyor. Birazdan yeniden dene.",
                    self.ssh.form.name
                );
                self.ssh.abort();
                self.toast(Toast::error(words))
            }
            // What helps against it stands where a computer is connected to.
            Err(Miss::Way(e)) => {
                let told = self.ssh_event(Ui::Tested(turn, Err(e)));
                Task::batch([told, self.update(Msg::Page(Page::Remote))])
            }
            Err(Miss::Project(e)) => {
                self.ssh.abort();
                let space = self.current().ssh.as_ref().map(|s| s.space.clone());
                let look = space.map_or_else(Task::none, |space| self.ssh_look(&space));
                Task::batch([self.toast(Toast::error(e)), look])
            }
            Ok((pipe, hello, data)) => {
                self.ssh.candidate = Some(pipe);
                self.ssh.hello = hello;
                let space = format!("{}#{project}", self.ssh.form.id());
                let open = self.ssh_event(Ui::Selected(turn, project, Ok(data)));
                let ticket = self.ssh.chats.result_ticket.take();
                Task::batch([self.ssh_land(&space, want, ticket), open])
            }
        }
    }
    /// The key that the host has given to a chat on this connection.
    fn ssh_row(&self, space: &str, want: &Want) -> Option<u64> {
        let bin = want.conn.provider().bin();
        let rows = &self.ssh.links.get(space)?.rows;
        let same = |r: &&Value| r["provider"] == bin && r["session"] == want.session;
        rows.iter().find(same).map(|r| number(r, "key"))
    }
    pub(super) fn ssh_land(
        &mut self,
        space: &str,
        want: Option<Want>,
        ticket: Option<String>,
    ) -> Task<Msg> {
        let Some(want) = want.filter(|_| self.ssh.links.contains_key(space)) else {
            return Task::none();
        };
        let Some(key) = self.ssh_row(space, &want) else {
            return self.ssh_seek(space, want, ticket);
        };
        // A chat is opened from another one of its project.
        let there = |t: &Tab| t.ssh.as_ref().is_some_and(|s| s.space == space);
        if !there(self.current()) {
            if !self.tabs.iter().any(there) {
                self.ssh_tab(space, want.conn, None);
            }
            self.active = self.tabs.iter().rposition(there).unwrap_or(self.active)
        }
        let open = self.ssh_open(key);
        let open = Task::batch([open, self.ssh_words(space)]);
        let Some(ticket) = ticket.filter(|_| want.is(self.current(), space)) else {
            return open;
        };
        // Focusing an existing tab alone does not validate its history.
        let refresh = self.ssh_read(self.current().id, false);
        let t = self.tab();
        if t.loading
            && !t.busy
            && let Some(s) = &mut t.ssh
            && s.key == key
            && s.cache_id != 0
        {
            s.delivery.reviewing = Some((s.cache_id, want, ticket));
            s.delivery.review_ready = None;
        }
        Task::batch([open, refresh])
    }
    /// What stands below the chats.
    pub(super) fn ssh_shelf<'a>(&'a self, link: &'a Link, c: Ink) -> El<'a> {
        let mut col = Column::new().width(Fill);
        let words = |words: String| container(small(words, c.muted)).padding([8, 9]);
        let device = &link.profile.name;
        if let Some(others) = self.ssh.chats.of.get(&link.profile.id()) {
            if let Some(version) = &others.old {
                let then = match self.ssh.install.updates(version, &link.features) {
                    true => "Diğer klasörlerin sohbetleri, onu güncelleyince burada görünür.",
                    false => {
                        "Diğer klasörlerin sohbetleri, orada Huddlemux’u güncelleyip yeniden bağlanınca burada görünür."
                    }
                };
                col = col.push(words(format!(
                    "{device} üzerinde Huddlemux {version} var. {then}"
                )))
            }
            if others.asked != others.heard {
                col = col.push(words("Diğer klasörlerin sohbetleri aranıyor…".into()))
            } else if others.failed {
                col = col.push(words("Diğer klasörlerin sohbetleri okunamadı.".into()))
            } else if others.more {
                col = col.push(words("Daha eski sohbetler burada görünmüyor.".into()))
            }
        }
        col.push(self.more_folders(link, c))
            .push(self.update_entry(link, c))
            .into()
    }
}

#[cfg(any(test, feature = "visual-test"))]
impl App {
    /// The computer of the open chat has more folders open, with these chats.
    pub(crate) fn far_others(&mut self) {
        let now = time::now();
        let row = |project: &str, id: &str, bin: &str, title: &str, age: i64| {
            json!({"project":project,"session":id,"provider":bin,"title":title,
                "model":"","last":now - age,"terminal":id == "k1"})
        };
        const HOUR: i64 = 3600;
        let told = json!({
            "projects":[
                {"id":"proje","dir":"/home/deniz/magaza"},
                {"id":"kargo","dir":"/home/deniz/projeler/kargo-takip"},
                {"id":"not","dir":"/home/deniz/notlar"}
            ],
            "rows":[
                row("proje", "m1", "claude", "Açık projenin sohbeti", 60),
                row("kargo", "k1", "codex", "Kargo takip hatasını düzelt", 5 * 60),
                row("not", "n1", "claude", "Haftalık rapor taslağı", 2 * HOUR),
                row("kargo", "k2", "claude", "Teslimat ekranını sadeleştir", 26 * HOUR),
                row("kargo", "k3", "codex", "Test kapsamını yükselt", 5 * 24 * HOUR),
                row("not", "n2", "claude", "Yedekleme planı", 30 * 24 * HOUR)
            ]
        });
        self.far_tells(json!({"version":"0.12.0","features":["chats"]}), Some(told));
    }
    /// What the host of the open chat said when it was reached, and its first answer.
    pub(crate) fn far_tells(&mut self, hello: Value, chats: Option<Value>) {
        let space = self.current().ssh.as_ref().unwrap().space.clone();
        let link = self.ssh.links.get_mut(&space).unwrap();
        (link.tells, link.version) = (tells(&hello), version(&hello));
        self.ssh.hello = hello;
        let _ = self.ssh_meet(&space);
        self.ssh.hello = Value::Null;
        if let Some(chats) = chats {
            let id = self.ssh_link().unwrap().profile.id();
            let n = self.ssh.chats.of[&id].asked;
            let _ = self.chats_event(Event::Listed(id, n, Ok(chats)));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{WINDOW, Window};

    fn app() -> App {
        let mut a = App::new().0;
        a.left = true;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        a.page = Page::Chat;
        a
    }
    fn has(texts: &[String], words: &str) -> bool {
        texts.iter().any(|t| t.contains(words))
    }
    fn session(a: &App) -> Option<&str> {
        a.current().chat.id.as_deref()
    }
    fn want(project: &str, session: &str) -> Want {
        let conn = Connection::Claude;
        let (project, session) = (project.into(), session.into());
        Want {
            project,
            conn,
            session,
        }
    }
    /// The connection to another project of the same computer, and what it has.
    fn there(chats: &[&str]) -> (Arc<Pipe>, Value, Value) {
        let row = |(i, id): (usize, &&str)| json!({"key":i + 1,"provider":"claude","session":id,"title":id,"model":"","terminal":""});
        let rows: Vec<_> = chats.iter().enumerate().map(row).collect();
        let dir = "/home/deniz/notlar";
        let hello = json!({"projects":[{"id":"not","dir":dir}],"features":["chats"]});
        let data = json!({"dir":dir,"providers":[],"list":{"sessions":rows}});
        (Pipe::to(|_| Err("Yok.".into())), hello, data)
    }

    #[test]
    fn the_folders_stand_by_when_they_were_used() {
        let mut a = app();
        let mut w = Window::of(iced::Size::new(1200., 900.));
        a.far_others();
        let texts = w.texts(&a);
        let at = |words: &str| texts.iter().position(|t| t == words);
        let order = [
            "magaza",
            "Açık projenin sohbeti",
            "kargo-takip",
            "Kargo takip hatasını düzelt",
            "Terminalde",
            "Teslimat ekranını sadeleştir",
            "1g",
            "notlar",
            "Haftalık rapor taslağı",
            "2sa",
            "Başka klasör aç…",
        ];
        let places: Vec<_> = order.iter().map(|words| at(words)).collect();
        assert!(places.iter().all(Option::is_some), "{places:?} {texts:?}");
        assert!(places.is_sorted(), "{places:?}");
        // The search over the list finds them too.
        let _ = a.update(Msg::Do(crate::shortcuts::Do::Palette));
        let _ = a.update(Msg::Palette(crate::palette::Move::Typed("notlar".into())));
        assert!(has(&w.texts(&a), "Haftalık rapor taslağı"));
    }
    #[test]
    fn a_press_opens_the_project_first_and_then_the_chat() {
        let mut a = app();
        let mut w = Window::of(iced::Size::new(1200., 900.));
        a.far_others();
        let here = a.current().id;
        w.settle_on(&mut a, "Haftalık rapor taslağı");
        // What is in view stays until the other one is there.
        assert!(a.ssh.testing && a.page == Page::Chat && a.current().id == here);
        assert!(has(&w.texts(&a), "Açılıyor…"));
        let turn = a.ssh.generation;
        let come = |a: &mut App, turn, r| {
            let _ = a.chats_event(Event::Arrived(turn, r));
        };
        come(&mut a, turn - 1, Ok(there(&["n1"])));
        assert_eq!(a.current().id, here, "an answer that nobody waits for");
        come(&mut a, turn, Ok(there(&["n2", "n1"])));
        assert_eq!(session(&a), Some("n1"));
        assert_eq!(a.ssh_link().unwrap().root, "not");
        assert!(a.page == Page::Chat && !a.ssh.testing);
        assert!(!has(&w.texts(&a), "Açılıyor…"));
        // Both projects are connected now, so the next one is there at once.
        let _ = a.chats_event(Event::Open(want("not", "n2")));
        assert_eq!(session(&a), Some("n2"));
        // One that began in the meantime is looked for in the list as it is now.
        let _ = a.chats_event(Event::Open(want("not", "n3")));
        let (turn, space) = (
            a.ssh.generation,
            a.current().ssh.as_ref().unwrap().space.clone(),
        );
        let list = there(&["n2", "n1", "n3"]).2["list"].clone();
        let _ = a.chats_event(Event::Found(turn, space, Ok(list)));
        assert_eq!(session(&a), Some("n3"));
    }
    #[test]
    fn a_project_that_does_not_open_says_why() {
        let mut a = app();
        a.far_others();
        let here = a.current().id;
        let fails = |a: &mut App, miss| {
            let _ = a.chats_event(Event::Open(want("not", "n1")));
            let turn = a.ssh.generation;
            let _ = a.chats_event(Event::Arrived(turn, Err(miss)));
        };
        fails(&mut a, Miss::Project(GONE.into()));
        assert!(a.page == Page::Chat && a.current().id == here);
        assert!(has(&Window::new().texts(&a), "artık açık değil"));
        // Where the computer is not reached, the steps that help are opened.
        fails(&mut a, Miss::Way(Trouble::Unknown.words().into()));
        assert!(a.page == Page::Remote && a.ssh.place() == 2);
        // The chat is gone, but its project is there.
        a.page = Page::Chat;
        let _ = a.chats_event(Event::Open(want("not", "n9")));
        let turn = a.ssh.generation;
        let _ = a.chats_event(Event::Arrived(turn, Ok(there(&["n1"]))));
        assert_eq!(a.ssh_link().unwrap().root, "not");
        assert!(has(&Window::new().texts(&a), "artık listede yok"));
    }
    #[test]
    fn an_older_program_there_is_named_and_asked_nothing() {
        let mut a = app();
        a.far_tells(json!({"version":"0.9.2","features":["list"]}), None);
        let texts = Window::new().texts(&a);
        assert!(
            has(&texts, "Ofis üzerinde Huddlemux 0.9.2 var."),
            "{texts:?}"
        );
        assert!(!has(&texts, "aranıyor"));
        assert_eq!(a.ssh.chats.of.values().next().unwrap().asked, 0);
        a.far_tells(json!({"version":"0.12.0","features":["chats"]}), None);
        let texts = Window::new().texts(&a);
        assert!(has(&texts, "aranıyor…") && !has(&texts, "0.9.2"));
    }
    #[test]
    fn a_connection_from_before_an_update_ends_for_the_new_one() {
        let mut a = app();
        a.far_tells(json!({"version":"0.9.2"}), None);
        let here = a.current().id;
        // The same project is chosen again after the update.
        let again = |a: &mut App| {
            a.ssh.abort();
            a.ssh.form = a.ssh_link().unwrap().profile.clone();
            a.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
            let dir = "/home/deniz/magaza";
            a.ssh.hello = json!({"version":"0.12.0","features":["chats"],
                "projects":[{"id":"proje","dir":dir}]});
            let data = json!({"dir":dir,"providers":[],"list":{"sessions":[]}});
            let _ = a.ssh_event(Ui::Selected(a.ssh.generation, "proje".into(), Ok(data)));
            Window::new().texts(a)
        };
        // What runs there is not cut off. The list says what is left to do.
        a.tab().busy = true;
        let texts = again(&mut a);
        assert!(has(&texts, "0.9.2 var.") && has(&texts, "yeniden bağlanınca"));
        a.tab().busy = false;
        let texts = again(&mut a);
        assert!(!has(&texts, "0.9.2") && has(&texts, "aranıyor…"));
        assert!(a.current().id == here && !a.current().ssh.as_ref().unwrap().lost);
        // One that can tell stays, as long as it is not an older one.
        let pipe = a.ssh_link().unwrap().pipe.clone();
        again(&mut a);
        assert!(Arc::ptr_eq(&pipe, &a.ssh_link().unwrap().pipe));
        let id = a.ssh_link().unwrap().profile.id();
        let link = a.ssh.links.values_mut().find(|l| l.profile.id() == id);
        link.unwrap().version = "0.11.0".into();
        again(&mut a);
        assert!(pipe.closed() && !Arc::ptr_eq(&pipe, &a.ssh_link().unwrap().pipe));
    }
    #[test]
    fn an_older_connection_has_its_question_answered_by_a_newer_one() {
        let mut a = app();
        a.far_tells(json!({"version":"0.9.2"}), None);
        let old = a.current().ssh.as_ref().unwrap().space.clone();
        let _ = a.chats_event(Event::Open(want("not", "n1")));
        let mut to = there(&["n1"]);
        to.0 = Pipe::to(|_| {
            Ok(
                json!({"projects":[{"id":"not","dir":"/notlar"}],"rows":[{"project":"not",
                "session":"n5","provider":"claude","title":"Yedekleme planı","last":1}]}),
            )
        });
        let _ = a.chats_event(Event::Arrived(a.ssh.generation, Ok(to)));
        let first = |t: &Tab| t.ssh.as_ref().is_some_and(|s| s.space == old);
        a.active = a.tabs.iter().position(first).unwrap();
        let look = a.ssh_look(&old);
        crate::testing::run(&mut a, look, |_| true);
        let texts = Window::new().texts(&a);
        assert!(has(&texts, "Yedekleme planı") && !has(&texts, "okunamadı"));
    }
    #[test]
    fn a_chat_that_is_still_opened_does_not_come_over_what_is_done_next() {
        let goes: [fn(&mut App) -> Task<Msg>; 5] = [
            // The chat that is in view, a new one, another page, another tab.
            |a| a.update(Msg::Focus(a.current().id)),
            |a| a.ssh_new(Connection::Codex),
            |a| a.update(Msg::Page(Page::Settings)),
            |a| a.update(Msg::Close(0)),
            |a| a.ssh_event(Ui::Disconnect(a.ssh_link().unwrap().profile.id())),
        ];
        for (i, go) in goes.into_iter().enumerate() {
            for lost in [false, true] {
                let mut a = app();
                a.far_others();
                let _ = a.chats_event(Event::Open(want("not", "n1")));
                let turn = a.ssh.generation;
                let _ = go(&mut a);
                let before = a.in_view();
                let answer = match lost {
                    true => Err(Miss::Way(Trouble::Unknown.words().into())),
                    false => Ok(there(&["n1"])),
                };
                let _ = a.chats_event(Event::Arrived(turn, answer));
                assert_eq!(a.in_view(), before, "{i} {lost}");
                assert!(!a.ssh.testing && a.ssh.links.len() == 1, "{i} {lost}");
                assert!(a.ssh.chats.want.is_none());
            }
        }
    }
    #[test]
    fn hundreds_of_chats_are_only_drawn_where_they_are_seen() {
        let mut a = app();
        let rows = (0..500).map(|i| {
            json!({"project":"not","session":format!("s{i}"),"provider":"claude",
                "title":format!("Sohbet {i}."),"last":1,"terminal":false})
        });
        let told = json!({"projects":[{"id":"not","dir":"/notlar"}],"rows":rows.collect::<Vec<_>>(),"more":true});
        a.far_tells(json!({"features":["chats"]}), Some(told));
        let own = a.current().ssh.as_ref().unwrap().space.clone();
        a.whole.push(super::shelves::fold_key(&own, "not"));
        let mut w = Window::new();
        let drawn = |w: &mut Window, a: &App| -> Vec<String> {
            let texts = w.texts(a).into_iter();
            texts.filter(|t| t.starts_with("Sohbet ")).collect()
        };
        let top = drawn(&mut w, &a);
        assert!(top[0] == "Sohbet 0." && top.len() < 30, "{}", top.len());
        a.archive_offset = 500. * crate::layout::CARD - WINDOW.height;
        let end = drawn(&mut w, &a);
        assert!(end.last().unwrap() == "Sohbet 499." && end.len() < 30);
        // What cannot be a chat is left out.
        let odd = json!({"projects":[{"id":"not","dir":"/notlar"}],"rows":[
            {"project":"not","session":"--help","provider":"claude","title":"a","last":1},
            {"project":"başka","session":"a","provider":"claude","title":"b","last":1},
            {"project":"not","session":"a","provider":"sh","title":"c","last":1}
        ]});
        assert!(read(&odd).is_empty());
    }
}
