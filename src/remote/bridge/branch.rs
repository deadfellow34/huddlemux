//! A new chat of the client that begins with a part of one that it has seen here. An older
//! client asks for none, and an older host is not asked.
use super::{Project, READ_ONLY, STALE};
use crate::{
    chat::Chat,
    connection::Connection,
    fork::{self, Fork},
    json::{Value, quote},
};

/// The word in the answer to hello, and the request that asks whether it can be done.
pub const FEATURE: &str = "fork";

/// What the client is told at the end of a turn, with a comma behind it.
#[derive(Default)]
pub(super) struct Told {
    at: Option<String>,
    /// Earlier points do not count any more.
    cut: bool,
}
impl Told {
    pub fn hear(&mut self, mark: Option<Fork>) {
        self.cut |= mark.is_none();
        self.at = mark.and_then(|m| m.at)
    }
    pub fn fields(&self) -> String {
        let at = self.at.as_deref();
        let at = at.map(|at| format!(r#""mark":{},"#, quote(at)));
        let cut = if self.cut { r#""cut":true,"# } else { "" };
        format!("{cut}{}", at.unwrap_or_default())
    }
}
/// Where a new chat begins. The client can only name a chat of this project.
pub(super) fn origin(p: &Project, v: &Value<'_>, c: Connection) -> Result<Option<Fork>, String> {
    let id = v["from"].text();
    if id.is_empty() {
        return Ok(None);
    }
    if !p.write {
        return Err(READ_ONLY.into());
    }
    let here = |chat: &Chat| {
        chat.connection == c
            && chat.id.as_deref() == Some(id)
            && chat.cwd.canonicalize().ok().as_ref() == Some(&p.root.dir)
    };
    let known = p.slots.values().any(|slot| here(&slot.chat));
    let from = Fork::new(id, Some(v["at"].text())).filter(|_| known);
    Ok(Some(from.ok_or(STALE)?))
}
/// Whether the assistant here can do it. Nothing is started or changed.
pub(super) fn ask(p: &Project, v: &Value<'_>, c: Connection) -> Result<String, String> {
    let from = origin(p, v, c)?.ok_or(STALE)?;
    let mut chat = Chat::at(c, p.root.dir.clone(), None)?;
    chat.fork = Some(from);
    Ok(format!(r#"{{"can":{}}}"#, fork::precise(&chat)))
}
