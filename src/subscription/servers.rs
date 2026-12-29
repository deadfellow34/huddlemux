//! Which MCP servers the assistant of a chat has, asked beside the turns: Claude Code by control
//! requests, Codex by its App Server. Whatever is not answered leaves the list as it was.
use super::{Pipe, beside};
use crate::{
    json::{Value, quote},
    model::Provider,
    servers::{MAX, NAME, Order, Server, State, WHY},
    stream::{Event, Sink},
};
use std::time::{Duration, Instant};

/// The name of the question how the servers are.
const LOOK: &str = "huddlemux-servers";
/// An order is told apart from the others by the number behind it.
const ORDER: &str = "huddlemux-server-";
/// So long an answer may take. A server that starts can take a while.
const SILENT: Duration = Duration::from_secs(45);
/// Claude Code does not tell when a server has started, so it is asked again after so many
/// seconds, and then no more.
const AGAIN: [u64; 5] = [2, 4, 8, 16, 30];
const NO_REPLY: &str = "timeout";

struct Asked {
    id: String,
    order: Order,
    /// How the server was, for when the order fails.
    before: Server,
    at: Instant,
}
#[derive(Default)]
pub(super) struct Board {
    rows: Vec<Server>,
    /// The names by which the assistant knows them, in the same order.
    raw: Vec<String>,
    asked: Vec<Asked>,
    looked: Option<Instant>,
    due: Option<Instant>,
    looks: usize,
    number: u32,
    /// Failures that a turn reads once more, as they were kept for it.
    kept: Vec<String>,
}
fn claude(status: &str) -> Option<State> {
    Some(match status {
        "connected" => State::Ready,
        "failed" => State::Failed,
        "needs-auth" => State::Login,
        "pending" => State::Starting,
        "disabled" => State::Off,
        _ => return None,
    })
}
fn codex(status: &str) -> Option<State> {
    Some(match status {
        "ready" | "connected" => State::Ready,
        "failed" => State::Failed,
        "authenticationRequired" => State::Login,
        "starting" => State::Starting,
        "cancelled" | "notStarted" => State::Later,
        "disabled" => State::Off,
        _ => return None,
    })
}
/// How many tools a server has. Claude Code tells them as a list, Codex by name.
fn tools(v: &Value<'_>) -> Option<u32> {
    match v {
        Value::Array(all) => u32::try_from(all.len()).ok(),
        Value::Object(all) => u32::try_from(all.len()).ok(),
        _ => None,
    }
}
impl Board {
    pub(super) fn rows(&self) -> &[Server] {
        &self.rows
    }
    /// Something is still to be asked or answered.
    pub(super) fn busy(&self) -> bool {
        !self.asked.is_empty() || self.looked.is_some() || self.due.is_some()
    }
    fn place(&mut self, raw: &str) -> Option<usize> {
        if let Some(at) = self.raw.iter().position(|name| name == raw) {
            return Some(at);
        }
        let name = beside::shown(raw, NAME);
        if name.is_empty() || self.rows.len() >= MAX || self.rows.iter().any(|s| s.name == name) {
            return None;
        }
        self.raw.push(raw.into());
        self.rows.push(Server {
            name,
            ..Server::default()
        });
        Some(self.rows.len() - 1)
    }
    /// What waits for an answer is not overwritten by what was true before it.
    fn waits(&self, at: usize) -> bool {
        let name = &self.rows[at].name;
        self.asked.iter().any(|a| a.order.name() == name)
    }
    fn set(&mut self, at: usize, state: State, why: &str) {
        let row = &mut self.rows[at];
        if row.state != state {
            row.tools = None
        }
        row.state = state;
        row.why = match state {
            State::Failed => beside::shown(why, WHY),
            _ => String::new(),
        }
    }
    /// Only these are there now.
    fn retain(&mut self, names: &[&str]) {
        let stays: Vec<_> = self.raw.iter().map(|n| names.contains(&&**n)).collect();
        let mut stay = stays.iter();
        self.rows.retain(|_| stay.next().is_some_and(|s| *s));
        let mut stay = stays.iter();
        self.raw.retain(|_| stay.next().is_some_and(|s| *s))
    }
    fn look_soon(&mut self) {
        (self.due, self.looks) = (Some(Instant::now()), 0)
    }
    /// The list of Claude Code, from the start of a turn or as the answer to a question. Only
    /// the answer tells the reasons and the tools. True when it is another one.
    fn told(&mut self, list: &Value<'_>, whole: bool) -> bool {
        let old = self.rows.clone();
        let list = list.items();
        let names: Vec<_> = list.iter().map(|s| s["name"].text()).collect();
        self.retain(&names);
        for server in list {
            let Some(state) = claude(server["status"].text()) else {
                continue;
            };
            let Some(at) = self.place(server["name"].text()) else {
                continue;
            };
            if self.waits(at) {
                continue;
            }
            let why = match whole {
                true => server["error"].text().to_owned(),
                false if self.rows[at].state == state => self.rows[at].why.clone(),
                false => String::new(),
            };
            self.set(at, state, &why);
            self.rows[at].switch = true;
            if whole && state == State::Ready {
                self.rows[at].tools = tools(&server["tools"])
            }
        }
        old != self.rows
    }
    /// Claude Code begins a turn.
    pub(super) fn claude(&mut self, init: &Value<'_>) -> bool {
        let new = self.told(&init["mcp_servers"], false);
        if new {
            self.look_soon()
        }
        new
    }
    /// One server of Codex has started or has failed. `kept`: a turn reads the same line again.
    pub(super) fn codex(&mut self, v: &Value<'_>, thread: Option<&str>, kept: bool) -> bool {
        let p = &v["params"];
        let of = p["threadId"].text();
        if v["method"].text() != "mcpServer/startupStatus/updated"
            || thread.is_some_and(|own| !of.is_empty() && of != own)
        {
            return false;
        }
        let (name, status) = (p["name"].text(), p["status"].text());
        if status == "failed" {
            if kept {
                self.kept.push(name.into())
            } else if let Some(at) = self.kept.iter().position(|n| n == name) {
                self.kept.remove(at);
                return false;
            }
        }
        let state = match p["failureReason"].text() {
            "reauthenticationRequired" => Some(State::Login),
            _ => codex(status),
        };
        let known = self.rows.len();
        let Some((state, at)) = state.and_then(|state| Some((state, self.place(name)?))) else {
            return false;
        };
        let old = self.rows[at].clone();
        self.set(at, state, beside::reason(p["error"].text()));
        // An older version starts all servers once more for whoever asks for the list. That
        // one does not say either whose server it was.
        let starts = self.rows.iter().any(|s| s.state == State::Starting);
        if !starts && !of.is_empty() {
            self.look_soon()
        }
        known != self.rows.len() || old != self.rows[at]
    }
    fn listed(&mut self, list: &Value<'_>) -> bool {
        let old = self.rows.clone();
        for server in list.items() {
            let Some(at) = self.place(server["name"].text()) else {
                continue;
            };
            if self.waits(at) {
                continue;
            }
            let known = codex(server["runtimeStatus"].text());
            let signed = server["authStatus"].text() != "notLoggedIn";
            let state = known.unwrap_or(match self.rows[at].state {
                State::Ready => State::Ready,
                _ if !signed => State::Login,
                State::Starting => State::Later,
                state => state,
            });
            // The reason came when it failed. This list does not know it.
            let why = match server["toolsError"].text() {
                "" => self.rows[at].why.clone(),
                why => beside::reason(why).to_owned(),
            };
            self.set(at, state, &why);
            if state == State::Ready && server["toolsError"].text().is_empty() {
                self.rows[at].tools = tools(&server["tools"])
            }
        }
        old != self.rows
    }
    /// An answer to one of these questions. None: the line is about something else.
    pub(super) fn heard(&mut self, v: &Value<'_>) -> Option<bool> {
        let ours = v["type"].text() == "control_response";
        let answer = if ours { &v["response"] } else { v };
        let id = answer[if ours { "request_id" } else { "id" }].text();
        let failed = v["error"].exists() || answer["subtype"].text() == "error";
        if id == LOOK {
            self.looked = None;
            return Some(match (failed, ours) {
                (true, _) => false,
                (_, false) => self.listed(&v["result"]["data"]),
                (_, true) => {
                    let new = self.told(&answer["response"]["mcpServers"], true);
                    self.wait_for_starting();
                    new
                }
            });
        }
        if !id.starts_with(ORDER) {
            return None;
        }
        let Some(at) = self.asked.iter().position(|a| a.id == id) else {
            // It came too late.
            return Some(false);
        };
        let asked = self.asked.remove(at);
        let why = match &answer["error"] {
            Value::Object(_) => answer["error"]["message"].text(),
            error => error.text(),
        };
        if failed {
            self.fails(asked, why)
        } else if !ours {
            // Codex reads its settings again and connects at the next turn.
            let failed = |s: &&mut Server| matches!(s.state, State::Failed | State::Starting);
            for row in self.rows.iter_mut().filter(failed) {
                (row.state, row.why) = (State::Later, String::new())
            }
        } else {
            self.look_soon()
        }
        Some(true)
    }
    fn wait_for_starting(&mut self) {
        let starts = self.rows.iter().any(|s| s.state == State::Starting);
        if let Some(wait) = AGAIN.get(self.looks).filter(|_| starts) {
            self.looks += 1;
            self.due = Some(Instant::now() + Duration::from_secs(*wait))
        }
    }
    fn fails(&mut self, asked: Asked, why: &str) {
        let Some(at) = self.rows.iter().position(|s| s.name == asked.before.name) else {
            return;
        };
        self.rows[at] = asked.before;
        // One that could not be switched off is still there.
        if asked.order != Order::Switch(self.rows[at].name.clone(), false) {
            self.set(at, State::Failed, why)
        }
    }
    /// What the assistant is asked for this. None: it has no such server, or cannot do it.
    pub(super) fn order(&mut self, order: Order, provider: Provider) -> Option<String> {
        let at = self.rows.iter().position(|s| s.name == order.name())?;
        if self.waits(at) {
            return None;
        }
        self.number += 1;
        let id = format!("{ORDER}{}", self.number);
        let name = quote(&self.raw[at]);
        let line = match (&order, provider) {
            (Order::Again(_), Provider::Codex) => {
                format!(r#"{{"method":"config/mcpServer/reload","id":"{id}"}}"#)
            }
            (Order::Again(_), Provider::Claude) => {
                control(&id, &format!(r#""mcp_reconnect","serverName":{name}"#))
            }
            (Order::Switch(_, on), Provider::Claude) => {
                let what = format!(r#""mcp_toggle","serverName":{name},"enabled":{on}"#);
                control(&id, &what)
            }
            _ => return None,
        };
        let before = self.rows[at].clone();
        let off = matches!(order, Order::Switch(_, false));
        self.set(at, if off { State::Off } else { State::Starting }, "");
        self.asked.push(Asked {
            id,
            order,
            before,
            at: Instant::now(),
        });
        Some(line)
    }
    /// The question that is due now. True when an order was given up.
    fn tick(&mut self, provider: Provider, thread: &str) -> (Option<String>, bool) {
        let silent = |at: Instant| at.elapsed() >= SILENT;
        self.looked = self.looked.filter(|at| !silent(*at));
        let late = self.asked.iter().position(|a| silent(a.at));
        if let Some(at) = late {
            let asked = self.asked.remove(at);
            self.fails(asked, NO_REPLY)
        }
        let due = self.due.is_some_and(|at| at <= Instant::now());
        if !due || self.looked.is_some() || provider == Provider::Codex && thread.is_empty() {
            return (None, late.is_some());
        }
        (self.due, self.looked) = (None, Some(Instant::now()));
        let line = match provider {
            Provider::Codex => format!(
                r#"{{"method":"mcpServerStatus/list","id":"{LOOK}","params":{{"threadId":{},"detail":"toolsAndAuthOnly","limit":{MAX}}}}}"#,
                quote(thread)
            ),
            _ => control(LOOK, r#""mcp_status""#),
        };
        (Some(line), late.is_some())
    }
}
fn control(id: &str, what: &str) -> String {
    format!(r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":{what}}}}}"#)
}
impl Pipe {
    /// The servers as they are now, for whoever shows the chat.
    pub(super) fn tell_servers(&self, out: &mut dyn Sink) {
        if self.told.is_some() {
            out.event(Event::Servers(self.servers.rows().to_vec()))
        }
    }
    /// A line of Codex, while somebody waits for something else.
    pub(super) fn hear_servers(&mut self, v: &Value<'_>, own: Option<&str>, out: &mut dyn Sink) {
        if self.servers.codex(v, own, false) {
            self.tell_servers(out)
        }
    }
    /// An answer about the servers.
    pub(super) fn servers_heard(&mut self, v: &Value<'_>, out: &mut dyn Sink) -> bool {
        let heard = self.servers.heard(v);
        if heard == Some(true) {
            self.tell_servers(out)
        }
        heard.is_some()
    }
    /// Asks what is due. True when the list has changed.
    pub(super) fn tend_servers(
        &mut self,
        provider: Provider,
        thread: &str,
    ) -> Result<bool, String> {
        // Nobody looks at a chat in the background.
        if self.told.is_none() || !self.servers.busy() {
            return Ok(false);
        }
        let (line, new) = self.servers.tick(provider, thread);
        line.map_or(Ok(()), |line| self.send(&line))?;
        Ok(new)
    }
    /// The same during a turn, with what the user wants of a server meanwhile.
    pub(super) fn servers_asked(
        &mut self,
        provider: Provider,
        thread: &str,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        let mut new = false;
        while let Some(order) = out.take_server() {
            if let Some(line) = self.servers.order(order, provider) {
                self.send(&line)?;
                new = true
            }
        }
        if self.tend_servers(provider, thread)? || new {
            self.tell_servers(out)
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
