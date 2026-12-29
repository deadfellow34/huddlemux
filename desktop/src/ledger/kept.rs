//! What the earlier assistants of a chat have used, as it was known last. Their logs can be
//! gone later: Claude Code deletes old ones by itself. Only numbers are kept.
use crate::{
    platform::keeps,
    shared::{self, Changes},
};
use huddlemux_core::{
    archive::ledger::{HEAVY, Ledger, heaviest},
    json::{self, quote},
    remote::bridge::ledger::{decode, encode},
    system, time,
};
use std::{collections::HashMap, path::Path, sync::Arc};

const FILE: &str = "desktop-spent.json";
/// The chats that were looked at last. A chat has only a few of them.
const CHATS: usize = 300;
/// A file that is larger is none of ours.
const SIZE: usize = 8 * 1024 * 1024;
static CHANGED: Changes<(String, Arc<Ledger>)> = Changes::new();

#[derive(Clone)]
pub(super) struct Known {
    pub told: Arc<Ledger>,
    /// It was read since the window opened, with all of its turns.
    pub fresh: bool,
}
/// By the keys of the notes.
#[derive(Default)]
pub(crate) struct Kept {
    known: HashMap<String, Known>,
    read: bool,
}
impl Kept {
    pub(super) fn get(&mut self, key: &str) -> Option<Known> {
        if !std::mem::replace(&mut self.read, true) && keeps() {
            // Without the file the logs are read, which is only slower.
            let file = system::own().and_then(|home| read_in(&home));
            for (key, _, told) in file.unwrap_or_default() {
                let (told, fresh) = (Arc::new(told), false);
                self.known.entry(key).or_insert(Known { told, fresh });
            }
        }
        self.known.get(key).cloned()
    }
    /// True when the file does not have these numbers yet.
    pub(super) fn put(&mut self, key: &str, told: Arc<Ledger>) -> bool {
        let old = self.get(key);
        let same = old.is_some_and(|old| old.told.stats == told.stats);
        let known = Known {
            told: told.clone(),
            fresh: true,
        };
        self.known.insert(key.to_owned(), known);
        let new = !same && told.stats.tokens.total > 0 && keeps();
        if new {
            CHANGED.add((key.to_owned(), told))
        }
        new
    }
}
/// Writes what was handed over.
pub(super) fn save() -> Result<(), String> {
    CHANGED.write(|all| store(&system::own()?, all)).map(|_| ())
}

/// Without what the user wrote, and with no more turns than are ever shown. The names of the
/// tools stay.
fn slim(told: &Ledger) -> Ledger {
    let mut heavy = heaviest(&told.turns, HEAVY);
    heavy.sort_unstable();
    let turns: Vec<_> = heavy.into_iter().map(|i| told.turns[i]).collect();
    let all = told.skipped_turns.saturating_add(told.turns.len());
    Ledger {
        skipped_turns: all - turns.len(),
        turns,
        words: Vec::new(),
        ..told.clone()
    }
}
type Row = (String, i64, Ledger);
fn read_in(home: &Path) -> Result<Vec<Row>, String> {
    let text = shared::text(&home.join(FILE)).map_err(|e| e.to_string())?;
    let text = text.filter(|text| text.len() <= SIZE).unwrap_or_default();
    let Some(v) = json::parse(&text) else {
        return Ok(Vec::new());
    };
    let row = |v: &json::Value<'_>| {
        let key = Some(v["key"].text()).filter(|key| !key.is_empty())?;
        Some((key.to_owned(), v["at"].number()?, decode(&v["used"])?))
    };
    Ok(v["chats"].items().iter().filter_map(row).collect())
}
fn store(home: &Path, all: &[(String, Arc<Ledger>)]) -> Result<(), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-spent")?;
    let mut rows = read_in(home)?;
    let now = time::now();
    for (key, told) in all {
        rows.retain(|(known, ..)| known != key);
        rows.push((key.clone(), now, slim(told)))
    }
    rows.sort_by_key(|(_, at, _)| std::cmp::Reverse(*at));
    rows.truncate(CHATS);
    let rows = rows.iter().map(|(key, at, told)| {
        let used = encode(told);
        format!(r#"{{"key":{},"at":{at},"used":{used}}}"#, quote(key))
    });
    let text = format!(r#"{{"chats":[{}]}}"#, rows.collect::<Vec<_>>().join(","));
    system::atomic(&home.join(FILE), text.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::archive::ledger::Turn;

    #[test]
    fn the_numbers_stay_and_the_words_do_not() {
        let home = crate::shared::tests::Home::new("spent");
        let turn = |n: u64| {
            let mut turn = Turn {
                at: 100 + n as i64,
                tools: 1,
                ..Default::default()
            };
            turn.stats.tokens.total = n;
            turn
        };
        let mut told = Ledger {
            agents: 2,
            seconds: 60,
            tools: vec![("Bash".into(), 3)],
            turns: (0..40).map(turn).collect(),
            words: vec![(139, "gizli söz".into())],
            whole: true,
            ..Default::default()
        };
        told.stats.tokens.total = 780;
        let row = |key: &str| (key.to_owned(), Arc::new(told.clone()));
        store(&home.0, &[row("Claude:a"), row("Codex:b")]).unwrap();
        store(&home.0, &[row("Claude:a")]).unwrap();
        let text = std::fs::read_to_string(home.0.join(FILE)).unwrap();
        assert!(!text.contains("gizli"), "{text}");
        let all = read_in(&home.0).unwrap();
        let keys: Vec<_> = all.iter().map(|(key, ..)| key.as_str()).collect();
        assert!(keys.len() == 2 && keys.contains(&"Codex:b"), "{keys:?}");
        let (_, _, back) = &all[0];
        assert_eq!((back.stats, back.agents), (told.stats, 2));
        let ats: Vec<_> = back.turns.iter().map(|t| t.at).collect();
        assert_eq!((ats, back.skipped_turns), ((135..140).collect(), 35));
    }
}
