//! The thread that talks to the system. Such a call can take seconds or never
//! return, so the window only leaves orders at the `Desk`.
use super::{Act, Click, Note, State, chats::Chats};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// How long an answer about the state counts as fresh.
const FRESH: Duration = Duration::from_secs(5);
/// How long the end of the program waits for the thread to tidy up.
const PATIENCE: Duration = Duration::from_millis(500);
const STOPPED: &str = "Bildirimler durdu. Huddlemux’u kapatıp yeniden aç.";

/// What a system has to offer. All of it runs on the thread of `run`; what is
/// known only later goes to `Desk::report` and `Desk::click`.
pub trait System {
    /// Shows `note` in place of an older one for the same chat.
    fn show(&mut self, note: Note);
    /// Takes the note of a chat back.
    fn clear(&mut self, chat: u64);
    /// Finds out whether a note would appear.
    fn check(&mut self);
    /// Takes back what is still shown: a click on it would reach nobody.
    fn close(&mut self);
}

enum Order {
    Show(Note),
    Clear(u64),
    Check,
}
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Open,
    /// The owner is gone, the thread tidies up.
    Closing,
    /// There is no thread any more.
    Over,
}
struct Inner {
    /// The last word about each chat: a note to show, or None to take it back.
    /// Many only gather while the system is stuck.
    orders: Chats<Option<Note>>,
    /// The state has to be found out again.
    check: bool,
    state: State,
    /// When the system was last asked for its state.
    asked: Instant,
    stage: Stage,
}
/// Stands between the window, the thread and the callbacks of the system.
pub struct Desk {
    clicked: Box<dyn Fn(Click) + Send + Sync>,
    inner: Mutex<Inner>,
    bell: Condvar,
}
impl Desk {
    /// Starts the thread. `open` runs there, because the objects of a system can
    /// belong to the thread that made them; its error is shown as the state.
    pub fn start<S: System>(
        clicked: Box<dyn Fn(Click) + Send + Sync>,
        open: impl FnOnce(&Arc<Desk>) -> Result<S, String> + Send + 'static,
    ) -> Arc<Self> {
        let desk = Arc::new(Self {
            clicked,
            inner: Mutex::new(Inner {
                orders: Chats::default(),
                check: false,
                state: State::Unknown,
                asked: Instant::now(),
                stage: Stage::Open,
            }),
            bell: Condvar::new(),
        });
        let own = desk.clone();
        let thread = thread::Builder::new().name("notify".into());
        if thread.spawn(move || run(&own, open)).is_err() {
            desk.over(Some(STOPPED))
        }
        desk
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Leaves the last word about a chat: a note, or None to take it back.
    pub fn order(&self, chat: u64, note: Option<Note>) {
        let mut inner = self.lock();
        if inner.stage == Stage::Open {
            inner.orders.put(chat, note);
            self.bell.notify_all()
        }
    }
    /// What is known now. An old answer is renewed in the background, because
    /// the user can change the settings of the system at any time.
    pub fn state(&self) -> State {
        let mut inner = self.lock();
        if inner.stage == Stage::Open && inner.asked.elapsed() >= FRESH {
            inner.asked = Instant::now();
            inner.check = true;
            self.bell.notify_all()
        }
        inner.state.clone()
    }
    /// For the system, from any thread.
    pub fn report(&self, state: State) {
        let mut inner = self.lock();
        if inner.stage == Stage::Open {
            inner.state = state
        }
    }
    /// For the system, from any thread: the note itself was clicked.
    #[cfg_attr(windows, allow(dead_code))] // A toast tells more.
    pub fn click(&self, chat: u64) {
        let (about, act) = ((0, 0), Act::Open);
        self.act(Click { chat, about, act })
    }
    /// The same for everything that can be done with a note. A panic must not run into
    /// the code of the system.
    pub fn act(&self, click: Click) {
        let open = self.lock().stage == Stage::Open;
        if open {
            let _ = catch_unwind(AssertUnwindSafe(|| (self.clicked)(click)));
        }
    }
    /// The next order; None once the owner is gone.
    fn next(&self) -> Option<Order> {
        let mut inner = self.lock();
        while inner.stage == Stage::Open {
            if let Some((chat, note)) = inner.orders.first() {
                return Some(note.map_or(Order::Clear(chat), Order::Show));
            }
            if std::mem::take(&mut inner.check) {
                return Some(Order::Check);
            }
            inner = self
                .bell
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner)
        }
        None
    }
    /// Lets the thread tidy up, but not for long: the system can be stuck.
    pub fn close(&self) {
        let mut inner = self.lock();
        if inner.stage == Stage::Open {
            inner.stage = Stage::Closing;
            self.bell.notify_all();
            let _ = self
                .bell
                .wait_timeout_while(inner, PATIENCE, |inner| inner.stage != Stage::Over);
        }
    }
    fn over(&self, reason: Option<&str>) {
        let mut inner = self.lock();
        inner.orders = Chats::default();
        inner.stage = Stage::Over;
        if let Some(reason) = reason {
            inner.state = State::Off(reason.into())
        }
        self.bell.notify_all()
    }
}
/// Says that the thread is gone, also when it panicked.
struct End<'a>(&'a Desk);
impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.over(thread::panicking().then_some(STOPPED))
    }
}
fn run<S: System>(desk: &Arc<Desk>, open: impl FnOnce(&Arc<Desk>) -> Result<S, String>) {
    let _end = End(desk);
    let mut system = match open(desk) {
        Ok(system) => system,
        Err(reason) => return desk.report(State::Off(reason)),
    };
    system.check();
    while let Some(order) = desk.next() {
        match order {
            Order::Show(note) => system.show(note),
            Order::Clear(chat) => system.clear(chat),
            Order::Check => system.check(),
        }
    }
    system.close()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::{Kind, chats::MAX};
    use std::sync::mpsc::{Receiver, Sender, channel};

    /// Generous, because the machine may be busy; only a failure takes this long.
    const LONG: Duration = Duration::from_secs(60);

    /// A system that tells the test what it was asked. With a gate it does
    /// nothing before the test lets it through.
    struct Fake {
        told: Sender<String>,
        gate: Option<Receiver<()>>,
    }
    impl Fake {
        fn tell(&self, what: String) {
            let _ = self.told.send(what);
            if let Some(gate) = &self.gate {
                let _ = gate.recv();
            }
        }
    }
    impl System for Fake {
        fn show(&mut self, note: Note) {
            if note.title == "panic" {
                // Like a panic, without its message in the test output.
                std::panic::resume_unwind(Box::new(()))
            }
            self.tell(format!("{} {}", note.chat, note.title))
        }
        fn clear(&mut self, chat: u64) {
            self.tell(format!("{chat} -"))
        }
        fn check(&mut self) {
            self.tell("check".into())
        }
        fn close(&mut self) {
            self.tell("close".into())
        }
    }
    fn desk(clicked: impl Fn(u64) + Send + Sync + 'static) -> (Arc<Desk>, Receiver<String>) {
        let (told, heard) = channel();
        let gate = None;
        let clicked = Box::new(move |click: Click| clicked(click.chat));
        let desk = Desk::start(clicked, move |_| Ok(Fake { told, gate }));
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "check");
        (desk, heard)
    }
    /// The thread is inside the first `check` until something is sent.
    fn gated() -> (Arc<Desk>, Receiver<String>, Sender<()>) {
        let (told, heard) = channel();
        let (go, gate) = channel();
        let gate = Some(gate);
        let desk = Desk::start(Box::new(|_| ()), move |_| Ok(Fake { told, gate }));
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "check");
        (desk, heard, go)
    }
    fn show(desk: &Desk, chat: u64, title: &str) {
        let note = Note::new(chat, Kind::Ready, title, "");
        desk.order(chat, Some(note))
    }
    /// How many orders wait. Takes them away.
    fn waiting(desk: &Desk) -> usize {
        let mut inner = desk.lock();
        std::iter::from_fn(|| inner.orders.first()).count()
    }
    /// Waits for the thread to end; true if it did.
    fn ended(desk: &Desk) -> bool {
        let inner = desk.lock();
        let (inner, _) = desk
            .bell
            .wait_timeout_while(inner, LONG, |inner| inner.stage != Stage::Over)
            .unwrap();
        inner.stage == Stage::Over
    }

    #[test]
    fn orders_arrive_one_by_one() {
        let (desk, heard) = desk(|_| ());
        show(&desk, 1, "a");
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "1 a");
        show(&desk, 1, "b");
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "1 b");
        desk.order(1, None);
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "1 -");
        desk.close();
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "close");
        assert!(ended(&desk));
        // Nobody is left to take an order.
        show(&desk, 1, "c");
        assert!(heard.recv().is_err() && waiting(&desk) == 0)
    }
    #[test]
    fn only_the_last_word_about_a_chat_waits() {
        let (desk, heard, go) = gated();
        show(&desk, 1, "a");
        show(&desk, 2, "a");
        show(&desk, 1, "b");
        show(&desk, 3, "a");
        desk.order(2, None);
        desk.order(3, None);
        show(&desk, 3, "b");
        // Dropping the gate lets everything through.
        drop(go);
        for order in ["1 b", "2 -", "3 b"] {
            assert_eq!(heard.recv_timeout(LONG).unwrap(), order)
        }
        desk.close();
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "close")
    }
    #[test]
    fn a_stuck_system_holds_nobody_up() {
        let (desk, heard, go) = gated();
        for chat in 0..1000 {
            show(&desk, chat, "a");
            desk.state();
        }
        assert_eq!(waiting(&desk), MAX);
        let start = Instant::now();
        desk.close();
        assert!(start.elapsed() >= PATIENCE && start.elapsed() < LONG);
        assert!(desk.lock().stage == Stage::Closing);
        // Free again, it forgets the orders and tidies up.
        drop(go);
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "close");
        assert!(ended(&desk))
    }
    #[test]
    fn a_dead_thread_does_no_harm() {
        let (desk, heard, go) = gated();
        desk.report(State::Ready);
        show(&desk, 1, "panic");
        show(&desk, 2, "nobody takes this one");
        drop(go);
        assert!(ended(&desk));
        assert_eq!(waiting(&desk), 0);
        assert_eq!(desk.state(), State::Off(STOPPED.into()));
        for chat in 0..1000 {
            show(&desk, chat, "a");
            desk.order(chat, None)
        }
        assert_eq!(waiting(&desk), 0);
        // Late news of the system changes nothing, and closing does not wait.
        desk.report(State::Ready);
        desk.close();
        assert_eq!(desk.state(), State::Off(STOPPED.into()));
        assert!(heard.recv().is_err())
    }
    #[test]
    fn a_system_that_cannot_start_says_why() {
        let open = |_: &Arc<Desk>| Err::<Fake, _>("Neden".into());
        let desk = Desk::start(Box::new(|_| ()), open);
        assert!(ended(&desk));
        show(&desk, 1, "a");
        assert_eq!(desk.state(), State::Off("Neden".into()));
        assert_eq!(waiting(&desk), 0)
    }
    #[test]
    fn an_old_state_is_renewed_once() {
        let (desk, heard) = desk(|_| ());
        assert_eq!(desk.state(), State::Unknown);
        desk.report(State::Ready);
        assert_eq!(desk.state(), State::Ready);
        let past = Instant::now().checked_sub(FRESH * 2).unwrap();
        desk.lock().asked = past;
        // The old answer comes at once, the question goes out in the background.
        assert_eq!(desk.state(), State::Ready);
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "check");
        assert!(desk.lock().asked > past);
        desk.lock().asked = Instant::now();
        desk.state();
        desk.close();
        assert_eq!(heard.recv_timeout(LONG).unwrap(), "close")
    }
    #[test]
    fn a_click_reaches_the_window_until_it_is_gone() {
        let (tx, clicks) = channel();
        let (desk, _heard) = desk(move |chat| {
            let _ = tx.send(chat);
            if chat == 7 {
                std::panic::resume_unwind(Box::new(()))
            }
        });
        // The first one panics, the next one still arrives.
        desk.click(7);
        desk.click(8);
        desk.close();
        desk.click(9);
        drop(desk);
        assert_eq!(clicks.iter().take(3).collect::<Vec<_>>(), [7, 8])
    }
}
