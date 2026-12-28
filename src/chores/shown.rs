//! The list as a terminal shows it.
use super::Chore;

/// Each command keeps its number as long as it runs, and no other one gets it later. So a
/// number that somebody read a while ago never ends the wrong command.
#[derive(Debug, Default)]
pub struct Shown {
    rows: Vec<(u32, Chore)>,
    last: u32,
    /// The assistant was asked to end these.
    ending: Vec<String>,
}
impl Shown {
    pub fn rows(&self) -> &[(u32, Chore)] {
        &self.rows
    }
    /// Takes over what runs now. True when that is something else than before.
    pub fn tell(&mut self, now: &[Chore]) -> bool {
        if self.rows.iter().map(|(_, c)| c).eq(now) {
            return false;
        }
        let old = std::mem::take(&mut self.rows);
        for chore in now {
            let known = old.iter().find(|(_, c)| c.id == chore.id);
            let number = known.map_or(self.last + 1, |(n, _)| *n);
            self.last = self.last.max(number);
            self.rows.push((number, chore.clone()))
        }
        let rows = &self.rows;
        self.ending
            .retain(|id| rows.iter().any(|(_, c)| c.id == *id));
        true
    }
    pub fn end(&mut self, id: &str) {
        if !self.ends(id) {
            self.ending.push(id.into())
        }
    }
    pub fn ends(&self, id: &str) -> bool {
        self.ending.iter().any(|e| e == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn chores(ids: &[&str]) -> Vec<Chore> {
        let since = Instant::now();
        let chore = |id: &&str| Chore {
            id: (*id).into(),
            title: format!("komut {id}"),
            since,
            ends: true,
        };
        ids.iter().map(chore).collect()
    }
    fn numbers(shown: &Shown) -> Vec<(u32, &str)> {
        let rows = shown.rows().iter();
        rows.map(|(n, c)| (*n, c.id.as_str())).collect()
    }

    #[test]
    fn a_number_never_comes_to_mean_another_command() {
        let mut shown = Shown::default();
        let first = chores(&["a", "b"]);
        assert!(shown.tell(&first));
        assert!(!shown.tell(&first), "nothing is new");
        assert_eq!(numbers(&shown), [(1, "a"), (2, "b")]);
        assert!(shown.tell(&chores(&["b", "c"])));
        assert_eq!(numbers(&shown), [(2, "b"), (3, "c")]);
        assert!(shown.tell(&[]) && shown.rows().is_empty());
        shown.tell(&chores(&["d"]));
        assert_eq!(numbers(&shown), [(4, "d")]);
    }
    #[test]
    fn what_is_being_ended_is_remembered_until_it_is_gone() {
        let mut shown = Shown::default();
        shown.tell(&chores(&["a", "b"]));
        shown.end("a");
        assert!(shown.ends("a") && !shown.ends("b"));
        shown.tell(&chores(&["b"]));
        shown.tell(&chores(&["a", "b"]));
        assert!(!shown.ends("a"));
    }
}
