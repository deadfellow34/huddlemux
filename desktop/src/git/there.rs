//! The repository of a chat on another computer goes through the same steps as one of this
//! computer. Answers find it by a place that no folder can have.
use super::{
    Call, Repo,
    away::Away,
    card::{Plan, ready},
    run::{Errand, What},
};
use crate::{
    app::{App, Msg, Page, blocking},
    ssh::errands::Wire,
};
use huddlemux_core::{
    git::{
        self,
        wire::errand::{Face, Lying},
        write::{Done, Failure, Step},
    },
    json,
};
use iced::Task;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const MARK: &str = "\0ssh/";
const ODD: &str = "Uzak bilgisayar anlaşılmayan bir yanıt verdi. Yeniden dene.";

fn place(id: u64, nested: &str) -> PathBuf {
    format!("{MARK}{id}/{nested}").into()
}
/// The chat that this place belongs to, and the repository that was open in it.
fn chat_of(dir: &Path) -> Option<(u64, &str)> {
    let (id, nested) = dir.to_str()?.strip_prefix(MARK)?.split_once('/')?;
    Some((id.parse().ok()?, nested))
}
pub(super) fn chat(dir: &Path) -> Option<u64> {
    chat_of(dir).map(|(id, _)| id)
}
pub(super) fn nested(dir: &Path) -> Option<&str> {
    chat_of(dir).map(|(_, nested)| nested)
}
pub(super) fn is_far(dir: &Path) -> bool {
    chat_of(dir).is_some()
}

/// Work for another computer that is ready to run.
pub struct There {
    pub wire: Wire,
    pub what: What,
    pub ask: Value,
    /// The host knows only plain commits.
    pub old: bool,
}
impl There {
    pub fn run(self, report: &mut dyn FnMut(Step), stop: &AtomicBool) -> Result<Done, Failure> {
        match self.old {
            true => self.wire.commit(self.ask),
            false => self.wire.work(self.ask, report, stop),
        }
    }
}
/// What lies aside there, and the last thing that was thrown away.
#[derive(Clone, Debug)]
pub struct Lies {
    aside: Option<Lying>,
    thrown: String,
}
/// What a yes would do there.
fn plan(wire: Wire, what: What, told: &str) -> Result<Plan, String> {
    let v = json::parse(told.as_bytes()).ok_or(ODD)?;
    let face = Face::read(&v).ok_or(ODD)?;
    let ask = json!({"what":"go","code":v["code"].text()});
    Ok(Plan::there(face, wire, what, ask))
}

impl App {
    /// The repository on the page, by the name that its answers carry.
    pub(super) fn git_place(&self) -> Option<PathBuf> {
        let t = self.current();
        match t.ssh {
            Some(_) => Some(place(t.id, t.nested().unwrap_or_default())),
            None => self.git_folder(),
        }
    }
    /// None when nobody looks after it any more: the chat is closed.
    pub(super) fn at(&mut self, dir: &Path) -> Option<&mut Repo> {
        let Some((id, nested)) = chat_of(dir) else {
            return self.repos.get_mut(dir);
        };
        let own = |t: &&mut crate::app::Tab| t.id == id && t.ssh.is_some();
        let t = self.tabs.iter_mut().find(own)?;
        match t.nested().unwrap_or_default() == nested {
            true => Some(&mut t.far),
            false => t.far_parked.get_mut(nested),
        }
    }
    /// The same for somebody who has just pressed something in it.
    pub(super) fn at_hand(&mut self, dir: &Path) -> Option<&mut Repo> {
        match is_far(dir) {
            true => self.at(dir),
            false => Some(self.repos.entry(dir.to_owned()).or_default()),
        }
    }
    /// The page shows it now.
    pub(super) fn repo_in_view(&self, dir: &Path) -> bool {
        self.page == Page::Git && self.git_place().as_deref() == Some(dir)
    }
    /// An assistant works on its files.
    pub(super) fn busy_at(&self, dir: &Path) -> bool {
        match chat_of(dir) {
            Some((id, _)) => self.far_busy(id),
            None => self.at_work(dir),
        }
    }
    /// Something has changed there.
    pub(super) fn look_anew(&mut self, dir: &Path) -> Task<Msg> {
        let Some((id, _)) = chat_of(dir) else {
            return self.look_at(dir.to_owned(), true);
        };
        // A page that is opened later looks by itself.
        match self.current().id == id && self.git_seen() {
            true => self.far_look(),
            false => Task::none(),
        }
    }
    /// The way there, if the host and the connection allow it. `writes`: it changes something.
    pub(super) fn wire(&self, dir: &Path, writes: bool) -> Result<Wire, String> {
        let (id, nested) = chat_of(dir).ok_or(ODD)?;
        Ok(self.git_wire(id, writes)?.to(nested))
    }
    /// The host of the open chat does what the page asks, once it may write.
    pub(super) fn far_able(&self) -> bool {
        self.git_wire(self.current().id, false).is_ok()
    }
    /// Files can be chosen for a commit there.
    pub(super) fn far_commits(&self) -> bool {
        self.old_wire(self.current().id).is_ok()
    }
    /// Why the buttons of the page do nothing for the open chat of another computer.
    pub(super) fn far_locked(&self) -> Option<String> {
        self.git_wire(self.current().id, true).err()
    }

    /// Does this there. What stands in the way is said on the page.
    pub(super) fn sets_off_there(
        &mut self,
        dir: PathBuf,
        what: What,
        ask: Value,
        send: bool,
    ) -> Task<Msg> {
        match self.wire(&dir, true) {
            Ok(wire) => {
                let there = There {
                    wire,
                    what,
                    ask,
                    old: false,
                };
                self.set_off(dir, Errand::There(there), send)
            }
            Err(why) => self.refuse(&dir, what, why),
        }
    }
    pub(super) fn refuse(&mut self, dir: &Path, what: What, why: String) -> Task<Msg> {
        if let Some(repo) = self.at(dir) {
            repo.say(what, Err(why.into()))
        }
        Task::none()
    }
    /// Asks what this would do there. The page then asks the user.
    pub(super) fn far_plan(&mut self, dir: PathBuf, what: What, ask: Value) -> Task<Msg> {
        match self.wire(&dir, true) {
            Ok(wire) => {
                let look = move || plan(wire.clone(), what, &wire.ask(ask)?);
                blocking(look, ready(dir, what))
            }
            Err(why) => self.refuse(&dir, what, why),
        }
    }
    /// There is a connection to the computer of the open chat.
    pub(super) fn reached(&self) -> bool {
        self.ssh_link().is_some_and(|l| !l.pipe.closed())
    }
    /// Asks what lies aside there. Without an answer the page only lacks a line.
    pub(super) fn far_lies(&self) -> Task<Msg> {
        let wire = self.git_wire(self.current().id, false).ok();
        let Some((wire, dir)) = wire.zip(self.git_place()) else {
            return Task::none();
        };
        let look = move || {
            let told = wire.ask(json!({"what":"state"})).ok()?;
            let v = json::parse(told.as_bytes())?;
            Some(Lies {
                aside: Lying::read(&v["aside"]),
                thrown: huddlemux_core::model::clean(v["bin"].text()),
            })
        };
        blocking(look, move |lies| Call::Lies(dir.clone(), lies).into())
    }
    pub(super) fn lies_came(&mut self, dir: &Path, lies: Option<Lies>) {
        if let Some((repo, lies)) = self.at(dir).zip(lies) {
            repo.aside = lies.aside.map(Away::there);
            repo.thrown = lies.thrown
        }
    }
    /// Commits over there, or those that fit to what is looked for.
    pub(super) fn far_past(&mut self, skip: u32) -> Task<Msg> {
        let wire = self.git_wire(self.current().id, false);
        let Some(dir) = self.git_place() else {
            return Task::none();
        };
        let repo = &mut self.tab().far;
        let query = repo.hunt.asked.clone();
        repo.hunt.begins();
        let wire = match wire {
            Ok(wire) => wire,
            // One from before knows the plain list.
            Err(_) if query.empty() && self.reached() => {
                let log = json!({"action":"command","line":super::far::LOG,"skip":skip});
                return self.ssh_work(log, true);
            }
            Err(why) => {
                self.tab().far.hunt.fails(why);
                return Task::none();
            }
        };
        let mut ask: Value =
            serde_json::from_str(&format!("{{{}}}", query.write())).unwrap_or_else(|_| json!({}));
        ask["what"] = json!("past");
        ask["skip"] = json!(skip);
        let look = move || {
            let told = wire.ask(ask)?;
            let v = json::parse(told.as_bytes()).ok_or(ODD)?;
            Ok(git::wire::read_found(&v))
        };
        blocking(look, move |found| {
            Call::Past(dir.clone(), skip, query.clone(), found).into()
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_there_is_no_folder_here_and_names_its_repository() {
        let dir = place(7, "alt/depo");
        assert_eq!(chat_of(&dir), Some((7, "alt/depo")));
        assert_eq!(chat_of(&place(7, "")), Some((7, "")));
        assert!(!dir.exists() && !is_far(Path::new("/ssh/7/alt")));
        assert!(!is_far(Path::new("")));
    }
}
