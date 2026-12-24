//! The last quotas that the assistants told, so that they show before anybody is asked
//! again. One file for each assistant: two programs never write over what the other one
//! has learnt. It holds percentages, times and the name of the plan, but no account.
use super::Card;
use crate::{json, model::Provider, system};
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
    folder().map_or_else(Vec::new, |folder| read_in(&folder, p))
}
/// Keeps what an assistant told, unless something newer is there. A part of an answer is
/// not kept, because the rest would be lost. When this fails the numbers only come later
/// the next time, so nobody is told.
pub fn keep(p: Provider, cards: &[Card]) {
    if let Some(folder) = folder() {
        keep_in(&folder, p, cards)
    }
}
fn file(folder: &Path, p: Provider) -> PathBuf {
    folder.join(format!("{}.json", p.bin()))
}
fn read_in(folder: &Path, p: Provider) -> Vec<Card> {
    let known = || {
        let mut data = Vec::new();
        let file = File::open(file(folder, p)).ok()?;
        file.take(LARGEST).read_to_end(&mut data).ok()?;
        let v = json::parse(&data)?;
        let cards = v["cards"].items().iter().take(8).filter_map(Card::decode);
        // Written while the clock was wrong, it would be newer than every answer.
        Some(cards.filter(|c| c.provider == p && !c.ahead()).collect())
    };
    known().unwrap_or_default()
}
fn keep_in(folder: &Path, p: Provider, cards: &[Card]) {
    let whole = |c: &&Card| c.provider == p && c.complete;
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
        let told = |p, at, used| {
            let mut card = Card::new(p, "test", at);
            card.account = Some(7);
            card.complete = true;
            card.windows
                .push(Window::used(10080, used, Some(at + 60)).unwrap());
            card
        };
        assert!(read_in(&folder, Provider::Claude).is_empty());
        let [codex, claude] = [
            told(Provider::Codex, 50, 10.),
            told(Provider::Claude, 60, 20.),
        ];
        let all = [codex.clone(), claude.clone()];
        keep_in(&folder, Provider::Codex, &all);
        keep_in(&folder, Provider::Claude, &all);
        let kept = read_in(&folder, Provider::Claude);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].at, kept[0].account), (60, None));
        let row = &kept[0].windows[0];
        assert_eq!((row.remaining, row.reset), (Some(80.), Some(120)));
        let other = &read_in(&folder, Provider::Codex)[0].windows[0];
        assert_eq!((other.remaining, other.reset), (Some(90.), Some(110)));
        // Neither an older answer nor a part of one takes the place of this one.
        let mut part = told(Provider::Claude, 61, 90.);
        part.complete = false;
        for cards in [vec![told(Provider::Claude, 59, 90.)], vec![part], vec![]] {
            keep_in(&folder, Provider::Claude, &cards);
            assert_eq!(read_in(&folder, Provider::Claude)[0].at, 60);
        }
        // The clock was a day ahead when somebody was asked.
        let day = crate::time::now() + 86_400;
        keep_in(
            &folder,
            Provider::Claude,
            &[told(Provider::Claude, day, 90.)],
        );
        assert!(read_in(&folder, Provider::Claude).is_empty());
        keep_in(&folder, Provider::Claude, &all);
        assert_eq!(read_in(&folder, Provider::Claude)[0].at, 60);
        std::fs::write(file(&folder, Provider::Claude), "{").unwrap();
        assert!(read_in(&folder, Provider::Claude).is_empty());
        keep_in(&folder, Provider::Claude, &all);
        assert_eq!(read_in(&folder, Provider::Claude).len(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
