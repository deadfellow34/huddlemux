//! The accounts of this computer for a window that sits at another one. The window learns how
//! they are called, chooses one for a new chat and lets a chat go on with another one. They
//! are added, signed in and taken away here only: `huddlemux account`.
use super::{BAD, Chat, Project, READ_ONLY, STALE, Value, delivery, quote};
use crate::{
    accounts::{self, Account, Shelf},
    allowance::Dashboard,
};

pub use accounts::FEATURE;

/// Those that this computer has, as a part of a larger answer. Nothing for one account each.
pub(super) fn told() -> String {
    Shelf::here().map_or_else(|_| String::new(), |shelf| told_of(&shelf))
}
fn told_of(shelf: &Shelf) -> String {
    let all = shelf.all().unwrap_or_default();
    let rows = all.iter().map(|e| {
        format!(
            r#"{{"provider":{},"id":"{}","name":{},"state":"{}"}}"#,
            quote(e.provider.bin()),
            e.id,
            quote(&e.name),
            e.state()
        )
    });
    let rows = rows.collect::<Vec<_>>().join(",");
    match rows.is_empty() {
        true => rows,
        false => format!(r#","accounts":[{rows}]"#),
    }
}
/// Which one a chat has, as the last part of its row.
pub(super) fn mark(account: Account) -> String {
    match account.usual() {
        true => String::new(),
        false => format!(r#","account":"{account}""#),
    }
}
/// The one that a request names. Without a word it is the ordinary one.
pub(super) fn of(v: &Value<'_>) -> Result<Account, String> {
    Account::parse(v["account"].text()).ok_or_else(|| BAD.into())
}
/// The account a new chat begins with. A copy of another chat can only begin in the account
/// in which that one lies.
pub(super) fn begins(p: &Project, v: &Value<'_>, chat: &mut Chat) -> Result<(), String> {
    chat.account = match &chat.fork {
        Some(from) => home(p, chat, &from.id),
        None => of(v)?,
    };
    if !chat.account.usual() {
        Shelf::here()?.open(chat.connection.provider(), chat.account)?;
    }
    Ok(())
}
/// A chat for a work beside this one. It uses the same account, if that has one for it.
pub(super) fn beside(mut chat: Chat, source: Option<&Chat>) -> Chat {
    if let Some(s) = source.filter(|s| s.connection == chat.connection) {
        chat.account = s.account
    }
    chat
}
/// Where the chat with this session lies.
fn home(p: &Project, chat: &Chat, id: &str) -> Account {
    let same = |c: &&Chat| c.connection == chat.connection && c.id.as_deref() == Some(id);
    let mut known = p.slots.values().map(|slot| &slot.chat);
    known.find(same).map(|c| c.account).unwrap_or_default()
}
/// A window that knows of no accounts would take the quota of one for that of another.
pub(super) fn seen(report: &mut Dashboard, knows: bool) {
    if !knows {
        report.cards.retain(|card| card.whose.usual())
    }
}
/// The chat goes on with another account, because the user has pressed for it. `whole` is
/// false when only a summary of it can go there, and then nothing has changed.
pub(super) fn change(p: &mut Project, v: &Value<'_>) -> Result<String, String> {
    if !p.write {
        return Err(READ_ONLY.into());
    }
    let to = of(v)?;
    let key = v["key"].number::<u64>().ok_or(BAD)?;
    let slot = p.slots.get_mut(&key).ok_or(STALE)?;
    if v["revision"].number() != Some(slot.revision)
        || slot.chat.cwd.canonicalize().ok().as_ref() != Some(&p.root.dir)
    {
        return Err(STALE.into());
    }
    let rests = slot.detached.as_ref().is_some_and(delivery::Ticket::rests);
    if slot.active() && !rests || slot.works() {
        return Err("Bu sohbet yanıtlanıyor. Bitince yeniden dene.".into());
    }
    // Its program holds the chat with the old sign-in. One in a process of its own is asked
    // for it with the lock.
    slot.release();
    let whole = accounts::go_on(&mut slot.chat, to)?;
    if whole {
        // Its page lies in another file now, and what was started before belongs to the
        // other account.
        (slot.record, slot.detached) = (None, None)
    }
    let account = mark(slot.chat.account);
    let list = p.sessions("")?;
    Ok(format!(r#"{{"whole":{whole},"list":{list}{account}}}"#))
}
