//! The threads of the background, for as long as the window lives.
//!
//! iced waits for all of their work when its loop is over, and knows no limit. After a fault in
//! the window that can be for ever: one of them reads what an assistant says, and that goes on.
//! The last picture stays on the screen then and hears nobody. So they get a limit here, and so
//! does everything that comes after them.
use iced::{Executor, futures};
use std::{process, thread, time::Duration};
use tokio::runtime::Runtime;

/// How long the end of the program may take.
struct End {
    /// For the runtime to finish its outstanding tasks.
    work: Duration,
    /// For everything else that is cleared away then.
    rest: Duration,
    /// What the program says when that was not enough.
    code: i32,
}
impl End {
    /// From now on the program has this long.
    fn begins(self) {
        let End { work, rest, code } = self;
        let ends = move || {
            thread::sleep(work + rest);
            process::exit(code)
        };
        let _ = thread::Builder::new().name("end".into()).spawn(ends);
    }
}
/// Whoever starts the program again at once does not wait longer for this one (arrive.rs).
const QUIT: End = End {
    work: Duration::from_secs(5),
    rest: Duration::from_secs(15),
    code: 0,
};
/// There is nothing left that would be worth the wait.
const FAULT: End = End {
    work: Duration::from_secs(1),
    rest: Duration::from_secs(5),
    code: 101,
};

/// Start the deadline as soon as exit is confirmed, before waiting for any cleanup.
pub(crate) fn quits() {
    if cfg!(test) {
        return;
    }
    #[cfg(all(windows, not(any(test, feature = "visual-test"))))]
    crate::pulse::watch::ends();
    QUIT.begins()
}

/// The threads of tokio that iced would use by itself. Empty once they were let go.
pub struct Threads(Option<Runtime>);

impl Threads {
    fn there(&self) -> &Runtime {
        self.0.as_ref().expect("the threads live as long as this")
    }
    /// What is not done in time goes on until the program is gone.
    fn let_go(&mut self, limit: Duration) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_timeout(limit)
        }
    }
}
impl Executor for Threads {
    fn new() -> Result<Self, futures::io::Error> {
        Runtime::new().map(|runtime| Self(Some(runtime)))
    }
    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        self.there().spawn(future);
    }
    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.there().block_on(future)
    }
    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _inside = self.there().enter();
        f()
    }
}
/// The loop of the window is over, by the wish of the user or by a fault.
impl Drop for Threads {
    fn drop(&mut self) {
        if self.0.is_none() {
            return;
        }
        #[cfg(all(windows, not(any(test, feature = "visual-test"))))]
        crate::pulse::watch::ends();
        let end = if thread::panicking() { FAULT } else { QUIT };
        let work = end.work;
        // Something else can hang while the rest of the program is cleared away.
        end.begins();
        self.let_go(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::channel, time::Instant};

    #[test]
    fn work_that_never_ends_does_not_hold_up_the_end() {
        let mut threads = Threads::new().unwrap();
        let (begins, begun) = channel();
        let (_open, waits) = channel::<()>();
        let job = move || {
            begins.send(()).unwrap();
            let _ = waits.recv();
        };
        threads.enter(|| drop(tokio::task::spawn_blocking(job)));
        begun.recv().unwrap();
        let start = Instant::now();
        threads.let_go(Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(10));
        // Nothing is left that a second end would have to wait for.
        assert!(threads.0.is_none());
    }
    #[test]
    fn work_that_is_nearly_done_is_waited_for() {
        let mut threads = Threads::new().unwrap();
        let (begins, begun) = channel();
        let (ends, ended) = channel();
        let job = move || {
            begins.send(()).unwrap();
            thread::sleep(Duration::from_millis(50));
            ends.send(()).unwrap()
        };
        threads.enter(|| drop(tokio::task::spawn_blocking(job)));
        begun.recv().unwrap();
        threads.let_go(QUIT.work);
        assert!(ended.try_recv().is_ok());
    }
    #[test]
    fn it_does_for_iced_what_its_own_threads_do() {
        let mut threads = Threads::new().unwrap();
        let (tells, told) = channel();
        // A timer needs the threads around it.
        threads.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            tells.send(1).unwrap()
        });
        assert_eq!(told.recv().unwrap(), 1);
        assert_eq!(threads.block_on(async { 2 }), 2);
        assert!(threads.enter(|| tokio::runtime::Handle::try_current().is_ok()));
        threads.let_go(QUIT.work)
    }
}
