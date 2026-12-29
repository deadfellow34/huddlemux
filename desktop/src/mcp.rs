//! The MCP servers of the open chat as its assistant tells of them: a part of the details, and
//! a small mark under the message box for one that has failed. The page "Araçlar" changes the
//! files in which they stand; here is what became of them in this chat.
use crate::{
    app::{App, Msg, Tab},
    details, panel,
    ssh::Op,
};
use huddlemux_core::{
    connection::Connection,
    json,
    model::Provider,
    remote::bridge::MCP,
    servers::{Order, Server, State, decode},
};
use iced::Task;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;
mod view;

/// The part of the details that lists them.
pub(crate) const PART: &str = "mcp";
/// How long a button waits for the assistant.
const WAITS: Duration = Duration::from_secs(50);
/// After an answer nobody asks another computer for anything, so this list asks by itself
/// while something in it is on its way.
const PAUSE: Duration = Duration::from_millis(1500);
const TIMES: u8 = 40;

#[derive(Clone, Debug)]
pub enum Act {
    Order(Order),
    /// Opens the panel at the list.
    Show,
    /// All of them, or only the first ones.
    All,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Mcp(act)
    }
}
#[derive(Default)]
pub(crate) struct Servers {
    /// They belong to this assistant. After a change to another one they count no longer.
    of: Option<Connection>,
    rows: Vec<Server>,
    /// The assistant has no process now, so nobody can do anything with them.
    asleep: bool,
    all: bool,
    /// Failures that the user has looked at.
    seen: Vec<String>,
    /// What the user has pressed last.
    pressed: Option<(Order, Instant)>,
    /// The other computer did not take it.
    refused: bool,
    asked: Option<Instant>,
    times: u8,
}
impl Servers {
    fn told(&mut self, of: Connection, rows: Vec<Server>) {
        if self.of != Some(of) {
            *self = Self::default()
        }
        self.of = Some(of);
        self.asleep = rows.is_empty();
        if self.asleep {
            self.pressed = None;
            return;
        }
        if rows != self.rows {
            (self.pressed, self.refused) = (None, false)
        }
        // One that works again and fails later is news.
        let fails = |name: &String| rows.iter().any(|s| s.name == *name && failed(s));
        self.seen.retain(fails);
        self.rows = rows
    }
    fn waits(&self) -> bool {
        self.pressed
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < WAITS)
    }
    /// The list of another computer is asked for once, and again while something is under way.
    fn due(&self) -> bool {
        let Some(asked) = self.asked else { return true };
        let starts = self.rows.iter().any(|s| s.state == State::Starting);
        (starts && !self.asleep || self.waits()) && self.times < TIMES && asked.elapsed() >= PAUSE
    }
}
fn failed(server: &Server) -> bool {
    server.state == State::Failed
}
/// The assistants that tell of them.
fn tells(connection: Connection) -> bool {
    connection.subscription() && matches!(connection.provider(), Provider::Claude | Provider::Codex)
}
fn question(order: Option<&Order>) -> Value {
    match order {
        None => json!({"op":MCP}),
        Some(Order::Again(name)) => json!({"op":MCP,"server":name,"again":true}),
        Some(Order::Switch(name, on)) => json!({"op":MCP,"server":name,"on":on}),
    }
}
/// What another computer has told of them. None: nothing.
fn read(v: &Value) -> Option<Vec<Server>> {
    let rows = v["servers"].is_array().then(|| v["servers"].to_string())?;
    json::parse(rows.as_bytes()).map(|v| decode(&v))
}

impl Tab {
    pub(crate) fn servers(&self) -> &[Server] {
        let ours = self.servers.of == Some(self.chat.connection);
        if ours { &self.servers.rows } else { &[] }
    }
    /// The assistant is there and takes an order.
    fn servers_live(&self) -> bool {
        let there = match &self.ssh {
            Some(s) => !s.lost,
            None => self.worker.is_some(),
        };
        there && !self.servers.asleep
    }
    pub(crate) fn servers_are(&mut self, rows: Vec<Server>) {
        self.servers.told(self.chat.connection, rows)
    }
    /// They come with each poll of an answer. An older host tells of none.
    pub(crate) fn servers_there(&mut self, v: &Value) {
        if let Some(rows) = read(v) {
            self.servers_are(rows)
        }
    }
    /// The names of those that failed and that the user has not looked at.
    fn unseen(&self) -> impl Iterator<Item = &Server> {
        let seen = |s: &&Server| !self.servers.seen.contains(&s.name);
        self.servers().iter().filter(|s| failed(s)).filter(seen)
    }
}
impl App {
    /// The host of the open chat has a program that does not know them yet.
    fn servers_unknown(&self) -> bool {
        let t = self.current();
        let link = self.ssh_link().filter(|_| t.ssh.is_some());
        tells(t.chat.connection) && link.is_some_and(|link| !link.knows(MCP))
    }
    pub(crate) fn servers_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Order(order) => self.server_order(order),
            Act::All => {
                let s = &mut self.tab().servers;
                s.all = !s.all;
                Task::none()
            }
            Act::Show => {
                let t = self.tab();
                let names: Vec<_> = t.unseen().map(|s| s.name.clone()).collect();
                t.servers.seen.extend(names);
                let open = match self.panel_shows(panel::Tab::Details) {
                    true => Task::none(),
                    false => self.update(details::Act::Open.into()),
                };
                open.chain(self.reveal_part(PART))
            }
        }
    }
    fn server_order(&mut self, order: Order) -> Task<Msg> {
        let t = self.tab();
        let known = t.servers().iter().any(|s| s.name == order.name());
        if !known || !t.servers_live() || t.servers.waits() {
            return Task::none();
        }
        let s = &mut t.servers;
        (s.pressed, s.refused) = (Some((order.clone(), Instant::now())), false);
        (s.asked, s.times) = (Some(Instant::now()), 0);
        let id = t.id;
        if t.ssh.is_some() {
            return self.ssh_request(id, Op::Servers(true), question(Some(&order)));
        }
        if let Some(worker) = &t.worker {
            worker.order(order)
        }
        Task::none()
    }
    /// Whether the list of the open chat on another computer has to be asked for now. The
    /// polls of an answer bring it by themselves.
    pub(crate) fn far_servers_due(&mut self) -> Option<(u64, Op, Value)> {
        let shown = self.panel_shows(panel::Tab::Details) && !self.detail_folded(PART);
        let unknown = self.servers_unknown();
        let t = self.current();
        let s = t.ssh.as_ref()?;
        let still = !t.busy && !t.loading && !s.starting && !s.polling && !s.lost && s.key != 0;
        if !shown || unknown || !still || !tells(t.chat.connection) || !t.servers.due() {
            return None;
        }
        let t = self.tab();
        t.servers.asked = Some(Instant::now());
        t.servers.times = t.servers.times.saturating_add(1);
        Some((t.id, Op::Servers(false), question(None)))
    }
    pub(crate) fn servers_told(&mut self, id: u64, order: bool, told: Result<&Value, &str>) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        match told {
            Ok(v) => t.servers_there(v),
            Err(_) if order => (t.servers.pressed, t.servers.refused) = (None, true),
            // It is asked for again when somebody looks the next time.
            Err(_) => (),
        }
    }
}
