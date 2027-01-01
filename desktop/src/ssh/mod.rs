//! A remote tab deliberately has no local cwd, file path, Engine or command
//! handle. The SSH session nonce is checked inside Pipe. Here we additionally
//! bind every response to its connection generation, tab and revision.
mod access;
mod ahead;
mod aide;
mod ask;
mod asleep;
mod chats;
mod computers;
mod delivery;
pub(crate) mod devices;
mod earlier;
pub(crate) mod entered;
pub(crate) mod errands;
mod events;
pub(crate) mod fetch;
pub(crate) mod files;
pub(crate) mod folders;
mod follow;
mod found;
pub(crate) mod install;
pub(crate) mod joined;
pub(crate) mod kept;
pub(crate) mod lasting;
mod ledger;
pub(crate) mod list;
pub(crate) mod moved;
mod once;
pub(crate) mod own;
mod place;
pub(crate) mod places;
mod returns;
mod rounds;
mod shelves;
pub(crate) use shelves::folds;
mod steps;
#[cfg(any(test, feature = "visual-test"))]
pub(crate) mod stub;
mod sync;
#[cfg(test)]
mod tests;
mod transport;
mod ui;
pub(crate) use ui::find_control;
mod way;
pub(crate) mod window;
mod wizard;
mod work;
use crate::{
    app::{App, Msg, Page, Tab, blocking, focus},
    remote::Channel,
    toast::Toast,
    worker::Command,
};
pub use access::{Access, page};
pub(crate) use aide::Asked;
use devices::Edit;
pub(crate) use found::Found;
use huddlemux_core::{
    chat::Chat,
    connection::Connection,
    model::{clean, safe_id},
    remote::Request,
};
use iced::{Task, widget::operation};
pub use list::Far;
pub(crate) use moved::moved;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use transport::Cancel;
#[cfg(test)]
pub(crate) use transport::FULL;
pub(crate) use transport::Pipe;
#[cfg(any(test, feature = "visual-test"))]
pub(crate) use transport::Trouble;
pub(crate) use transport::crowded;

#[derive(Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: String,
    pub last: String,
    /// The ids it had at other addresses, the last one first. What is kept for one of them
    /// is about this computer.
    pub before: Vec<String>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            user: String::new(),
            port: "22".into(),
            last: String::new(),
            before: Vec::new(),
        }
    }
}
impl Profile {
    /// The first field that cannot be right, and what is wrong with it.
    fn flaw(&self) -> Option<(u8, &'static str)> {
        let valid = |s: &str| {
            !s.is_empty()
                && !s.starts_with('-')
                && s.len() <= 128
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        };
        if self.host.parse::<std::net::IpAddr>().is_err()
            && (self.host.len() > 253
                || !self
                    .host
                    .split('.')
                    .all(|s| valid(s) && s.len() <= 63 && !s.ends_with('-')))
        {
            return Some((HOST, "Cihaz adı, IP adresi ya da kullanıcı@cihaz yaz."));
        }
        if self.port.parse::<u16>().unwrap_or(0) == 0
            || !self.port.bytes().all(|b| b.is_ascii_digit())
        {
            return Some((PORT, "1 ile 65535 arasında"));
        }
        if !valid(&self.user) {
            return Some((USER, "Uzak bilgisayardaki hesabının adını yaz."));
        }
        if self.name.trim().is_empty()
            || self.name.len() > 96
            || self.name.chars().any(char::is_control)
        {
            return Some((NAME, "Listede görünecek kısa bir ad yaz."));
        }
        None
    }
    /// A name for a computer that was given none.
    fn guess(&self) -> String {
        match self.host.parse::<std::net::IpAddr>() {
            Ok(_) => self.host.clone(),
            Err(_) => self.host.split('.').next().unwrap_or_default().into(),
        }
    }
    fn named(&mut self) {
        let wrong = self.flaw().is_some_and(|(field, _)| field == HOST);
        if self.name.trim().is_empty() && !wrong {
            self.name = self.guess()
        }
    }
    fn validate(&self) -> Result<(), String> {
        self.flaw().map_or(Ok(()), |(_, why)| Err(why.into()))
    }
    /// How it is written for people.
    fn address(&self) -> String {
        format!("{}@{}", self.user, self.place())
    }
    pub(crate) fn id(&self) -> String {
        format!(
            "{}@{}:{}",
            self.user,
            self.host.to_ascii_lowercase(),
            self.port
        )
    }
    fn encode(&self) -> Value {
        let mut v = json!({"name":self.name,"host":self.host,"user":self.user,"port":self.port,"project":self.last});
        if !self.before.is_empty() {
            v["before"] = json!(self.before)
        }
        v
    }
    fn decode(list: &[Value]) -> Vec<Self> {
        list.iter()
            .take(48)
            .map(|v| Self {
                name: get(v, "name"),
                user: get(v, "user"),
                host: get(v, "host"),
                port: get(v, "port"),
                last: get(v, "project"),
                before: {
                    let ids = items(&v["before"]).iter().filter_map(Value::as_str);
                    ids.take(devices::BEFORE).map(clean).collect()
                },
            })
            .filter(|p| p.validate().is_ok())
            .collect()
    }
}
/// What to do before a message can go to a project that is only read.
pub(crate) const READS: &str = "Mesaj göndermek için önce yukarıdan yazmayı aç";
pub fn get(v: &Value, k: &str) -> String {
    clean(v[k].as_str().unwrap_or_default())
}
fn number(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or_default()
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(crate) fn provider(bin: &str) -> Option<Connection> {
    Connection::ALL
        .iter()
        .copied()
        .find(|c| !c.api() && c.provider().bin() == bin)
}
pub(crate) fn remote_runs() -> Msg {
    message(Ui::Delivery(delivery::Action::Open))
}
pub(crate) fn message(event: Ui) -> Msg {
    Msg::Ssh(Arc::new(event))
}
/// The fields of the form.
/// How often a lost connection is tried again by itself when it is not the network that fails.
const TRIES: u8 = 3;
/// It is not tried any more, because only the user can mend what is wrong.
const GIVEN_UP: u8 = u8::MAX;
const NAME: u8 = 0;
const HOST: u8 = 1;
const USER: u8 = 2;
const PORT: u8 = 3;
/// A device that Tailscale named; it goes into the address as it is.
const DEVICE: u8 = 4;

#[derive(Clone)]
pub enum Ui {
    Delivery(delivery::Action),
    SyncNow(u64, bool),
    Revoke(u64),
    Step(Step),
    /// On to the next step, or the connection after the last one.
    Next,
    Peers,
    Listed(u64, Result<Vec<String>, String>),
    PublicKey,
    PublicReady(u64, Result<String, String>),
    /// The list of the file, as it was after so many changes of this window.
    Profiles(u64, Vec<Profile>),
    Saved(u64, Result<Option<Vec<Profile>>, String>),
    Page(Access),
    Field(u8, String),
    Test(Option<Profile>),
    Abort,
    Local,
    Edit(Profile),
    /// Keeps what was changed, without a connection.
    Save,
    /// Shows or hides what to do about a key that the user changed himself.
    Moved,
    /// The old record is gone: the new key is compared like that of a new computer.
    Anew,
    /// Shows what else can be done with a computer, or puts it away.
    Unfold(String),
    /// Permissions that outlive this window.
    Kept(kept::Act),
    /// The menu with the projects of the computer in view.
    Places(places::Act),
    /// Asks before a computer is forgotten; `None` leaves it.
    Doubt(Option<String>),
    Forget(Profile),
    Disconnect(String),
    Reconnect,
    /// The computer that did not answer is tried once more.
    Again,
    ReviewQueue(u64),
    CachedStory(u64, u64, u64, String, Option<(String, Value)>),
    Projects(Profile),
    Select(String),
    /// The window of a computer was opened: true. It was there: false.
    Opened(Profile, bool, Result<bool, String>),
    /// This window is wanted in front, maybe to choose another project.
    Called(bool),
    /// The same, with the list of the file as `Profiles` has it. None: it cannot be read.
    Comes(bool, u64, Option<Vec<Profile>>),
    Tested(u64, Result<(Arc<Pipe>, Value), String>),
    Selected(u64, String, Result<Value, String>),
    /// An open tab whose session was beyond the first page on reconnect.
    Rediscovered(u64, u64, String, chats::Want, Result<Value, String>),
    Open(u64),
    /// The menu of a chat that is not open here, at this height.
    Menu(Arc<list::Chosen>, u32),
    Grant(bool),
    Refresh,
    Handoff,
    Pulse,
    /// The chats of the other open folders.
    Chats(chats::Event),
    /// The folders that have chats and are not open.
    Folders(folders::Event),
    /// Ortak is put on the other computer, or a newer one.
    Install(install::Event),
    /// The files of a message are there, or did not get there.
    Brought(u64, u64, Result<Vec<String>, String>),
    /// The copy of a file from there, and that nobody waits for it any more.
    Fetched(u64, Result<PathBuf, String>),
    FetchStop,
    Result(u64, String, u64, u64, Op, Result<(u64, Value), String>),
}
impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SSH")
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Op {
    Reattach,
    /// Which answers run over there without a connection.
    Runs,
    Receipt,
    PriorReceipt,
    RefreshJobs,
    Queue,
    /// Serial expected in the poll after the host accepts this direction.
    Steer(u64),
    Mode,
    Work(bool),
    Release,
    List,
    Grant,
    Read(bool),
    Run,
    Poll,
    /// Reads what the assistant says by itself.
    Listen,
    EndAgent,
    Cancel,
    Decision(u64),
    Watch,
    Follow,
    /// What a sub-agent did, for the sheet with this number.
    Aide(u64),
    /// What a command in the background has printed, for the window with this number.
    ChoreLog(u64),
    /// The MCP servers of the chat. True: the user wants something of one.
    Servers(bool),
    /// What the chat has used.
    Ledger,
    /// The chat goes on with this account there, and its last message goes out again.
    Account(huddlemux_core::accounts::Account, bool),
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Device,
    Key,
    Verify,
}

#[derive(Default)]
pub struct State {
    pub access: Access,
    /// The chat whose menu is open.
    chosen: Option<Arc<list::Chosen>>,
    pub guide: bool,
    pub step: Step,
    pub peers: Vec<String>,
    pub hint: String,
    pub listing: bool,
    pub form: Profile,
    /// The field that keeps the form from being used; `error` tells why.
    flaw: Option<u8>,
    pub profiles: Vec<Profile>,
    /// The computer whose other actions are in view.
    unfolded: Option<String>,
    /// The computer that is forgotten after a yes.
    pub(crate) doubt: Option<String>,
    /// What to do about a changed key is unfolded.
    moved: bool,
    pub error: String,
    pub testing: bool,
    pub hello: Value,
    /// The computer that this window is for (window.rs).
    own: Option<window::Own>,
    /// A computer that is in this window because no other one could be opened.
    here: Option<String>,
    /// Computers whose window is just being opened.
    opening: HashSet<String>,
    cancel: Option<Cancel>,
    candidate: Option<Arc<Pipe>>,
    direct: bool,
    chats: chats::Chats,
    /// The projects in which the user has allowed writing. A new connection to one of them
    /// begins with that again, as long as this window is open.
    granted: HashSet<String>,
    /// The permissions that are kept over a restart, as the file had them last.
    pub(crate) kept: Vec<kept::Yes>,
    /// Projects in which the user has closed writing, whatever is still kept for them.
    shut: HashSet<String>,
    /// The saved computer that did not answer.
    asleep: Option<asleep::Asleep>,
    /// Automatic reconnect attempts and last try timestamp per SSH space.
    automatic: bool,
    retry_errors: HashMap<String, String>,
    cache_serial: u64,
    pub(crate) auto_retries: HashMap<String, (u8, Instant)>,
    /// An explicit disconnect takes precedence over automatic recovery for every tab.
    disconnected: HashSet<String>,
    pub(crate) folders: folders::Folders,
    install: install::Install,
    fetching: Option<fetch::Fetching>,
    edit: Option<String>,
    pub links: HashMap<String, Link>,
    generation: u64,
    save: u64,
    /// Cached sorted SSH sidebar shelves to avoid rebuilding 500+ rows at 60fps.
    shelf_cache: std::cell::RefCell<Option<(u64, list::Shelves)>>,
    /// The places of the chats of "Etkin".
    ranks: std::cell::RefCell<crate::sidebar::live::Ranks>,
    /// Those of "Etkin" at the last look, with how they stood.
    stood: std::cell::RefCell<Vec<(crate::sidebar::live::Who, crate::stand::Stand)>>,
    places: places::Places,
}
pub struct Link {
    /// The host sends whole requests and takes more than a yes or no.
    pub(crate) asks: bool,
    pub queue: bool,
    pub review: bool,
    /// The host lets a review look at one subject.
    pub focus: bool,
    pub steer: bool,
    /// The words with which the host names what it can do.
    pub features: Vec<String>,
    /// The Ortak that answered over there.
    pub(crate) version: String,
    /// The id of the computer when it was reached. Its address may have been corrected since.
    reached: String,
    /// Why the host takes no files.
    pub lacks: Option<String>,
    /// The host knows the chats of all open folders.
    tells: bool,
    /// The host tells what a terminal there does.
    pub follow: follow::There,
    pub profile: Profile,
    pub root: String,
    pub dir: String,
    pub providers: Value,
    pub(crate) accounts: crate::accounts::Known,
    pub rows: Vec<Value>,
    pub pipe: Arc<Pipe>,
    pub generation: u64,
    /// The first connection of those that came back by themselves. What was allowed there
    /// goes on with this one.
    pub(crate) line: u64,
    pub write: bool,
    /// The permission of the connection before was asked for again.
    write_asked: bool,
    grant_seq: u64,
    pub list: crate::work::TaskList,
    pub input: String,
    pub last_check: Instant,
}
#[derive(Default)]
pub struct Target {
    pub(crate) sync: sync::SyncStatus,
    // Wait for the previous write grant before resuming a persistent worker.
    pub(crate) reattach: bool,
    /// The turn whose run was looked for, once.
    pub(crate) sought: u64,
    pub(crate) replay_pending: bool,
    pub(crate) replay_pages: Vec<Value>,
    /// Display-only fallback. Agent numbers are connection-local, so never
    /// use this list for actions or requesting a log from the new host.
    pub(crate) previous_agents: Vec<huddlemux_core::agents::Agent>,
    pub(crate) delivery: delivery::Delivery,
    pub queue_version: String,
    pub steer_serial: u64,
    /// Acknowledged while a queue change may still be in flight.
    pub(super) accepted_entry: Option<u64>,
    pub(super) ahead: ahead::Ahead,
    pub claim: Option<huddlemux_core::queue::Entry>,
    pub(crate) bringing: Option<files::Bringing>,
    /// The files that are there for the message that goes now.
    pub files: Vec<String>,
    pub changed: usize,
    /// The turn that has just ended, and the name of what it changed over there.
    pub(crate) touched: Option<(u64, String)>,
    pub space: String,
    pub key: u64,
    pub revision: u64,
    pub before: String,
    pub offset: usize,
    /// The turn whose first answer runs, and its session as a host up to 0.23.3 lists it.
    /// Later ones name it as the session of the chat at once.
    pub(crate) live_session: Option<(u64, String)>,
    pub terminal: String,
    /// The terminal that this window takes the chat from.
    pub taken: String,
    pub live_turn: u64,
    pub released: bool,
    pub previous: bool,
    pub polling: bool,
    pub(crate) last_poll: Option<Instant>,
    pub(crate) quiet_polls: u8,
    pub(crate) cache_id: u64,
    pub(crate) queue_changes: String,
    pub seq: u64,
    pub tokens: HashMap<u64, String>,
    pub(super) deciding: HashSet<u64>,
    /// The last notice of the host. Every poll brings it again.
    pub told: String,
    pub serial: u64,
    pub uncertain: bool,
    /// Questions about the running turn in a row that were not answered.
    pub missed: u8,
    pub lost: bool,
    pub starting: bool,
    /// The connection was lost before the host said that it has the last message.
    pub unsure: bool,
    pub working: bool,
    /// The last thing the host was asked to do.
    pub sent: Value,
    /// The message box as it was, while the command in it is carried out.
    pub typed: Option<iced::widget::text_editor::Content>,
    /// What to look at when the answer that is awaited has come.
    pub next: Option<(Value, bool)>,
    /// The last frame carried the host's provider event counter. Older
    /// hosts do not send it, so a running command's output is not seen.
    pub event_counter: bool,
    pub follow: follow::Watch,
    /// How far its steps are known here.
    pub(crate) steps: steps::Known,
    /// The host takes a mode with each message.
    pub(crate) modes: bool,
    /// It gives an ACP agent full access when it is asked to.
    pub(crate) frees: bool,
    /// It keeps sub-agents when the next message comes, and tells what the assistant says by
    /// itself.
    pub(crate) hears: bool,
    /// It takes a mode between two turns as well, and tells which one counts.
    pub(crate) rules: bool,
    /// That one.
    pub(crate) counts: Option<huddlemux_core::mode::Mode>,
    /// The one that it was asked for last, until it has taken it.
    pub(crate) asked: Option<crate::composer::modes::Asked>,
    /// The one of the last message. An older host goes back to it.
    pub(super) sent_mode: huddlemux_core::mode::Mode,
    pub(crate) beside: own::Beside,
    /// The answer was there when the connection broke, and what it had left running goes on
    /// without one.
    pub(super) left: Option<own::Left>,
    /// The same as it was before the message that the host has not taken yet.
    pub(super) resting: Option<own::Resting>,
    /// Remote file stamp (`len:mtime`) of the page currently displayed from cache.
    pub(super) cached_stamp: String,
    pub(super) cache_look: Option<steps::Look>,
    pub(super) cache_pending: bool,
    /// The effort of the last answer was taken over, or another one was picked here.
    pub(super) effort_known: bool,
}
impl Target {
    pub(crate) fn listed(space: &str, row: Option<&Value>) -> Self {
        Self {
            space: space.into(),
            key: row.map_or(0, |v| number(v, "key")),
            revision: row.map_or(0, |v| number(v, "revision")),
            terminal: row.map_or_else(String::new, |v| get(v, "terminal")),
            ..Default::default()
        }
    }
}
impl State {
    /// Closes the form of a computer that was opened to be changed.
    fn changed(&mut self) -> Option<Edit> {
        let old = self.edit.take()?;
        self.abort();
        self.error.clear();
        self.guide = false;
        self.access = Access::Connect;
        Some(Edit::Put(self.form.clone(), old))
    }
    /// The list from the file. A computer that got another name in another window has it here
    /// as well from now on, or the next connection would bring the old one back.
    fn take(&mut self, list: Vec<Profile>) {
        let name = |id: &str| list.iter().find(|p| p.id() == id).map(|p| p.name.clone());
        // The form shows the name of the list until somebody types another one.
        let id = self.edit.clone().unwrap_or_else(|| self.form.id());
        let shown = self.saved(&id).is_some_and(|p| p.name == self.form.name);
        if let Some(name) = name(&id).filter(|_| shown) {
            self.form.name = name
        }
        let open = self.links.values_mut().map(|link| &mut link.profile);
        let own = self.own.iter_mut().map(|own| &mut own.profile);
        for profile in open.chain(own) {
            if let Some(name) = name(&profile.id()) {
                profile.name = name
            }
        }
        self.profiles = list
    }
    /// Changes the list here and in the file. `then` is done when it stands there.
    fn change(&mut self, edit: Edit, then: impl FnOnce() + Send + 'static) -> Task<Msg> {
        edit.apply(&mut self.profiles);
        self.save += 1;
        let n = self.save;
        devices::hand_over(edit);
        let save = || devices::save().inspect(|_| then());
        blocking(save, move |r| message(Ui::Saved(n, r)))
    }
    /// How often the list was changed here.
    pub(crate) fn turn(&self) -> u64 {
        self.save
    }
    /// Something is on its way that the next press would get in the way of.
    fn busy(&self) -> bool {
        self.testing || self.install.runs()
    }
    /// The saved computer that is being connected to.
    fn trying(&self) -> Option<String> {
        self.testing.then(|| self.form.id())
    }
    fn saved(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id() == id)
    }
    /// The form as it is cannot be used; the cursor goes where it is wrong.
    fn refuse(&mut self, (field, why): (u8, &str)) -> Task<Msg> {
        self.step = Step::Device;
        self.flaw = Some(field);
        self.error = why.into();
        operation::focus(way::FIELDS[field as usize])
    }
    /// What went wrong at the last try is over with the next step, but a changed key
    /// stays a warning until somebody has dealt with it.
    fn settle(&mut self) {
        if !transport::changed(&self.error) {
            self.error.clear()
        }
    }
    fn stop_reconnecting(&mut self, id: &str) {
        self.disconnected.insert(id.to_owned());
        self.auto_retries.remove(id);
        if self.form.id() == id && (self.testing || self.candidate.is_some()) {
            self.abort();
        }
    }

    fn failed_reconnect(&mut self, error: String, permanent: bool) {
        let id = self.form.id();
        if let Some((tries, _)) = self.auto_retries.get_mut(&id) {
            if permanent {
                *tries = GIVEN_UP;
            }
            // A network that is away comes back. With anything else more tries only do harm.
            let passes = !permanent && transport::passes(&error);
            if *tries >= if passes { returns::STEADY } else { TRIES } {
                self.retry_errors.insert(id, error);
            }
        }
        self.abort();
    }

    pub(crate) fn abort(&mut self) {
        self.generation += 1;
        self.automatic = false;
        self.testing = false;
        self.peers.clear();
        self.hint.clear();
        self.listing = false;
        if let Some(stop) = self.cancel.take() {
            stop.store(true, Ordering::Release)
        }
        self.candidate = None;
        self.chats.want = None;
        self.folders.rest();
        self.install.rest();
        self.hello = Value::Null;
    }
    pub fn close(&mut self) {
        self.abort();
        for link in self.links.values() {
            link.pipe.close()
        }
    }
}
impl App {
    pub fn ssh_link(&self) -> Option<&Link> {
        self.ssh.links.get(&self.current().ssh.as_ref()?.space)
    }
    pub(crate) fn ssh_profiles(&self) -> Vec<Profile> {
        self.ssh.profiles.clone()
    }
    /// Connects to a computer that is known, or with what the form says.
    /// `direct` goes on to the project of the last time.
    fn ssh_test(&mut self, known: Option<Profile>, direct: bool) -> Task<Msg> {
        self.projects = false;
        self.popup = None;
        if !self.settings_open() {
            self.return_page = Page::Chat
        }
        self.page = Page::Remote;
        self.settings_index = false;
        self.ssh.asleep = None;
        self.ssh_dial(known, direct)
    }
    /// A lost connection comes back by itself. The user goes on with what is in view,
    /// so neither the page nor the chat changes for it.
    pub(super) fn ssh_reconnect(&mut self, profile: Profile) -> Task<Msg> {
        let id = profile.id();
        if let Some((_, why)) = profile.flaw() {
            self.ssh.retry_errors.insert(id.clone(), why.into());
            self.ssh.auto_retries.insert(id, (GIVEN_UP, Instant::now()));
            return Task::none();
        }
        let phone = self.ssh.access == Access::Code;
        let dial = self.ssh_dial(Some(profile), true);
        self.ssh.automatic = true;
        self.ssh.access = if phone { Access::Code } else { Access::Connect };
        dial
    }
    fn ssh_dial(&mut self, known: Option<Profile>, direct: bool) -> Task<Msg> {
        let s = &mut self.ssh;
        s.abort();
        s.direct = direct;
        s.error.clear();
        s.flaw = None;
        s.doubt = None;
        s.access = Access::Ssh;
        if let Some(profile) = known {
            s.edit = None;
            s.guide = false;
            s.step = Step::Device;
            // A saved computer tells in its row how it goes.
            if s.saved(&profile.id()).is_some() {
                s.access = Access::Connect
            }
            s.form = profile;
        }
        s.form.named();
        let form = s.form.clone();
        if let Some(flaw) = form.flaw() {
            self.ssh.access = Access::Ssh;
            return self.ssh.refuse(flaw);
        }
        let cancel = Cancel::default();
        self.ssh.cancel = Some(cancel.clone());
        self.ssh.testing = true;
        let gen_id = self.ssh.generation;
        blocking(
            move || Pipe::connect(&form, cancel),
            move |r| message(Ui::Tested(gen_id, r)),
        )
    }
    pub fn ssh_event(&mut self, event: Ui) -> Task<Msg> {
        match &event {
            Ui::Forget(p) => self.close_tunnels(&p.id()),
            Ui::Disconnect(id) => self.close_tunnels(id),
            _ => {}
        }
        let state = &mut self.ssh;
        match event {
            Ui::Delivery(a) => return self.delivery_event(a),
            Ui::SyncNow(id, history) => return self.sync_now(id, history),
            Ui::Places(act) => return self.places_act(act),
            Ui::Kept(act) => return self.kept_act(act),
            Ui::Step(step) if state.guide && !state.busy() => {
                state.abort();
                state.settle();
                state.step = step;
            }
            Ui::Moved => state.moved = !state.moved,
            Ui::Anew => {
                state.abort();
                state.error = transport::UNKNOWN.into();
                state.step = Step::Verify
            }
            Ui::Next if !state.testing => match state.step {
                Step::Device => {
                    state.form.named();
                    if let Some(flaw) = state.form.flaw() {
                        return state.refuse(flaw);
                    }
                    state.abort();
                    state.step = Step::Key;
                }
                Step::Key => {
                    state.abort();
                    state.settle();
                    state.step = Step::Verify;
                }
                Step::Verify => return self.ssh_test(None, false),
            },
            // The list is open: this closes it.
            Ui::Peers if !state.peers.is_empty() || !state.hint.is_empty() => state.abort(),
            Ui::Peers if !state.listing => {
                let id = state.generation;
                state.listing = true;
                let dir = self.current().chat.cwd.clone();
                return blocking(
                    move || huddlemux_core::remote::ssh_devices(&dir, true),
                    move |r| message(Ui::Listed(id, r)),
                );
            }
            Ui::Listed(id, r) if state.generation == id && state.listing => {
                state.listing = false;
                state.hint.clear();
                match r {
                    Ok(v) if !v.is_empty() => state.peers = v,
                    Ok(_) => state.hint = "Çevrimiçi başka cihaz yok. Adresi elle yaz.".into(),
                    Err(e) => state.hint = e,
                }
            }
            Ui::PublicKey => {
                let id = state.generation;
                return blocking(wizard::public_key, move |r| message(Ui::PublicReady(id, r)));
            }
            Ui::PublicReady(id, r) if state.generation == id && state.guide => match r {
                Ok(key) => {
                    state.hint.clear();
                    let told = self.toast(Toast::new("Açık anahtar kopyalandı."));
                    return Task::batch([told, iced::clipboard::write(key)]);
                }
                Err(e) => state.hint = e,
            },

            Ui::Profiles(n, list) | Ui::Saved(n, Ok(Some(list))) if n == state.save => {
                return self.ssh_listed(list);
            }
            Ui::Saved(_, Err(e)) => state.error = e,
            Ui::Again => return self.wake_now(),
            Ui::Page(p) => {
                self.projects = false;
                self.popup = None;
                state.abort();
                state.asleep = None;
                // Nobody has to know the steps before the first computer.
                state.guide = p == Access::Ssh;
                state.step = Step::Device;
                state.access = p;
                state.error.clear();
                state.flaw = None;
                state.doubt = None;
                if p == Access::Ssh {
                    state.edit = None;
                    state.form = Profile::default()
                }
                return self.update(Msg::Page(Page::Remote));
            }
            Ui::Field(i, s) if !state.testing => {
                state.abort();
                state.error.clear();
                state.flaw = None;
                let f = &mut state.form;
                if i == HOST
                    && let Some((user, host)) = s.trim().split_once('@')
                {
                    let mut copy = f.clone();
                    copy.user = user.into();
                    copy.host = host.into();
                    copy.named();
                    if copy.validate().is_ok() {
                        *f = copy;
                        return Task::none();
                    }
                }
                let device = i == DEVICE;
                *match i {
                    NAME => &mut f.name,
                    HOST | DEVICE => &mut f.host,
                    USER => &mut f.user,
                    _ => &mut f.port,
                } = s;
                if device {
                    f.named()
                }
            }
            Ui::Edit(p) => {
                state.abort();
                state.asleep = None;
                state.access = Access::Ssh;
                state.guide = false;
                state.step = Step::Device;
                state.error.clear();
                state.flaw = None;
                state.doubt = None;
                state.edit = Some(p.id());
                state.form = p;
                return self.update(Msg::Page(Page::Remote));
            }
            Ui::Save if !state.testing => {
                state.form.named();
                if let Some(flaw) = state.form.flaw() {
                    return state.refuse(flaw);
                }
                let Some(edit) = state.changed() else {
                    return Task::none();
                };
                return Task::batch(self.ssh_put(edit));
            }
            Ui::Unfold(id) => {
                state.unfolded = (state.unfolded.as_ref() != Some(&id)).then_some(id);
                // The window of that computer may have kept something since.
                return self.kept_begin();
            }
            Ui::Doubt(id) => state.doubt = id,
            Ui::Forget(p) => {
                state.doubt = None;
                state.stop_reconnecting(&p.id());
                for l in state.links.values().filter(|v| v.profile.id() == p.id()) {
                    l.pipe.close()
                }
                state.revoke(&p.id());
                state.form = Profile::default();
                state.edit = None;
                // Also under the addresses that it had before.
                let ids = p.before.iter().cloned().chain([p.id()]);
                let mut tasks: Vec<_> = ids.map(|id| self.kept_forget(&id)).collect();
                tasks.extend(self.ssh_put(Edit::Forget(p.id())));
                return Task::batch(tasks);
            }
            Ui::Disconnect(id) => {
                state.stop_reconnecting(&id);
                for link in state.links.values().filter(|l| l.profile.id() == id) {
                    link.pipe.close()
                }
                state.revoke(&id);
                // A chat that is still being opened would connect again.
                state.stay();
                self.projects = false;
                return self.ssh_pulse();
            }
            Ui::Abort => state.abort(),
            Ui::Test(p) => {
                if let Some(profile) = &p
                    && let Some((key, _)) = self.ssh.links.iter().find(|(key, l)| {
                        l.profile.id() == profile.id()
                            && l.root == profile.last
                            && self.ssh_serves(key)
                    })
                {
                    let key = key.clone();
                    if let Some(t) = self
                        .tabs
                        .iter()
                        .rev()
                        .find(|t| t.ssh.as_ref().is_some_and(|s| s.space == key))
                    {
                        let id = t.id;
                        return Task::batch([
                            self.update(Msg::Focus(id)),
                            self.ssh_request(id, Op::List, json!({"op":"list"})),
                        ]);
                    }
                }
                let direct = p.is_some();
                return match p {
                    Some(p) if !self.ssh_stays(&p.id()) => self.ssh_window(p, false),
                    p => self.ssh_test(p, direct),
                };
            }
            Ui::Projects(p) => {
                return match self.ssh_stays(&p.id()) {
                    true => self.ssh_test(Some(p), false),
                    false => self.ssh_window(p, true),
                };
            }
            Ui::Opened(p, projects, done) => return self.ssh_opened(p, projects, done),
            Ui::Called(projects) => return self.ssh_called(projects),
            Ui::Comes(projects, turn, list) => return self.ssh_comes(projects, turn, list),
            Ui::CachedStory(id, serial, turn, session, cached) => {
                return self.ssh_cached_story(id, serial, turn, &session, cached);
            }
            Ui::ReviewQueue(id) if self.tabs[self.active].id == id => {
                return self.ssh_read(id, false);
            }
            Ui::Reconnect => {
                let Some(profile) = self.ssh_link().map(|l| l.profile.clone()) else {
                    return Task::none();
                };
                let id = profile.id();
                let why = self.ssh.retry_errors.remove(&id);
                self.ssh.auto_retries.remove(&id);
                // Only for what the user has to mend is there a page. Otherwise the chat stays
                // in view.
                if why.is_some_and(|why| !transport::passes(&why)) {
                    return self.ssh_test(Some(profile), true);
                }
                self.ssh.disconnected.remove(&id);
                self.ssh.auto_retries.insert(id, (1, Instant::now()));
                return self.ssh_reconnect(profile);
            }
            Ui::Tested(g, result) if g == state.generation => {
                state.testing = false;
                match result {
                    Err(e) => {
                        if state.automatic {
                            let permanent = transport::help_step(&e) != Step::Device;
                            state.failed_reconnect(e, permanent);
                            return Task::none();
                        }
                        if state.sleeps(&e) {
                            return Task::none();
                        }
                        state.moved = false;
                        state.step = transport::help_step(&e);
                        // What a press can mend is no error any more.
                        state.error = state.install.mends(e);
                        state.guide = true;
                        state.access = Access::Ssh;
                        // What is wrong may be what was saved.
                        let id = state.form.id();
                        if state.edit.is_none() && state.saved(&id).is_some() {
                            state.edit = Some(id)
                        }
                    }
                    Ok((pipe, hello)) => {
                        state.asleep = None;
                        state.candidate = Some(pipe);
                        state.hello = hello;
                        if state.direct
                            && !state.form.last.is_empty()
                            && items(&state.hello["projects"])
                                .iter()
                                .any(|p| p["id"] == state.form.last)
                        {
                            let id = state.form.last.clone();
                            return self.ssh_event(Ui::Select(id));
                        }
                        if state.automatic {
                            state.failed_reconnect("Proje değişti. Yeniden bağlan.".into(), true);
                            return Task::none();
                        }
                        state.access = Access::Ssh;
                        return self.ssh_reached();
                    }
                }
            }
            Ui::Select(id) if !state.busy() => {
                let Some(pipe) = state.candidate.clone() else {
                    return Task::none();
                };
                if !items(&state.hello["projects"])
                    .iter()
                    .any(|p| p["id"] == id)
                {
                    return Task::none();
                }
                let g = state.generation;
                state.testing = true;
                let req = json!({"op":"select","project":id});
                return blocking(
                    move || pipe.exchange(req).map(|(_, v)| v),
                    move |r| message(Ui::Selected(g, id.clone(), r)),
                );
            }
            Ui::Selected(g, root, reply) if g == state.generation => {
                state.testing = false;
                let data = match reply {
                    Ok(v) => v,
                    Err(e) => {
                        if state.automatic {
                            state.failed_reconnect(e, false);
                            return Task::none();
                        }
                        state.error = e;
                        return Task::none();
                    }
                };
                let dir = data["dir"].as_str().unwrap_or_default().to_string();
                if dir.is_empty()
                    || !items(&state.hello["projects"])
                        .iter()
                        .any(|p| p["dir"] == dir && p["id"] == root)
                {
                    if state.automatic {
                        state.failed_reconnect("Proje değişti. Yeniden bağlan.".into(), true);
                        return Task::none();
                    }
                    state.error = "Proje değişti. Yeniden bağlan.".into();
                    state.abort();
                    return Task::none();
                }
                let Some(pipe) = state.candidate.take() else {
                    return Task::none();
                };
                state.cancel = None;
                let quiet = std::mem::take(&mut state.automatic);
                let mut profile = state.form.clone();
                profile.last = root.clone();
                let space = format!("{}#{}", profile.id(), root);
                if !quiet || state.access != Access::Code {
                    state.access = Access::Connect
                }
                let edit = Edit::Front(profile.clone(), state.edit.take());
                // It listens for as long as the window is there, so nothing waits for its end.
                let [save, listen] = self.ssh_put(edit);
                if !self.ssh_stays(&profile.id()) {
                    // Now it is known, so it gets its window.
                    pipe.close();
                    self.ssh.abort();
                    let open = self.ssh_window(profile, false);
                    return Task::batch([listen, save.chain(open)]);
                }
                // What was updated over there only answers a new connection.
                let listen = Task::batch([listen, self.ssh_outgrow(&space)]);
                let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == space);
                let there = self.tabs.iter().find(there).map(|t| t.id);
                if let Some(id) = there.filter(|_| self.ssh_serves(&space)) {
                    pipe.close();
                    let focus = match quiet {
                        true => Task::none(),
                        false => self.update(Msg::Focus(id)),
                    };
                    return Task::batch([save, listen, focus]);
                }
                let granted = self.ssh.granted.contains(&space);
                let before = self.ssh.links.get(&space).filter(|_| granted);
                let line = before.map_or(g, |link| link.line);
                // Another lost connection must not begin before this one is in its place.
                self.ssh.testing = true;
                let save = Task::batch([save, self.ssh_leave(&space)]);
                let state = &mut self.ssh;
                state.testing = false;
                state.disconnected.remove(&profile.id());
                state.auto_retries.remove(&profile.id());
                state.retry_errors.remove(&profile.id());
                let rows = items(&data["list"]["sessions"]).to_vec();
                state.links.insert(
                    space.clone(),
                    Link {
                        asks: ask::whole(&state.hello),
                        queue: items(&state.hello["features"]).iter().any(|v| v == "queue"),
                        review: items(&state.hello["features"])
                            .iter()
                            .any(|v| v == "selected-review"),
                        focus: work::focuses(&state.hello),
                        steer: items(&state.hello["features"]).iter().any(|v| v == "steer"),
                        version: chats::version(&state.hello),
                        reached: profile.id(),
                        lacks: files::lacks(&state.hello),
                        tells: chats::tells(&state.hello),
                        follow: follow::There::of(&state.hello),
                        features: work::features(&state.hello),
                        profile,
                        root,
                        dir,
                        pipe,
                        generation: g,
                        line,
                        write_asked: granted,
                        providers: data["providers"].clone(),
                        accounts: crate::accounts::Known::told(&data),
                        rows: rows.clone(),
                        write: false,
                        grant_seq: 0,
                        input: String::new(),
                        list: Default::default(),
                        last_check: Instant::now(),
                    },
                );
                self.tasks &= quiet;
                let look = Task::batch([self.ssh_meet(&space), self.kept_prove(&space)]);
                let active = self.tabs[self.active].id;
                let mut focus_id = None;
                let mut reload = Vec::new();
                let mut missing = Vec::new();
                let can_resume = self.ssh.granted.contains(&space)
                    && self.ssh.links[&space].knows(lasting::RUNS);
                for tab in &mut self.tabs {
                    if tab.ssh.as_ref().is_none_or(|s| s.space != space) {
                        continue;
                    }
                    let known = moved::rejoin(tab, &space, &rows);
                    let target = tab.ssh.as_mut().unwrap();
                    if can_resume && target.uncertain && target.delivery.live_ticket().is_some() {
                        target.reattach = true;
                        tab.loading = true;
                    } else if known {
                        reload.push(tab.id)
                    } else if tab.chat.id.is_some() {
                        missing.push(tab.id)
                    }
                    if tab.id == active || known && focus_id.is_none() {
                        focus_id = Some(tab.id)
                    }
                }
                for i in 0..self.tabs.len() {
                    if self.tabs[i].ssh.as_ref().is_some_and(|s| s.space == space) {
                        self.offers_again(i, &space)
                    }
                }
                if quiet {
                    focus_id = Some(active)
                } else if focus_id.is_none() {
                    focus_id = missing.first().copied()
                }
                if let Some(id) = focus_id {
                    let show = match quiet {
                        true => self.ssh_wake_tab(id),
                        false => self.update(Msg::Focus(id)),
                    };
                    let mut tasks = vec![save, show];
                    tasks.extend(missing.into_iter().map(|id| self.ssh_rediscover(id)));
                    reload.sort_by_key(|tab| *tab != id);
                    for tab in reload {
                        tasks.push(self.ssh_read(tab, false));
                    }
                    let again = self.ssh_grant_again(&space);
                    let quota = if cfg!(test) {
                        Task::none()
                    } else {
                        self.ask_quotas()
                    };
                    return Task::batch([listen, again, quota, Task::batch(tasks).chain(look)]);
                }
                let there = items(&data["providers"]).iter();
                let there = there.filter(|p| p["installed"] == true);
                let mut there = there.filter_map(|p| provider(&get(p, "bin")));
                let conn = self
                    .prefs
                    .fixed_partner()
                    .filter(|c| there.clone().any(|there| there == *c))
                    .or_else(|| there.next())
                    .unwrap_or(Connection::Codex);
                let id = self.ssh_tab(&space, conn, None);
                let shown = Task::batch([save, self.update(Msg::Focus(id))]);
                let again = self.ssh_grant_again(&space);
                let quota = if cfg!(test) {
                    Task::none()
                } else {
                    self.ask_quotas()
                };
                return Task::batch([listen, again, quota, shown.chain(look)]);
            }
            Ui::Rediscovered(g, id, space, want, answer) => {
                return self.ssh_rediscovered(g, id, &space, want, answer);
            }
            Ui::Open(key) => return self.ssh_open(key),
            Ui::Menu(chosen, y) => {
                self.ssh.chosen = Some(chosen);
                return self.update(Msg::Popup(Some(crate::app::Popup::Far(y))));
            }
            Ui::Local if self.is_far() => {}
            Ui::Local => {
                if let Some(tab) = self.tabs.iter().rev().find(|t| t.ssh.is_none()) {
                    return self.update(Msg::Focus(tab.id));
                }
                self.serial += 1;
                let partner = self.prefs.first_partner().unwrap_or(Connection::Codex);
                let chat = self.fresh_chat(partner, self.prefs.dir.clone());
                let mut tab = Tab::new(self.serial, chat, "Yeni sohbet".into());
                self.begin_mode(&mut tab);
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                return self.activate();
            }
            Ui::Refresh => {
                self.projects = false;
                let t = self.current();
                if t.chat.id.is_some()
                    && t.ssh
                        .as_ref()
                        .is_some_and(|s| s.key == 0 && !s.reattach && !s.lost)
                    && self.ssh_link().is_some_and(|link| {
                        link.knows(huddlemux_core::remote::bridge::search::FEATURE)
                    })
                {
                    return self.ssh_rediscover(t.id);
                }
                return self.ssh_request(self.current().id, Op::List, json!({"op":"list"}));
            }
            Ui::Revoke(id) => {
                if self.popup != Some(crate::app::Popup::SshAccess(id)) || self.current().id != id {
                    return Task::none();
                }
                self.close_popup();
                return self.ssh_event(Ui::Grant(false));
            }
            Ui::Grant(write) => {
                // What the user has said counts, also when the connection breaks now.
                let space = self.current().ssh.as_ref().map(|s| s.space.clone());
                let mut kept = Task::none();
                if let Some(space) = space {
                    if !write {
                        kept = self.kept_close(&space)
                    }
                    match write {
                        true => {
                            self.ssh.shut.remove(&space);
                            self.ssh.granted.insert(space)
                        }
                        false => {
                            for s in self
                                .tabs
                                .iter_mut()
                                .filter_map(|t| t.ssh.as_mut())
                                .filter(|s| s.space == space)
                            {
                                s.delivery.revoke();
                            }
                            self.ssh.granted.remove(&space)
                        }
                    };
                }
                let id = self.current().id;
                let told = json!({"op":"grant","write":write});
                return Task::batch([self.ssh_request(id, Op::Grant, told), kept]);
            }
            Ui::Handoff => {
                let takes = self.takes_over();
                let t = self.tab().ssh.as_mut();
                let Some(t) = t.filter(|s| s.released || takes) else {
                    return Task::none();
                };
                t.taken = std::mem::take(&mut t.terminal);
                t.released = false;
                t.previous = true;
                let id = self.current().id;
                return self.ssh_request(id, Op::List, json!({"op":"list"}));
            }
            Ui::Pulse => return self.ssh_pulse(),
            Ui::Chats(event) => return self.chats_event(event),
            Ui::Folders(event) => return self.folders_event(event),
            Ui::Install(event) => return self.install_event(event),
            Ui::Result(g, space, id, turn, Op::List, result) => {
                let space = self.ssh.heard(g, space);
                let look = self.ssh_look(&space);
                let listed = self.ssh_reply(g, &space, id, turn, Op::List, result);
                return Task::batch([listed, look]);
            }
            Ui::Brought(id, n, done) => self.files_brought(id, n, done),
            Ui::Fetched(n, done) => return self.fetched(n, done),
            Ui::FetchStop => return self.fetch_stops(),
            Ui::Result(g, space, id, _, Op::Account(to, sends), result) => {
                let space = self.ssh.heard(g, space);
                return self.far_changed(&space, id, (to, sends), result.map(|(_, v)| v));
            }
            Ui::Result(g, space, id, turn, op, result) => {
                let space = self.ssh.heard(g, space);
                let (ended, read) = (op == Op::Poll, matches!(op, Op::Read(_)));
                let told = self.ssh_reply(g, &space, id, turn, op, result);
                return match (ended, read) {
                    (true, _) => Task::batch([told, self.asks_touched(id)]),
                    (_, true) => Task::batch([told, self.finds_turns(id)]),
                    _ => told,
                };
            }
            _ => (),
        }
        Task::none()
    }
    fn ssh_tab(&mut self, space: &str, conn: Connection, row: Option<&Value>) -> u64 {
        self.serial += 1;
        let mut chat = Chat::at(conn, Default::default(), None).expect("empty");
        chat.thinking = self.prefs.detail;
        if let Some(row) = row {
            let id = get(row, "session");
            if safe_id(&id) {
                chat.id = Some(id)
            }
            let model = get(row, "model");
            if !model.is_empty() {
                chat.model = Some(model)
            }
            chat.account = crate::accounts::named(row);
        }
        let mut tab = Tab::new(
            self.serial,
            chat,
            row.map_or_else(|| "Yeni sohbet".into(), |v| get(v, "title")),
        );
        let knows = |word| self.ssh.links.get(space).is_some_and(|l| l.knows(word));
        tab.ssh = Some(Target {
            modes: knows("modes"),
            frees: knows(huddlemux_core::mode::AGENTS),
            hears: knows(huddlemux_core::remote::bridge::OWN_TURNS),
            rules: knows(huddlemux_core::remote::bridge::RULES),
            ..Target::listed(space, row)
        });
        if row.is_none() {
            self.begin_there(&mut tab)
        }
        self.apply_bypass_policy(&mut tab);
        if let Some(opts) = self.cached_acp_options(conn, Some(space), tab.chat.model.as_deref()) {
            tab.options = opts;
        }
        self.tabs.push(tab);
        if self.is_far() {
            // The empty chat that every start brings is not needed any more.
            self.tabs.retain(|t| t.ssh.is_some());
            self.active = self.active.min(self.tabs.len() - 1)
        }
        self.serial
    }
    fn ssh_open(&mut self, key: u64) -> Task<Msg> {
        let Some(target) = &self.current().ssh else {
            return Task::none();
        };
        let space = target.space.clone();
        let Some(row) = self
            .ssh_link()
            .and_then(|l| l.rows.iter().find(|r| number(r, "key") == key))
            .cloned()
        else {
            return Task::none();
        };
        let Some(conn) = provider(&get(&row, "provider")) else {
            return Task::none();
        };
        if let Some(t) = self.tabs.iter().find(|t| {
            t.ssh
                .as_ref()
                .is_some_and(|s| s.space == space && s.key == key)
        }) {
            let id = t.id;
            return self.update(Msg::Focus(id));
        }
        if let Some(t) = self.tabs.iter().find(|t| {
            t.ssh
                .as_ref()
                .is_some_and(|s| s.space == space && s.key == 0)
                && t.chat.connection == conn
                && t.chat.id.as_ref().is_some_and(|id| row["session"] == *id)
        }) {
            let id = t.id;
            return Task::batch([self.update(Msg::Focus(id)), self.ssh_bind_row(id, &row)]);
        }
        let id = self.ssh_tab(&space, conn, Some(&row));
        self.meets(id);
        Task::batch([self.update(Msg::Focus(id)), self.ssh_read(id, false)])
    }
    pub fn ssh_new(&mut self, c: Connection) -> Task<Msg> {
        let Some(s) = &self.current().ssh else {
            return Task::none();
        };
        if c.api() {
            self.tab().error = "SSH’ta yerel API anahtarı kullanılmaz.".into();
            return Task::none();
        }
        let space = s.space.clone();
        if let Some(t) = self.tabs.iter().rev().find(|t| {
            t.ssh
                .as_ref()
                .is_some_and(|s| s.space == space && s.key == 0)
                && t.welcome()
                && t.chat.fork.is_none()
                && t.chat.connection == c
                && t.draft.text().is_empty()
                && !t.laden()
        }) {
            return self.update(Msg::Focus(t.id));
        }
        let id = self.ssh_tab(&space, c, None);
        self.update(Msg::Focus(id))
    }
    /// Last measured SSH round-trip time in milliseconds for the active tab, if any.
    pub(crate) fn ssh_latency_ms(&self) -> Option<u32> {
        let space = &self.current().ssh.as_ref()?.space;
        self.ssh.links.get(space)?.pipe.latency_ms()
    }
}
