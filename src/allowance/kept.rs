//! The last quotas that the assistants told, so that they show before anybody is asked
//! again. One file for each account of an assistant: two programs never write over what the other one
//! has learnt. It holds percentages, times and the name of the plan, but no account.
use super::{Card, Owner};
use crate::{accounts::Account, json, model::Provider, system};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const LARGEST: u64 = 256 * 1024;

fn folder() -> Option<PathBuf> {
    Some(system::own().ok()?.join("quota"))
}
pub fn read(p: Provider) -> Vec<Card> {
    read_of((p, Account::default()))
}
pub fn read_of(owner: Owner) -> Vec<Card> {
    folder().map_or_else(Vec::new, |folder| read_in(&folder, owner))
}
/// Keeps what an assistant told, unless something newer is there. A part of an answer is
/// not kept, because the rest would be lost. When this fails the numbers only come later
/// the next time, so nobody is told.
pub fn keep(owner: Owner, cards: &[Card]) {
    if let Some(folder) = folder() {
        keep_in(&folder, owner, cards)
    }
}
pub(crate) fn file(folder: &Path, (p, account): Owner) -> PathBuf {
    match account.usual() {
        true => folder.join(format!("{}.json", p.bin())),
        false => folder.join(format!("{}-{account}.json", p.bin())),
    }
}
fn read_in(folder: &Path, p: Owner) -> Vec<Card> {
    let known = || {
        let mut data = Vec::new();
        let file = File::open(file(folder, p)).ok()?;
        file.take(LARGEST).read_to_end(&mut data).ok()?;
        let v = json::parse(&data)?;
        let cards = v["cards"].items().iter().take(8).filter_map(Card::decode);
        // Written while the clock was wrong, it would be newer than every answer.
        Some(cards.filter(|c| c.owner() == p && !c.ahead()).collect())
    };
    known().unwrap_or_default()
}
fn keep_in(folder: &Path, p: Owner, cards: &[Card]) {
    let whole = |c: &&Card| c.owner() == p && c.complete;
    let own: Vec<_> = cards.iter().filter(whole).collect();
    let newest = own.iter().map(|c| c.at).max().unwrap_or(0);
    if newest <= 0 || read_in(folder, p).iter().any(|old| old.at > newest) {
        return;
    }
    let rows: Vec<_> = own.iter().map(|c| c.encode()).collect();
    let text = format!(r#"{{"cards":[{}]}}"#, rows.join(","));
    if system::private(folder).is_ok() {
        let _ = system::atomic(&file(folder, p), text.as_bytes());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::allowance::Window;

    #[test]
    fn the_last_answer_is_kept_for_each_assistant() {
        let folder = std::env::temp_dir().join(format!("ortak-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        const CODEX: Owner = (Provider::Codex, Account::USUAL);
        const CLAUDE: Owner = (Provider::Claude, Account::USUAL);
        let told = |(p, account): Owner, at, used| {
            let mut card = Card::new(p, "test", at);
            card.whose = account;
            card.account = Some(7);
            card.complete = true;
            card.windows
                .push(Window::used(10080, used, Some(at + 60)).unwrap());
            card
        };
        assert!(read_in(&folder, CLAUDE).is_empty());
        let [codex, claude] = [told(CODEX, 50, 10.), told(CLAUDE, 60, 20.)];
        let all = [codex.clone(), claude.clone()];
        keep_in(&folder, CODEX, &all);
        keep_in(&folder, CLAUDE, &all);
        let kept = read_in(&folder, CLAUDE);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].at, kept[0].account), (60, None));
        let row = &kept[0].windows[0];
        assert_eq!((row.remaining, row.reset), (Some(80.), Some(120)));
        let other = &read_in(&folder, CODEX)[0].windows[0];
        assert_eq!((other.remaining, other.reset), (Some(90.), Some(110)));
        // Neither an older answer nor a part of one takes the place of this one.
        let mut part = told(CLAUDE, 61, 90.);
        part.complete = false;
        for cards in [vec![told(CLAUDE, 59, 90.)], vec![part], vec![]] {
            keep_in(&folder, CLAUDE, &cards);
            assert_eq!(read_in(&folder, CLAUDE)[0].at, 60);
        }
        // The clock was a day ahead when somebody was asked.
        let day = crate::time::now() + 86_400;
        keep_in(&folder, CLAUDE, &[told(CLAUDE, day, 90.)]);
        assert!(read_in(&folder, CLAUDE).is_empty());
        keep_in(&folder, CLAUDE, &all);
        assert_eq!(read_in(&folder, CLAUDE)[0].at, 60);
        std::fs::write(file(&folder, CLAUDE), "{").unwrap();
        assert!(read_in(&folder, CLAUDE).is_empty());
        keep_in(&folder, CLAUDE, &all);
        assert_eq!(read_in(&folder, CLAUDE).len(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
