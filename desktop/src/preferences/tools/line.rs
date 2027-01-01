//! What a window asks of the rules of one computer, one after the other and in the order in which
//! the user did it. Else a rule that was put in and taken out at once could stay: taken out first,
//! it is not there yet.
use huddlemux_core::rules::Rules;
use std::{
    collections::VecDeque,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

type Work = Box<dyn FnOnce() -> Result<Rules, String> + Send>;
struct Job {
    number: u64,
    /// It changes the rules, so the user has to hear when it fails.
    saves: bool,
    work: Work,
}
/// What came of one of them.
pub(super) struct Done {
    number: u64,
    pub saves: bool,
    pub rules: Result<Rules, String>,
}
#[derive(Default)]
pub(super) struct Line {
    waiting: Mutex<VecDeque<Job>>,
    /// Whoever works on one has it.
    turn: Mutex<()>,
    last: AtomicU64,
}
fn enter<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Line {
    /// Takes a place. Each one that is added needs one `next`.
    pub fn add(&self, saves: bool, work: impl FnOnce() -> Result<Rules, String> + Send + 'static) {
        let number = self.last.fetch_add(1, SeqCst) + 1;
        enter(&self.waiting).push_back(Job {
            number,
            saves,
            work: Box::new(work),
        })
    }
    /// Does the one that has waited longest, which need not be that of the caller.
    pub fn next(&self) -> Option<Done> {
        let _turn = enter(&self.turn);
        let job = enter(&self.waiting).pop_front()?;
        Some(Done {
            number: job.number,
            saves: job.saves,
            rules: (job.work)(),
        })
    }
    /// Nothing was asked for after it, so this is how the rules are now.
    pub fn is_last(&self, done: &Done) -> bool {
        self.last.load(SeqCst) == done.number
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_changes_of_a_window_go_out_in_the_order_in_which_they_were_made() {
        let line = Arc::new(Line::default());
        let file = Arc::new(Mutex::new(Vec::new()));
        for n in 0..20 {
            let file = file.clone();
            line.add(true, move || {
                let mut file = enter(&file);
                file.push(n.to_string());
                Ok(Rules {
                    allow: file.clone(),
                    ..Rules::default()
                })
            });
        }
        // Whichever of the tasks begins first.
        let tasks = (0..20).map(|_| {
            let line = line.clone();
            std::thread::spawn(move || line.next().unwrap())
        });
        let tasks: Vec<_> = tasks.collect();
        let done = tasks.into_iter().map(|task| task.join().unwrap());
        let done: Vec<_> = done.collect();
        let all: Vec<_> = (0..20).map(|n| n.to_string()).collect();
        assert_eq!(*enter(&file), all);
        // Only the last answer is shown, and it has all of them.
        let last: Vec<_> = done.iter().filter(|done| line.is_last(done)).collect();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].rules.as_ref().unwrap().allow, all);
        assert!(line.next().is_none());
    }
}
