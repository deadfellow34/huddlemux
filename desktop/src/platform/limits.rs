//! Desktop overrides for foreground chats. Missing entries keep the CLI defaults.
use huddlemux_core::{
    connection::{Connection, Profile},
    json::Value,
};
use std::{collections::BTreeMap, num::NonZeroU8};

pub const SUPPORTED: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentLimits(BTreeMap<(Connection, bool), NonZeroU8>);

impl AgentLimits {
    pub fn get(&self, conn: Connection, ssh: bool) -> Option<NonZeroU8> {
        self.0.get(&(conn, ssh)).copied()
    }

    pub fn set(&mut self, conn: Connection, ssh: bool, value: Option<NonZeroU8>) {
        if !SUPPORTED.contains(&conn) {
            return;
        }
        if let Some(n) = value {
            self.0.insert((conn, ssh), n);
        } else {
            self.0.remove(&(conn, ssh));
        }
    }

    pub(super) fn parse(v: &Value<'_>) -> Self {
        let mut limits = Self::default();
        for conn in SUPPORTED {
            let key = conn.provider().bin();
            limits.set(conn, false, v["local"][key].number());
            limits.set(conn, true, v["ssh"][key].number());
        }
        limits
    }

    pub(super) fn encode(&self) -> serde_json::Value {
        let mut out = serde_json::json!({});
        for (&(conn, ssh), n) in &self.0 {
            out[if ssh { "ssh" } else { "local" }][conn.provider().bin()] = serde_json::json!(n);
        }
        out
    }
}
