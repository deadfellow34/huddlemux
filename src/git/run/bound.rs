//! One end for all the questions that lead to something larger. The functions that ask them only
//! know a folder, so the end belongs to the thread.
use std::{
    cell::RefCell,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

thread_local! {
    /// What ends the questions of this thread early, see `bound`.
    static BOUND: RefCell<Option<(Instant, Arc<AtomicBool>)>> = const { RefCell::new(None) };
}
/// Does work that asks Git many things, and that somebody can stop. Every question in it ends
/// with `cancel`, and at `until` at the latest. Alone each of them could take its full time.
pub(in crate::git) fn bound<T>(
    until: Instant,
    cancel: &Arc<AtomicBool>,
    work: impl FnOnce() -> T,
) -> T {
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BOUND.set(None)
        }
    }
    BOUND.set(Some((until, cancel.clone())));
    let _free = Free;
    work()
}
/// The limits of a question that may take `time` by itself.
pub(super) fn allowed(time: Duration) -> (Duration, Arc<AtomicBool>) {
    match BOUND.with_borrow(Clone::clone) {
        Some((until, cancel)) => {
            let left = until.saturating_duration_since(Instant::now());
            (time.min(left), cancel)
        }
        None => (time, Arc::default()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{LATE, LOCAL, gather, records_within, tests::shell};
    use super::*;

    #[test]
    fn questions_of_one_work_share_its_end() {
        let started = Instant::now();
        let list = || records_within(&mut shell("sleep 1000"), LOCAL, &mut |_| true);
        let ask = || gather(&mut shell("sleep 1000"), vec![]).err();
        let both = |until, cancel: &Arc<AtomicBool>| bound(until, cancel, || (list(), ask()));
        let soon = Instant::now() + Duration::from_millis(300);
        let late = both(soon, &Arc::default());
        assert_eq!(late, (Ok(false), Some(LATE.into())));
        let stopped = both(started + LOCAL, &Arc::new(AtomicBool::new(true)));
        assert_eq!(stopped, (Ok(false), Some("İptal edildi.".into())));
        assert!(started.elapsed() < LOCAL / 2, "{:?}", started.elapsed());
        // The next one on this thread is alone again, also after a panic.
        let dies = || bound(soon, &Arc::default(), || panic!("a planned end"));
        assert!(std::panic::catch_unwind(dies).is_err());
        assert_eq!(allowed(LOCAL).0, LOCAL);
        let answer = gather(&mut shell("echo bir"), vec![]).unwrap();
        assert_eq!(answer.out, b"bir\n");
    }
}
