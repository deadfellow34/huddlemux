//! The way of the messages to the thread of a chat. The thread ends by itself after a rest, and
//! to let go of its assistant takes a while. A message that comes meanwhile must not lie in a
//! line that nobody reads any more: whether the line is shut is decided under a lock.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

type Shut = Arc<Mutex<bool>>;
pub(in crate::remote) struct Sender<T> {
    jobs: mpsc::SyncSender<T>,
    shut: Shut,
}
pub(in crate::remote) struct Receiver<T> {
    jobs: mpsc::Receiver<T>,
    shut: Shut,
}
#[derive(Debug, PartialEq, Eq)]
pub(in crate::remote) enum Refused<T> {
    /// One already waits there.
    Full,
    /// Nobody reads it any more, and this needs a new line.
    Shut(T),
}

pub(in crate::remote) fn line<T>() -> (Sender<T>, Receiver<T>) {
    let (send, receive) = mpsc::sync_channel(1);
    let shut = Shut::default();
    let sender = Sender {
        jobs: send,
        shut: shut.clone(),
    };
    let receiver = Receiver {
        jobs: receive,
        shut,
    };
    (sender, receiver)
}
fn hold(shut: &Shut) -> MutexGuard<'_, bool> {
    shut.lock().unwrap_or_else(PoisonError::into_inner)
}
impl<T> Sender<T> {
    pub fn hand(&self, job: T) -> Result<(), Refused<T>> {
        let shut = hold(&self.shut);
        if *shut {
            return Err(Refused::Shut(job));
        }
        self.jobs.try_send(job).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => Refused::Full,
            mpsc::TrySendError::Disconnected(job) => Refused::Shut(job),
        })
    }
}
impl<T> Receiver<T> {
    pub fn next(&self) -> Option<T> {
        self.jobs.recv().ok()
    }
    /// None inside: nobody will send one any more.
    pub fn within(&self, time: Duration) -> Option<Option<T>> {
        match self.jobs.recv_timeout(time) {
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            next => Some(next.ok()),
        }
    }
    /// One that has come up to this moment. Without one the line is shut.
    pub fn last(&self) -> Option<T> {
        let mut shut = hold(&self.shut);
        let job = self.jobs.try_recv().ok();
        *shut = job.is_none();
        job
    }
}

#[test]
fn no_message_lies_in_a_line_that_nobody_reads() {
    let (send, receive) = line();
    assert_eq!(send.hand(1), Ok(()));
    assert_eq!(send.hand(2), Err(Refused::Full));
    assert_eq!(receive.next(), Some(1));
    assert_eq!(receive.within(Duration::ZERO), None);
    // It came while the thread was about to end.
    assert_eq!(send.hand(3), Ok(()));
    assert_eq!(receive.last(), Some(3));
    assert_eq!(send.hand(4), Ok(()));
    assert_eq!(receive.within(Duration::ZERO), Some(Some(4)));
    assert_eq!(receive.last(), None);
    // The thread is still there, and reads no more.
    assert_eq!(send.hand(5), Err(Refused::Shut(5)));
    drop(receive);
    assert_eq!(send.hand(6), Err(Refused::Shut(6)));
    let (send, receive) = line::<u8>();
    drop(send);
    assert_eq!(receive.within(Duration::from_secs(9)), Some(None));
    assert_eq!((receive.next(), receive.last()), (None, None));
}
