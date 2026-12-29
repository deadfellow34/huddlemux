//! One look at the file in the middle: what was changed here goes there, and what was
//! changed there comes here. The numbers over there say who knew of whom, and between two
//! changes that did not know of each other the later one counts.
use super::{
    list::{CHAT, DESKTOP, PERSON, ours, title},
    local::{self, Here, Why, Written, fits, size, with_more},
    state::{Items, Kept, Known, Since, State},
};
use crate::shared;
use huddlemux_core::{
    alike::{FEATURE, LARGE, MANY, NAME},
    system,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// So much goes into one request; the other side takes no more than 640 KiB.
const PIECE: usize = 400 * 1024;
/// No look needs more answers than this, or more bytes in them.
const ASKS: usize = 60;
const BYTES: usize = 24 * 1024 * 1024;
const UNREAD: &str = "Uzak bilgisayarın yanıtı okunamadı.";
const BOTH: &str = "Öbür bilgisayar da şu an ilk kez eşitliyor. Birazdan yeniden denenecek.";

/// Whose settings count where the two are not the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    There,
}
pub type Ask<'a> = &'a dyn Fn(Value) -> Result<Value, String>;
pub struct Round<'a> {
    pub home: &'a Path,
    pub place: &'a str,
    /// Given when the user has decided.
    pub side: Option<Side>,
    /// Settings that somebody is changing here at this moment.
    pub busy: &'a BTreeSet<String>,
    pub now: i64,
    pub ask: Ask<'a>,
}
/// How it went.
#[derive(Clone, Debug, Default)]
pub struct Done {
    pub state: State,
    /// What has come here, with its value.
    pub came: Items,
    /// The settings are not the same, and nobody has said yet which ones count.
    pub asks: Option<Vec<String>>,
    pub here: Here,
}
/// The file over there, or what is new in it.
#[derive(Default)]
struct Told {
    id: String,
    rev: u64,
    items: BTreeMap<String, (u64, Value)>,
    /// There is more after `rev`.
    more: bool,
    /// It is another file than the one that was asked for.
    moved: bool,
}

/// Another window of this computer is at it.
pub fn alone(home: &Path) -> Option<system::Lock> {
    let locks = home.join("locks");
    system::private(&locks).ok()?;
    system::lock(&locks.join("desktop-sync-round.lock"), false).ok()
}
/// What was changed here since both sides were the same.
fn changed(state: &State, here: &Here) -> Vec<String> {
    let known = state.items.keys().filter(|key| ours(key));
    let all: BTreeSet<_> = known.chain(here.items.keys()).collect();
    let differs = |key: &&&String| {
        let known = state.items.get(**key);
        let kind = key.split_once('/').map_or("", |(kind, _)| kind);
        // Without the file nobody has taken anything away.
        let lost = known.is_some() && here.absent.contains(kind);
        let own = known.map_or(&Value::Null, |known| &known.own);
        !lost && !here.left.contains_key(**key) && here.get(key) != own
    };
    all.iter()
        .filter(differs)
        .map(|key| (*key).clone())
        .collect()
}
/// Notes since when each change waits. The file says when it was written last, which is
/// closer to the truth than this moment if Huddlemux was closed meanwhile.
fn note(state: &mut State, here: &Here, changed: &[String], now: i64) {
    state.since.retain(|key, _| changed.contains(key));
    for key in changed {
        let mark = shared::mark(&here.get(key).to_string());
        if state.since.get(key).is_some_and(|old| old.mark == mark) {
            continue;
        }
        let kind = key.split_once('/').map_or("", |(kind, _)| kind);
        let at = here.times.get(kind).copied().unwrap_or(now).min(now);
        state.since.insert(key.clone(), Since { at, mark });
    }
}
/// Whether nearly everything that the user had chosen is as at first now, or gone. That
/// is what a file looks like that was broken or lost, and that something was written to
/// since then. Prompts are not among them: nobody writes over their file when it is broken.
fn vanished(state: &State, here: &Here) -> bool {
    let first = local::first();
    let usual = |key: &str| first.get(key).unwrap_or(&Value::Null);
    let gone = |(kind, few): (&str, usize)| {
        let own = |key: &str| key.split_once('/').is_some_and(|(own, _)| own == kind);
        let chosen = state.items.iter().filter(|(key, known)| {
            let named = kind == CHAT || title(key, None).is_some();
            own(key) && named && known.own != *usual(key) && !here.left.contains_key(*key)
        });
        let chosen: Vec<_> = chosen.map(|(key, _)| key).collect();
        chosen.len() >= few && chosen.iter().all(|key| here.get(key) == usual(key))
    };
    let kinds = [(DESKTOP, 3), (PERSON, 3), (CHAT, 5)];
    !state.doc.is_empty() && kinds.into_iter().any(gone)
}
/// A file that is not there any more gets back what the other side still knows.
fn refill(done: &mut Done) {
    for (key, known) in &done.state.items {
        let kind = key.split_once('/').map_or("", |(kind, _)| kind);
        if done.here.absent.contains(kind) && known.own != *done.here.get(key) {
            let there = (known.n, known.there().clone());
            done.state.waits.entry(key.clone()).or_insert(there);
        }
    }
}
/// Without a connection: only notes what was changed here, and when.
pub fn notice(home: &Path, now: i64) -> Result<State, String> {
    let state = State::read(home)?;
    if !state.on || state.doc.is_empty() {
        return Ok(state);
    }
    let here = local::read(home, &state.place)?;
    State::change(home, |state| {
        let changed = changed(state, &here);
        note(state, &here, &changed, now)
    })
}

impl Round<'_> {
    /// None: another window does it, or the user has turned it off meanwhile.
    pub fn run(&self) -> Result<Option<Done>, String> {
        let Some(_alone) = alone(self.home) else {
            return Ok(None);
        };
        // Whatever the other side answers, this comes to an end.
        let left = Cell::new((ASKS, BYTES));
        let ask = |v: Value| {
            let (asks, bytes) = left.get();
            let asks = asks.checked_sub(1).ok_or(UNREAD)?;
            let told = (self.ask)(v)?;
            let bytes = bytes.checked_sub(told.to_string().len()).ok_or(UNREAD)?;
            left.set((asks, bytes));
            Ok(told)
        };
        Round { ask: &ask, ..*self }.look()
    }
    fn look(&self) -> Result<Option<Done>, String> {
        let first = State::read(self.home)?;
        if !first.on || first.place != self.place {
            return Ok(None);
        }
        let mut done = Done {
            here: local::read(self.home, self.place)?,
            state: first.clone(),
            ..Done::default()
        };
        if vanished(&done.state, &done.here) {
            // Maybe a file was lost. The user says whether it is meant so.
            done.state = State::fresh(true, first.place.clone())
        }
        if done.state.doc.is_empty() && !self.meet(&mut done)? {
            return Ok(Some(done));
        }
        // Somebody may have put another file there, then it is looked through once more.
        for _ in 0..3 {
            if self.pass(&mut done)? {
                break;
            }
        }
        done.state.last = self.now;
        let new = done.state.clone();
        done.state = State::change(self.home, |state| {
            let same = (&state.place, &state.doc) == (&first.place, &first.doc);
            if state.on && same {
                *state = new
            }
        })?;
        Ok(Some(done))
    }
    fn exchange(&self, mut ask: Value) -> Result<Told, String> {
        ask["op"] = json!(FEATURE);
        let v = (self.ask)(ask)?;
        let id = v["id"].as_str().filter(|id| id.len() <= 64);
        let one = |v: &Value| {
            let key = v["key"].as_str()?.to_owned();
            Some((key, (v["n"].as_u64()?, v.get("v")?.clone())))
        };
        let good = |key: &str, value: &Value| key.len() <= NAME && size(value) <= LARGE;
        let items = v["items"].as_array().map(|all| all.iter().map(one));
        let items: Option<BTreeMap<_, _>> = items.and_then(Iterator::collect);
        let (Some(id), Some(items), Some(rev)) = (id, items, v["rev"].as_u64()) else {
            return Err(UNREAD.into());
        };
        // The rest is asked for from where this ends.
        let last = items.values().map(|(n, _)| *n).max().unwrap_or(0);
        let more = v["more"] == true;
        if items.values().any(|(n, _)| *n > rev) || more && last == 0 {
            return Err(UNREAD.into());
        }
        let items = items.into_iter().filter(|(key, (_, v))| good(key, v));
        Ok(Told {
            id: id.into(),
            rev: if more { last } else { rev },
            items: items.collect(),
            more,
            moved: false,
        })
    }
    /// Everything in the file after `told`.
    fn rest(&self, mut told: Told) -> Result<Told, String> {
        while told.more {
            let ask = json!({"action":"look","doc":told.id,"since":told.rev});
            let next = self.exchange(ask)?;
            if next.id != told.id {
                // Another file since then, so it begins anew.
                told = Told {
                    moved: true,
                    ..next
                };
                continue;
            }
            (told.rev, told.more) = (next.rev, next.more);
            told.items.extend(next.items);
            if told.items.len() > MANY {
                return Err(UNREAD.into());
            }
        }
        Ok(told)
    }
    /// The first time: finds out whether the two sides are the same, and which one counts
    /// if they are not. False: the user has to say.
    fn meet(&self, done: &mut Done) -> Result<bool, String> {
        // Nobody knows the file yet, so everything in it is told.
        let there = self.exchange(json!({"action":"look"}))?;
        let there = self.rest(there)?;
        let here = &done.here;
        let differs = |key: &String, value: &Value| {
            let read = fits(key, value).filter(|read| !read.is_null());
            read.is_some_and(|read| here.items.get(key).is_some_and(|own| *own != read))
        };
        let differ = there.items.iter().filter(|(key, (_, v))| differs(key, v));
        let differ: BTreeSet<_> = differ.map(|(key, _)| key.clone()).collect();
        let names = differ.iter();
        let names = names.filter_map(|key| title(key, here.items.get(key)));
        let mut names: Vec<_> = names.collect();
        names.dedup();
        // What nobody has a name for is no reason to ask.
        if self.side.is_none() && !names.is_empty() {
            done.asks = Some(names);
            return Ok(false);
        }
        let side = self.side.unwrap_or(Side::There);
        self.settle(done, side, there, &differ)?;
        Ok(true)
    }
    /// Notes both sides so that the settings that lose are the ones that change. What is
    /// only on one side comes to the other one, whoever counts.
    fn settle(
        &self,
        done: &mut Done,
        side: Side,
        there: Told,
        differ: &BTreeSet<String>,
    ) -> Result<(), String> {
        let lost = differ.iter().filter_map(|key| {
            let value = match side {
                Side::There => done.here.get(key).clone(),
                Side::Here => fits(key, &there.items[key].1)?,
            };
            Some((key.clone(), value))
        });
        let kept = Kept {
            at: self.now,
            here: side == Side::There,
            items: lost.collect(),
        };
        if !kept.items.is_empty() {
            kept.write(self.home)?
        }
        let state = &mut done.state;
        (state.doc, state.rev) = (there.id, there.rev);
        for (key, (n, value)) in there.items {
            if !ours(&key) {
                continue;
            }
            let here = done.here.get(&key).clone();
            let own = match fits(&key, &value) {
                // Nothing here can use it, so it stays as it is over there.
                None => here,
                // As if it had been changed here just now.
                Some(read) if differ.contains(&key) && side == Side::Here => read,
                // It was taken away over there. Here it is, so it goes there again.
                Some(Value::Null) => Value::Null,
                Some(read) => {
                    if here != read {
                        state.waits.insert(key.clone(), (n, value.clone()));
                    }
                    here
                }
            };
            state.items.insert(key, Known::new(n, own, value));
        }
        Ok(())
    }
    /// Tells what was changed here, and takes what is new. False: there is another file
    /// now, and it has to be done again.
    fn pass(&self, done: &mut Done) -> Result<bool, String> {
        let mine = changed(&done.state, &done.here);
        note(&mut done.state, &done.here, &mine, self.now);
        let told = self.tell(&done.state, &done.here, &mine)?;
        if told.moved {
            self.anew(done, told, &mine);
            return Ok(false);
        }
        (done.state.doc, done.state.rev) = (told.id.clone(), told.rev);
        refill(done);
        let news = self.sort(done, told, &mine);
        self.take(done, news)?;
        Ok(true)
    }
    /// What goes there for a setting: what a later version has written there stays with it.
    fn said(&self, state: &State, here: &Here, key: &str) -> Value {
        let own = here.get(key);
        let there = state.items.get(key).map(Known::there);
        let known = there.and_then(|there| Some((there, fits(key, there)?)));
        let whole = known.map(|(there, known)| with_more(own, there, &known));
        let whole = whole.filter(|whole| size(whole) <= LARGE);
        whole.unwrap_or_else(|| own.clone())
    }
    fn tell(&self, state: &State, here: &Here, mine: &[String]) -> Result<Told, String> {
        if mine.is_empty() {
            let ask = json!({"action":"look","doc":state.doc,"since":state.rev});
            let told = self.exchange(ask)?;
            let moved = told.id != state.doc;
            return self.rest(Told { moved, ..told });
        }
        let one = |key: &String| {
            let known = state.items.get(key).map_or(0, |known| known.n);
            let at = state.since.get(key).map_or(self.now, |since| since.at);
            // The other side has its own clock, so it hears how long ago that was.
            json!({"key":key,"base":known,"age":(self.now - at).max(0),
                "v":self.said(state, here, key)})
        };
        let mut pieces: Vec<(usize, Vec<Value>)> = Vec::new();
        for one in mine.iter().map(one) {
            let size = one.to_string().len();
            match pieces.last_mut() {
                Some((full, all)) if *full + size <= PIECE => {
                    *full += size;
                    all.push(one)
                }
                _ => pieces.push((size, vec![one])),
            }
        }
        let (mut doc, mut told) = (state.doc.clone(), Told::default());
        told.rev = state.rev;
        for (_, items) in pieces {
            let ask = json!({"action":"put","doc":doc,"since":told.rev,"items":items});
            let next = self.exchange(ask)?;
            // The first one to come makes the file.
            let there = |one: &Value| {
                let there = one["key"].as_str().and_then(|key| next.items.get(key));
                there.is_some_and(|(_, v)| *v == one["v"])
            };
            if doc.is_empty() {
                if !items.iter().all(there) {
                    return Err(BOTH.into());
                }
                doc.clone_from(&next.id)
            }
            if next.id != doc {
                return self.rest(Told {
                    moved: true,
                    ..next
                });
            }
            let items = std::mem::take(&mut told.items);
            told = next;
            for (key, one) in items {
                told.items.entry(key).or_insert(one);
            }
        }
        self.rest(told)
    }
    /// Another file stands there: what is in it is newer than what nobody has changed here.
    fn anew(&self, done: &mut Done, told: Told, mine: &[String]) {
        let state = &mut done.state;
        let old = std::mem::take(&mut state.items);
        state.waits.clear();
        for (key, (n, value)) in told.items {
            if !ours(&key) {
                continue;
            }
            let own = done.here.get(&key).clone();
            match old.get(&key) {
                Some(known) if mine.contains(&key) => {
                    state.items.insert(
                        key,
                        Known {
                            n: 0,
                            ..known.clone()
                        },
                    );
                }
                _ => {
                    if own != value {
                        state.waits.insert(key.clone(), (n, value.clone()));
                    }
                    state.items.insert(key, Known::new(n, own, value));
                }
            }
        }
        for key in old.keys().filter(|key| !mine.contains(key)) {
            if !state.items.contains_key(key) {
                // It goes there again, but whatever anybody has changed is newer.
                let mark = shared::mark(&done.here.get(key).to_string());
                state.since.insert(key.clone(), Since { at: 0, mark });
            }
        }
        (state.doc, state.rev) = (told.id, told.rev);
    }
    /// Notes what was heard, and gives what has to change here.
    fn sort(&self, done: &mut Done, told: Told, mine: &[String]) -> BTreeMap<String, (u64, Value)> {
        let mut news = std::mem::take(&mut done.state.waits);
        let mut heard = BTreeSet::new();
        for (key, (n, value)) in told.items {
            if !ours(&key) {
                continue;
            }
            news.remove(&key);
            heard.insert(key.clone());
            if done.here.left.contains_key(&key) {
                // What stands here stays here. Once it may go there, it is a change.
                let (own, there) = (Value::Null, Some(value));
                done.state.items.insert(key, Known { n, own, there });
            } else if self.said(&done.state, &done.here, &key) == value {
                let own = done.here.get(&key).clone();
                done.state.items.insert(key, Known::new(n, own, value));
            } else {
                news.insert(key, (n, value));
            }
        }
        // Over there it stood like that already.
        for key in mine {
            if heard.contains(key) || news.contains_key(key) {
                continue;
            }
            let (n, there) = (
                done.state.items.get(key).map_or(0, |known| known.n),
                self.said(&done.state, &done.here, key),
            );
            let own = done.here.get(key).clone();
            done.state
                .items
                .insert(key.clone(), Known::new(n, own, there));
        }
        done.state.since.clear();
        // Nobody loses what they are writing.
        let (busy, free) = news
            .into_iter()
            .partition(|(key, _)| self.busy.contains(key));
        done.state.waits = busy;
        free
    }
    fn take(&self, done: &mut Done, news: BTreeMap<String, (u64, Value)>) -> Result<(), String> {
        let mut new = Items::new();
        for (key, (n, value)) in &news {
            match fits(key, value) {
                Some(read) => drop(new.insert(key.clone(), read)),
                // Nothing here can use it, and it is not written over either.
                None => {
                    let own = done.here.get(key).clone();
                    let known = Known::new(*n, own, value.clone());
                    done.state.items.insert(key.clone(), known);
                }
            }
        }
        let Written { done: there, full } = match new.is_empty() {
            true => Written::default(),
            false => local::write(self.home, self.place, &done.here, &new)?,
        };
        let full = full.into_iter().map(|key| (key, Why::Full));
        done.here.left.extend(full);
        for (key, read) in new {
            let (n, value) = news[&key].clone();
            let old = done.here.get(&key).clone();
            // One that was changed here at this moment goes there the next time.
            let own = if there.contains(&key) {
                read.clone()
            } else {
                old.clone()
            };
            let known = Known::new(n, own, value);
            done.state.items.insert(key.clone(), known);
            if there.contains(&key) && read != old {
                match read.is_null() {
                    true => drop(done.here.items.remove(&key)),
                    false => drop(done.here.items.insert(key.clone(), read.clone())),
                }
                done.came.insert(key, read);
            }
        }
        Ok(())
    }
}
/// Puts the settings back that lost when it was decided which side counts. The ones that
/// stood here until now take their place, so this can be undone as well.
pub fn back(home: &Path, place: &str, now: i64) -> Result<Items, String> {
    let kept = Kept::read(home).ok_or("Önceki ayarların kopyası okunamadı.")?;
    let here = local::read(home, place)?;
    let good = |(key, value): (&String, &Value)| {
        let read = fits(key, value).filter(|_| ours(key))?;
        (read != *here.get(key)).then(|| (key.clone(), read))
    };
    let new: Items = kept.items.iter().filter_map(good).collect();
    let there = local::write(home, place, &here, &new)?.done;
    if there.is_empty() {
        return Ok(Items::new());
    }
    // One that could not be put back stays in the copy.
    let mut items = kept.items;
    let old = there.iter().map(|key| (key.clone(), here.get(key).clone()));
    items.extend(old);
    let swapped = Kept {
        at: now,
        here: !kept.here,
        items,
    };
    swapped.write(home)?;
    let new = new.into_iter().filter(|(key, _)| there.contains(key));
    Ok(new.collect())
}
