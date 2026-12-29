//! A new chat of the client that begins with a part of one that it has seen here. An older
//! client asks for none, and an older host is not asked.
use super::{Project, READ_ONLY, STALE};
use crate::{
    archive::deeds::log_of,
    chat::Chat,
    connection::Connection,
    fork::{self, Fork},
    git::copy,
    json::{Value, quote},
    model::{Provider, safe_id},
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
/// The chat of this project that a request names.
pub(super) fn source(p: &Project, v: &Value<'_>) -> Option<Chat> {
    let id = Some(v["chat"].text()).filter(|id| !id.is_empty())?;
    let mut chats = p.slots.values().map(|slot| &slot.chat);
    let named = |chat: &&Chat| {
        chat.connection.provider().bin() == v["provider"].text() && chat.id.as_deref() == Some(id)
    };
    chats.find(named).cloned()
}
/// A chat of the project that this one is a copy of. Only Codex finds it from another folder.
fn of_the_project(p: &Project, c: Connection, id: &str) -> bool {
    let home = copy::home(&p.root.dir).and_then(|dir| dir.canonicalize().ok());
    let Some(home) = home.filter(|_| c.provider() == Provider::Codex) else {
        return false;
    };
    let open = super::roots().is_ok_and(|all| all.iter().any(|root| root.dir == home));
    let chat = Chat::at(c, home, None).map(|mut chat| {
        chat.id = Some(id.to_owned());
        chat
    });
    open && safe_id(id) && chat.is_ok_and(|chat| log_of(&chat).is_some())
}
/// Where a new chat begins. The client can only name a chat of this project, or in a copy one
/// of the project that it was made from.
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
    let known = p.slots.values().any(|slot| here(&slot.chat)) || of_the_project(p, c, id);
    // Without a point all of the chat goes along, when the window says so.
    let at = (v["at"].exists() || !v["whole"].yes()).then(|| v["at"].text());
    let from = Fork::new(id, at).filter(|_| known);
    Ok(Some(from.ok_or(STALE)?))
}
/// Whether the assistant here can do it. Nothing is started or changed.
pub(super) fn ask(p: &Project, v: &Value<'_>, c: Connection) -> Result<String, String> {
    let from = origin(p, v, c)?.ok_or(STALE)?;
    let mut chat = Chat::at(c, p.root.dir.clone(), None)?;
    chat.fork = Some(from);
    super::accounts::begins(p, v, &mut chat)?;
    Ok(format!(r#"{{"can":{}}}"#, fork::precise(&chat)))
}
