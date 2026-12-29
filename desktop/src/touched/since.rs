//! What the answers of a chat have done to the files from one message on, and what a return
//! did to that (returned.rs).
use super::{Kept, Touched};
use crate::{
    app::{App, Doc, Tab},
    story::deed::{Deed, State},
    turn::Step,
};
use huddlemux_core::turns::Turn;
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    time::Duration,
};

/// So long after its end the record of an answer can still be on its way.
const LATE: Duration = Duration::from_secs(60);

/// The turns after a point, as far as somebody knows them.
#[derive(Debug, Default)]
pub(crate) struct Later {
    /// Those that can go back.
    pub turns: Vec<Turn>,
    /// Answers that changed files or can have, and nobody has a record of it.
    pub missing: usize,
    /// Why, if somebody said it.
    pub why: Option<String>,
    /// The last one is still being recorded.
    pub waits: bool,
}
impl Doc {
    /// What this answer did to the files, also when it repeats one of another chat. Only what is
    /// on the disk can be found from there. An answer without a record says that as well.
    fn changed(&self) -> Vec<Touched> {
        let own = self.attempt.as_ref().and_then(|a| a.touched.as_deref());
        let own = own.filter(|did| did.unknown.is_none() || self.works());
        let all = own.into_iter().chain(&self.did);
        let all = all.map(|did| match did.kept {
            Some(Kept::Here(..)) => Touched {
                kept: did.stays.then_some(Kept::Shelf),
                ..did.clone()
            },
            _ => did.clone(),
        });
        let mut all: Vec<_> = all.collect();
        if all.is_empty() && !self.user {
            all.push(Touched {
                unknown: self.works().then(String::new),
                ..Touched::default()
            })
        }
        all
    }
    /// The answer did something that can change files.
    fn works(&self) -> bool {
        let Some(a) = &self.attempt else {
            return false;
        };
        let writes = |step: &Step| {
            let deed = matches!(Deed::of(&step.name), Deed::Change | Deed::Run);
            !step.files.is_empty() || deed && State::of(step) != State::Refused
        };
        a.steps.iter().any(writes) || !a.agents.is_empty()
    }
    /// The answer has just ended, and what it changed is still being written down.
    fn waits_for_files(&self) -> bool {
        let Some(a) = self.attempt.as_ref().filter(|a| !a.past()) else {
            return false;
        };
        let fresh = a.end.is_some_and(|end| end.elapsed() < LATE);
        fresh && a.touched.is_none() && self.did.is_empty() && self.works()
    }
}
impl Tab {
    /// What happened in this folder from message `from` on.
    pub(crate) fn since(&self, from: usize, dir: &Path) -> Later {
        let mut later = Later::default();
        if self.chat.connection.api() {
            return later;
        }
        for d in self.docs.iter().skip(from) {
            later.waits |= d.waits_for_files();
            for did in d.changed() {
                match did.unknown {
                    Some(why) => {
                        later.missing += 1;
                        if !why.is_empty() {
                            later.why = Some(why)
                        }
                    }
                    None if did.all_back() => {}
                    None if did.stays && did.dir == dir => {
                        if !later.turns.iter().any(|turn| turn.id == did.id) {
                            later.turns.push(did.turn())
                        }
                    }
                    None => later.missing += 1,
                }
            }
        }
        later
    }
    /// Gives what the first answers did to the messages that repeat them, each with the key of
    /// the one it repeats. Where one is missing, the message before it takes that.
    pub(crate) fn lend(&self, count: usize, docs: Vec<(Option<u64>, Doc)>) -> Vec<Doc> {
        let places = docs.iter().enumerate();
        let places = places.filter_map(|(i, (key, _))| Some(((*key)?, i)));
        let places: HashMap<_, _> = places.collect();
        let mut docs: Vec<_> = docs.into_iter().map(|(_, doc)| doc).collect();
        let mut at = None;
        for d in &self.docs[..count] {
            at = places.get(&d.key).copied().or(at);
            if let Some(at) = at {
                docs[at].did.extend(d.changed())
            }
        }
        docs
    }
}
impl App {
    /// The change of these files of these turns was taken back, or came again.
    pub(crate) fn mark_turns(&mut self, of: &[(String, BTreeSet<String>)], again: bool) {
        let docs = self.tabs.iter_mut().flat_map(|t| &mut t.docs);
        for d in docs {
            let own = d.attempt.as_deref_mut();
            let own = own.and_then(|a| a.touched.as_deref_mut());
            for t in own.into_iter().chain(&mut d.did) {
                let Some((_, names)) = of.iter().find(|(id, _)| *id == t.id) else {
                    continue;
                };
                let mut turn = t.turn();
                turn.mark(names, again);
                t.back = turn.back
            }
        }
    }
}
