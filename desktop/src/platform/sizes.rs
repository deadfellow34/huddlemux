//! The context size that new chats of an assistant begin with. A missing entry leaves it to
//! the assistant.
use huddlemux_core::{connection::Connection, context_size::Size, json::Value};
use std::collections::BTreeMap;

/// For the others nobody can choose it.
pub const SUPPORTED: [Connection; 2] = [Connection::Claude, Connection::Codex];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sizes(BTreeMap<Connection, Size>);

impl Sizes {
    pub fn get(&self, conn: Connection) -> Size {
        self.0.get(&conn).copied().unwrap_or_default()
    }
    pub fn set(&mut self, conn: Connection, size: Size) {
        if size == Size::Auto || !SUPPORTED.contains(&conn) {
            self.0.remove(&conn);
        } else {
            self.0.insert(conn, size);
        }
    }
    pub(super) fn parse(v: &Value<'_>) -> Self {
        let mut sizes = Self::default();
        for conn in SUPPORTED {
            if let Some(size) = Size::parse(v[conn.provider().bin()].text()) {
                sizes.set(conn, size)
            }
        }
        sizes
    }
    pub(super) fn encode(&self) -> serde_json::Value {
        let rows = self.0.iter();
        rows.map(|(conn, size)| (conn.provider().bin().to_owned(), size.word().into()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Prefs;

    #[test]
    fn the_sizes_of_new_chats_come_back_with_the_settings() {
        let mut prefs = Prefs::default();
        assert_eq!(prefs.context_sizes.get(Connection::Codex), Size::Auto);
        prefs.context_sizes.set(Connection::Codex, Size::Largest);
        prefs
            .context_sizes
            .set(Connection::Claude, Size::Tokens(600_000));
        // Nobody can choose it there.
        prefs.context_sizes.set(Connection::OpenAI, Size::Largest);
        let read = |prefs: &Prefs| Prefs::parse(prefs.encode().as_bytes()).context_sizes;
        assert_eq!(read(&prefs), prefs.context_sizes);
        assert_eq!(read(&prefs).get(Connection::OpenAI), Size::Auto);
        prefs.context_sizes.set(Connection::Codex, Size::Auto);
        prefs.context_sizes.set(Connection::Claude, Size::Auto);
        assert_eq!(prefs.context_sizes, Sizes::default());
        for bad in [
            r#"{"context_sizes":{"codex":"12","claude":"-5"}}"#,
            r#"{"context_sizes":{"codex":800000,"claude":null}}"#,
            r#"{"context_sizes":7}"#,
            "{}",
        ] {
            let read = Prefs::parse(bad.as_bytes()).context_sizes;
            assert_eq!(read, Sizes::default(), "{bad}");
        }
    }
}
