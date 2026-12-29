//! How the content of a turn is reached: on this computer with Git, on the one of the chat by
//! asking the program there. Both wait, so this is nothing for the thread of the window.
use super::{At, Kept, Records};
use crate::{
    app::{App, Tab},
    ssh::Pipe,
};
use huddlemux_core::{
    git::snapshot::Snapshot,
    json,
    model::safe_id,
    remote::bridge::turns::FEATURE,
    turns::{Done, Plan, Shown, Turn},
};
use serde_json::{Value, json as object};
use std::{
    fmt,
    sync::{Arc, mpsc},
};

const CLOSED: &str = "Bağlantı kesildi. Yeniden bağlanınca bir daha dene.";
const OLDER: &str =
    "Uzak bilgisayardaki Huddlemux dosyaları geri alamıyor. Orada Huddlemux’u güncelle.";
const STRANGE: &str = "Uzak bilgisayarın yanıtı okunamadı. Yeniden dene.";
const GONE: &str = "Bu yanıtın değişiklik kaydı artık yok.";

/// The program on the computer of a chat.
#[derive(Clone)]
pub(crate) struct There {
    pipe: Arc<Pipe>,
    root: String,
}
impl fmt::Debug for There {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("There")
    }
}
impl There {
    pub(crate) fn of(link: &crate::ssh::Link) -> Self {
        Self {
            pipe: link.pipe.clone(),
            root: link.root.clone(),
        }
    }
    pub(crate) fn ask(&self, request: Value) -> Result<Value, String> {
        // Its sender lives as long as the request, so nobody stops it.
        let (_goes_on, stop) = mpsc::channel();
        self.asks(FEATURE, request, &stop)
    }
    /// Any operation. A word through `stop` ends the wait, not the work over there.
    pub(crate) fn asks(
        &self,
        op: &str,
        mut request: Value,
        stop: &mpsc::Receiver<()>,
    ) -> Result<Value, String> {
        (request["op"], request["project"]) = (object!(op), object!(self.root));
        match self.pipe.clone().checked(request, stop) {
            Err(_) if self.pipe.closed() => Err(CLOSED.into()),
            reply => reply.map(|(_, reply)| reply),
        }
    }
}
/// Something that the other computer has written with the words of the core.
pub(crate) fn read<T>(v: &Value, how: impl FnOnce(&json::Value<'_>) -> Option<T>) -> Option<T> {
    how(&json::parse(v.to_string().as_bytes())?)
}
pub(crate) enum Way {
    Here(Records, Option<(Snapshot, Snapshot)>),
    There(There),
}
impl Way {
    pub(super) fn patch(&self, turn: &Turn, path: &str) -> Result<String, String> {
        match self {
            Self::Here(records, _) => {
                let (before, after) = self.ends(records, turn)?;
                records.with(|store| store.patch(&before, &after, Some(path)))
            }
            Self::There(there) => {
                let ask = object!({"action":"patch","turn":turn.id,"path":path});
                let told = there.ask(ask)?;
                Ok(told["patch"].as_str().ok_or(STRANGE)?.to_owned())
            }
        }
    }
    fn ends(&self, records: &Records, turn: &Turn) -> Result<(Snapshot, Snapshot), String> {
        if let Self::Here(_, Some(ends)) = self {
            return Ok(ends.clone());
        }
        let shelf = records.shelf()?;
        let kept = shelf.find(&turn.id, &turn.dir)?;
        records.with(|store| shelf.recall(store, &kept))
    }
    /// What would happen if this turn, or one file of it, went back or came again.
    pub(crate) fn look(
        self,
        turn: Turn,
        path: Option<String>,
        again: bool,
    ) -> Result<Proposal, String> {
        match &self {
            Self::Here(records, _) => {
                let ends = self.ends(records, &turn)?;
                let plan = |store: &_| Plan::one(store, turn, &ends, path.as_deref(), again);
                let plan = records.with(plan)?;
                Ok(Proposal::here(records.clone(), plan, false))
            }
            Self::There(there) => {
                let ask = object!({"action":"look","turn":turn.id,"path":path,"again":again});
                Proposal::there(there, ask)
            }
        }
    }
    /// The same for all of these turns at once. One whose record is gone is left out.
    pub(crate) fn look_all(self, turns: Vec<Turn>) -> Result<Proposal, String> {
        match &self {
            Self::Here(records, _) => {
                let shelf = records.shelf()?;
                let dir = turns.first().map(|t| t.dir.clone()).ok_or(GONE)?;
                let kept = turns.iter().filter_map(|t| shelf.find(&t.id, &dir).ok());
                let kept = kept.collect();
                let plan = records.with(|store| Plan::several(&shelf, store, &dir, kept))?;
                Ok(Proposal::here(records.clone(), plan, true))
            }
            Self::There(there) => {
                let ids: Vec<_> = turns.into_iter().map(|turn| turn.id).collect();
                Proposal::there(there, object!({"action":"look","turns":ids}))
            }
        }
    }
}

/// What would happen, and the way to do it.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub(crate) shown: Shown,
    by: By,
}
#[derive(Clone, Debug)]
enum By {
    /// `all`: some turns at once.
    Here {
        records: Records,
        plan: Box<Plan>,
        all: bool,
    },
    /// The other computer has the plan, and gave this word for it.
    There { there: There, token: String },
}
impl Proposal {
    fn here(records: Records, plan: Plan, all: bool) -> Self {
        Self {
            shown: plan.shown.clone(),
            by: By::Here {
                records,
                plan: Box::new(plan),
                all,
            },
        }
    }
    fn there(there: &There, ask: Value) -> Result<Self, String> {
        let told = there.ask(ask)?;
        let token = told["token"].as_str().filter(|token| safe_id(token));
        let shown = read(&told["shown"], Shown::read).ok_or(STRANGE)?;
        let (there, token) = (there.clone(), token.ok_or(STRANGE)?.to_owned());
        Ok(Self {
            shown,
            by: By::There { there, token },
        })
    }
    /// Writes the files. All that was looked at is looked at once more.
    pub(crate) fn run(self) -> Result<Done, String> {
        match self.by {
            By::Here { records, plan, all } => {
                let shelf = records.shelf()?;
                match all {
                    true => plan.run_safe(&records.home()?, &shelf, &records.store()?, all),
                    false => plan.run(&shelf),
                }
            }
            By::There { there, token } => {
                let told = there.ask(object!({"action":"run","token":token}))?;
                let turn = read(&told["turn"], Turn::read).ok_or(STRANGE)?;
                Ok(Done {
                    count: told["count"].as_u64().ok_or(STRANGE)? as usize,
                    rest: told["rest"].as_str().map(Into::into),
                    turn,
                })
            }
        }
    }
}
impl App {
    /// To the turns of this chat, as they lie on the disk of its computer.
    pub(crate) fn way_of(&self, tab: &Tab) -> Result<Way, String> {
        if tab.ssh.is_none() {
            return Ok(Way::Here(self.records.clone(), None));
        }
        let link = self.link_to(tab).filter(|link| !link.pipe.closed());
        let link = link.ok_or(CLOSED)?;
        if !link.knows(FEATURE) {
            return Err(OLDER.into());
        }
        Ok(Way::There(There::of(link)))
    }
    /// To the content of this turn, or why there is no way now.
    pub(super) fn way_to(&self, at: At) -> Result<Way, String> {
        let tab = self.tabs.iter().find(|t| t.id == at.tab).ok_or(GONE)?;
        if tab.ssh.is_some() {
            return self.way_of(tab);
        }
        let turns = tab.docs.iter().filter_map(|d| d.attempt.as_ref());
        let mut turns = turns.filter(|a| a.id == at.turn);
        let kept = turns.find_map(|a| a.touched.as_ref()?.kept.clone());
        let ends = match kept {
            Some(Kept::Here(before, after)) => Some((before, after)),
            _ => None,
        };
        Ok(Way::Here(self.records.clone(), ends))
    }
}
