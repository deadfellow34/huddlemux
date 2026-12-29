//! Desktop overrides for foreground chats. Missing entries keep the CLI defaults.
use huddlemux_core::{
    connection::{Connection, Profile},
    hands::Choice,
    json::Value,
};
use std::{collections::BTreeMap, num::NonZeroU8};

pub const SUPPORTED: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentLimits {
    most: BTreeMap<(Connection, bool), NonZeroU8>,
    /// No sub-agents at all: here, and over SSH.
    off: [bool; 2],
    /// Who does the sub-agents of Claude Code, here and over SSH.
    pub hands: Choice,
}

impl AgentLimits {
    pub fn get(&self, conn: Connection, ssh: bool) -> Option<NonZeroU8> {
        self.most.get(&(conn, ssh)).copied()
    }

    pub fn off(&self, ssh: bool) -> bool {
        self.off[usize::from(ssh)]
    }

    pub fn set_off(&mut self, ssh: bool, off: bool) {
        self.off[usize::from(ssh)] = off
    }

    pub fn set(&mut self, conn: Connection, ssh: bool, value: Option<NonZeroU8>) {
        if !SUPPORTED.contains(&conn) {
            return;
        }
        if let Some(n) = value {
            self.most.insert((conn, ssh), n);
        } else {
            self.most.remove(&(conn, ssh));
        }
    }

    pub(super) fn parse(v: &Value<'_>) -> Self {
        let mut limits = Self::default();
        for conn in SUPPORTED {
            let key = conn.provider().bin();
            limits.set(conn, false, v["local"][key].number());
            limits.set(conn, true, v["ssh"][key].number());
        }
        limits.off = [v["off"]["local"].yes(), v["off"]["ssh"].yes()];
        limits.hands = Choice::decode(&v["hands"]);
        limits
    }

    pub(super) fn encode(&self) -> serde_json::Value {
        let mut out = serde_json::json!({});
        for (&(conn, ssh), n) in &self.most {
            out[if ssh { "ssh" } else { "local" }][conn.provider().bin()] = serde_json::json!(n);
        }
        for ssh in [false, true].into_iter().filter(|ssh| self.off(*ssh)) {
            out["off"][if ssh { "ssh" } else { "local" }] = serde_json::json!(true);
        }
        if self.hands != Choice::default() {
            out["hands"] = serde_json::from_str(&self.hands.encode()).unwrap_or_default()
        }
        out
    }
}
