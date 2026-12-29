//! A chat goes on in another account because the user has pressed for it. Claude Code opens
//! the same session there once its files are in the other folder. Codex cannot: its sessions
//! belong to the account in which they were begun, so there a summary goes along instead.
use super::{Account, Shelf};
use crate::{
    acp,
    chat::Chat,
    connection::Connection,
    discovery::LaunchSpec,
    fork,
    model::{Provider, safe_id},
    storage, system,
    takeover::{self, Request},
};
use std::{fs, io, path::PathBuf, thread, time::Duration};

/// The first Claude Code that asks whether a session may go on with another sign-in.
const ASKS: (u32, u32, u32) = (2, 1, 341);
const GOES_ON: &str = "--allow-account-switch";
/// So long the program that had the chat has to let go of it.
const TRIES: u32 = 100;
const PAUSE: Duration = Duration::from_millis(100);
const IN_USE: &str =
    "Bu sohbet şu an başka bir yerde açık ya da yanıtlanıyor. Bitince yeniden dene.";

/// Takes the chat along to the other account and gives its log there. None when its files
/// cannot go there: the chat has gone on in both accounts, or the assistant would not take
/// them. The old ones stay as they are.
pub fn carry(p: Provider, id: &str, from: Account, to: Account) -> Result<Option<PathBuf>, String> {
    if p != Provider::Claude {
        return Ok(None);
    }
    if !storage::place::chat_id(id) || from == to {
        return Err("Bu sohbet başka hesaba geçemiyor.".into());
    }
    let shelf = Shelf::here()?;
    if !to.usual() {
        shelf.checked(p, to)?;
        if let Some(why) = shelf.entry(p, to).and_then(|e| e.trouble) {
            return Err(why.into());
        }
    }
    let _lock = locked(&shelf, id)?;
    let here = storage::Places {
        claude: shelf.claude.clone().ok_or(super::GONE)?,
        own: shelf.own.clone(),
        managed: Vec::new(),
    };
    let places = |account| here.of(account).ok_or(super::GONE);
    let done = storage::carry(&places(from)?, &places(to)?, id);
    let log = done.map_err(|e| format!("Sohbet öbür hesaba geçemedi, yerinde duruyor. {e}"))?;
    if log.is_some() {
        shelf.agree(to, id).map_err(|e| e.to_string())?
    }
    Ok(log)
}
/// The chat itself uses the other account from the next message on. False when only a summary
/// of it can go there.
pub fn go_on(chat: &mut Chat, to: Account) -> Result<bool, String> {
    if chat.account == to {
        return Ok(true);
    }
    if let Some(id) = &chat.id {
        let Some(log) = carry(chat.connection.provider(), id, chat.account, to)? else {
            return Ok(false);
        };
        chat.source = Some(log);
    } else if chat.fork.is_some() {
        // What it begins with lies in the old account.
        return Ok(false);
    }
    chat.account = to;
    chat.quota = None;
    Ok(true)
}
/// Whoever has the chat and only rests is asked to let go of it. An answer that runs there
/// is not cut off.
fn locked(shelf: &Shelf, id: &str) -> Result<system::Lock, String> {
    let lock = || system::session_lock_in(&shelf.own, Connection::Claude, id);
    if let Ok(lock) = lock() {
        return Ok(lock);
    }
    let request = Request::of(&shelf.own, takeover::key(Connection::Claude, id))?;
    for _ in 0..TRIES {
        request.renew()?;
        thread::sleep(PAUSE);
        if let Ok(lock) = lock() {
            return Ok(lock);
        }
    }
    Err(IN_USE.into())
}
impl Shelf {
    /// Where it stands that the user has let this chat go on with this account. The rest of
    /// the program must not decide that: what was said would go to another account.
    fn word(&self, account: Account, id: &str) -> Option<PathBuf> {
        let whose = match account.usual() {
            true => "usual".into(),
            false => account.to_string(),
        };
        safe_id(id).then(|| self.root().join("moved").join(whose).join(id))
    }
    pub(super) fn agree(&self, account: Account, id: &str) -> io::Result<()> {
        let word = self.word(account, id).ok_or(io::ErrorKind::InvalidInput)?;
        if let Some(dir) = word.parent() {
            system::private(dir)?
        }
        fs::write(word, "")
    }
    pub(super) fn agreed(&self, account: Account, id: &str) -> bool {
        self.word(account, id).is_some_and(|word| word.is_file())
    }
}
/// A copy of such a chat goes on with the same account as well.
pub fn follow(chat: &Chat, new: &str) {
    if let (Provider::Claude, Some(from)) = (chat.connection.provider(), &chat.fork)
        && let Ok(shelf) = Shelf::here()
        && shelf.agreed(chat.account, &from.id)
    {
        // Without it the assistant asks, and the user reads that.
        let _ = shelf.agree(chat.account, new);
    }
}
/// What Claude Code has to be told to open a chat that was begun with another sign-in.
pub(crate) fn flags(spec: &LaunchSpec, chat: &Chat) -> Option<&'static str> {
    let from = chat.fork.as_ref().map(|from| from.id.as_str());
    let id = chat.id.as_deref().or(from)?;
    let agreed = Shelf::here().is_ok_and(|shelf| shelf.agreed(chat.account, id));
    // One that does not know the word would not start with it, and does not ask either.
    let knows = || {
        let told = acp::remembered(spec, &chat.cwd, &["--version"]);
        told.is_ok_and(|told| fork::version(&told) >= Some(ASKS))
    };
    (agreed && knows()).then_some(GOES_ON)
}
