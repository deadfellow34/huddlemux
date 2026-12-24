//! The backend against a service that the test plays, over a socket pair.
use super::*;
use crate::notify::{Notifier, chats::MAX};
use async_io::Async;
use std::{
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel},
};
use zbus::{
    export::serde::Serialize,
    message::{Body, Header},
    zvariant::{DynamicType, OwnedValue},
};

const GUID: &str = "0123456789abcdef0123456789abcdef";
const FULL: &[&str] = &["actions", "body", "body-markup"];
/// Generous, because the machine may be busy; only a failure takes this long.
const LONG: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
enum Heard {
    /// The number to replace, both texts, the actions and the time.
    Notify(u32, String, String, Vec<String>, i32),
    /// The service that was asked and the number.
    Close(String, u32),
}
/// The bus and the notification service in one.
struct Service {
    conn: Connection,
    /// Its name on the bus. Another name is another service, which has already
    /// given number 41 to another program.
    name: Arc<Mutex<&'static str>>,
    heard: Receiver<Heard>,
}
impl Service {
    /// Returns the end for the backend, too.
    fn start(abilities: &'static [&'static str]) -> (Self, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let conn = connection(theirs);
        let calls = MessageIterator::from(&conn);
        let (tx, heard) = channel();
        let name = Arc::new(Mutex::new(":1.5"));
        let (own, now) = (conn.clone(), name.clone());
        thread::spawn(move || {
            let (mut last, mut before) = (40, ":1.5");
            for call in calls.map_while(Result::ok) {
                let name = *now.lock().unwrap();
                if std::mem::replace(&mut before, name) != name {
                    last = 41
                }
                if call.message_type() == Type::MethodCall {
                    let _ = own.send(&answer(&call, name, abilities, &mut last, &tx));
                }
            }
        });
        (Self { conn, name, heard }, connection(ours))
    }
    fn heard(&self) -> Heard {
        self.heard.recv_timeout(LONG).unwrap()
    }
    /// The number that the next note replaces.
    fn replaced(&self) -> u32 {
        match self.heard() {
            Heard::Notify(old, ..) => old,
            other => panic!("{other:?}"),
        }
    }
    fn signal(&self, name: &str, body: &(impl Serialize + DynamicType)) {
        let from = *self.name.lock().unwrap();
        let signal = Message::signal(PATH, SERVICE, name).unwrap();
        let signal = signal.sender(from).unwrap().build(body).unwrap();
        self.conn.send(&signal).unwrap()
    }
    fn click(&self, id: u32) {
        self.signal("ActionInvoked", &(id, "default"))
    }
}
fn connection(socket: UnixStream) -> Connection {
    let socket = Async::new(socket).unwrap();
    connect(Builder::authenticated_socket(socket, GUID).unwrap(), LONG).unwrap()
}
fn answer(
    call: &Message,
    name: &str,
    abilities: &[&str],
    last: &mut u32,
    tx: &Sender<Heard>,
) -> Message {
    let header = call.header();
    let body = call.body();
    match header.member().unwrap().as_str() {
        "AddMatch" => reply(&header, name, &()),
        "GetCapabilities" => reply(&header, name, &abilities),
        "Notify" => {
            let (heard, id) = notify(&body, last);
            let _ = tx.send(heard);
            reply(&header, name, &id)
        }
        "CloseNotification" => {
            let asked = header.destination().unwrap().to_string();
            let _ = tx.send(Heard::Close(asked, body.deserialize().unwrap()));
            reply(&header, name, &())
        }
        other => panic!("{other}"),
    }
}
fn reply(call: &Header<'_>, name: &str, body: &(impl Serialize + DynamicType)) -> Message {
    let reply = Message::method_return(call).unwrap();
    reply.sender(name).unwrap().build(body).unwrap()
}
fn notify(body: &Body, last: &mut u32) -> (Heard, u32) {
    type Hints = HashMap<String, OwnedValue>;
    type Args = (String, u32, String, String, String, Vec<String>, Hints, i32);
    let (app, old, icon, title, text, actions, hints, time): Args = body.deserialize().unwrap();
    assert_eq!((app.as_str(), icon.as_str()), ("Huddlemux", "huddlemux"));
    let file: &str = hints["desktop-entry"].downcast_ref().unwrap();
    assert_eq!(file, "huddlemux-desktop");
    if old == 0 {
        *last += 1
    }
    let id = if old == 0 { *last } else { old };
    (Heard::Notify(old, title, text, actions, time), id)
}
/// A notifier that finds these connections one after the other.
fn notifier(conns: impl IntoIterator<Item = Connection>) -> (Notifier, Receiver<u64>) {
    notifier_with(conns, sync_channel(MAX))
}
fn notifier_with(
    conns: impl IntoIterator<Item = Connection>,
    (tx, clicks): (SyncSender<u64>, Receiver<u64>),
) -> (Notifier, Receiver<u64>) {
    let conns: Vec<_> = conns.into_iter().collect();
    let clicked = move |click: crate::notify::Click| {
        let _ = tx.send(click.chat);
    };
    let open = move |desk: &Arc<Desk>| {
        let mut conns = conns.into_iter();
        let next = move || conns.next().ok_or(zbus::Error::Unsupported);
        Ok(Bus::new(desk, next))
    };
    (Notifier::with(clicked, open), clicks)
}
fn note(chat: u64, kind: Kind) -> Note {
    Note::new(chat, kind, format!("{chat} & <b>"), "<i>x</i> & y")
}
/// Shows notes that replace nothing. The numbers of all but the last one are
/// known to the backend afterwards, because it works through one at a time.
fn show(notifier: &Notifier, service: &Service, chats: &[u64]) {
    for chat in chats {
        notifier.show(note(*chat, Kind::Ready));
        assert_eq!(service.replaced(), 0)
    }
}
fn settled(notifier: &Notifier) -> State {
    let start = std::time::Instant::now();
    while notifier.state() == State::Unknown && start.elapsed() < LONG {
        thread::sleep(Duration::from_millis(5))
    }
    notifier.state()
}

#[test]
fn a_note_fits_what_the_desktop_can_do() {
    let (service, conn) = Service::start(FULL);
    let (notifier, _clicks) = notifier([conn]);
    assert_eq!(settled(&notifier), State::Ready);
    notifier.show(note(7, Kind::Ready));
    // Only the body is markup. The desktop decides how long the note stays.
    let body = "&lt;i&gt;x&lt;/i&gt; &amp; y".to_owned();
    let actions = vec!["default".to_owned(), "Aç".into()];
    let title = "7 & <b>".to_owned();
    assert_eq!(service.heard(), Heard::Notify(0, title, body, actions, -1))
}
#[test]
fn a_simple_desktop_gets_plain_text() {
    let (service, conn) = Service::start(&["body"]);
    let (notifier, _clicks) = notifier([conn]);
    notifier.show(note(7, Kind::Waiting));
    let (title, body) = ("7 & <b>".to_owned(), "<i>x</i> & y".to_owned());
    // Ortak waits, and so does the note.
    assert_eq!(service.heard(), Heard::Notify(0, title, body, vec![], 0))
}
#[test]
fn a_newer_note_takes_the_place_of_the_old_one() {
    let (service, conn) = Service::start(FULL);
    let (notifier, _clicks) = notifier([conn]);
    show(&notifier, &service, &[7, 8]);
    for (chat, old) in [(7, 41), (8, 42), (7, 41)] {
        notifier.show(note(chat, Kind::Failed));
        assert_eq!(service.replaced(), old)
    }
    let closed = |id| Heard::Close(":1.5".into(), id);
    notifier.clear(7);
    assert_eq!(service.heard(), closed(41));
    // Nothing is left of it, neither to take back nor to replace.
    notifier.clear(7);
    show(&notifier, &service, &[7]);
    // The end takes the others back.
    drop(notifier);
    assert_eq!([service.heard(), service.heard()], [42, 43].map(closed))
}
#[test]
fn the_oldest_note_makes_room() {
    let (service, conn) = Service::start(FULL);
    let (notifier, _clicks) = notifier([conn]);
    show(&notifier, &service, &Vec::from_iter(0..=MAX as u64));
    assert_eq!(service.heard(), Heard::Close(":1.5".into(), 41))
}
#[test]
fn a_click_finds_its_chat() {
    let (service, conn) = Service::start(FULL);
    let (notifier, clicks) = notifier([conn]);
    show(&notifier, &service, &[7, 8, 9]);
    // Another program's note, another button, and a signal nobody should send.
    service.click(3);
    service.signal("ActionInvoked", &(41u32, "other"));
    service.signal("ActionInvoked", &"default");
    service.click(42);
    assert_eq!(clicks.recv_timeout(LONG), Ok(8));
    // A closed note is not ours any more.
    service.signal("NotificationClosed", &(42u32, 2u32));
    service.click(42);
    service.click(41);
    assert_eq!(clicks.recv_timeout(LONG), Ok(7));
    assert_eq!(clicks.try_recv(), Err(TryRecvError::Empty));
    show(&notifier, &service, &[8])
}
#[test]
fn late_news_of_a_closed_note_spares_the_next_one() {
    let (service, conn) = Service::start(FULL);
    // Without room for a click, the thread that listens waits for this test.
    let (notifier, clicks) = notifier_with([conn], sync_channel(0));
    show(&notifier, &service, &[7, 8, 9]);
    service.click(42);
    // The user closes the note just before a newer one gets its number.
    service.signal("NotificationClosed", &(41u32, 2u32));
    notifier.show(note(7, Kind::Ready));
    assert_eq!(service.replaced(), 41);
    show(&notifier, &service, &[10]);
    service.click(41);
    service.click(43);
    for chat in [8, 7, 9] {
        assert_eq!(clicks.recv_timeout(LONG), Ok(chat))
    }
}
#[test]
fn a_new_service_does_not_know_the_old_notes() {
    let (service, conn) = Service::start(FULL);
    let (notifier, clicks) = notifier([conn]);
    show(&notifier, &service, &[6, 7]);
    *service.name.lock().unwrap() = ":1.9";
    // Its first note has the number of ours and belongs to another program.
    service.click(41);
    show(&notifier, &service, &[8, 9, 7]);
    service.click(43);
    assert_eq!(clicks.recv_timeout(LONG), Ok(9));
    service.click(42);
    assert_eq!(clicks.recv_timeout(LONG), Ok(8));
    // The old service is asked about its note, whether it is there or not.
    notifier.clear(6);
    assert_eq!(service.heard(), Heard::Close(":1.5".into(), 41));
    notifier.clear(8);
    assert_eq!(service.heard(), Heard::Close(":1.9".into(), 42))
}
#[test]
fn a_lost_connection_is_made_again() {
    let (first, one) = Service::start(FULL);
    let (second, two) = Service::start(FULL);
    let known = one.clone();
    let (notifier, _clicks) = notifier([one, two]);
    show(&notifier, &first, &[7]);
    first.conn.close().unwrap();
    known.closed();
    // The next note goes to the new service, which does not know the old one.
    show(&notifier, &second, &[7])
}
#[test]
fn a_broken_connection_is_not_asked_twice() {
    let (first, one) = Service::start(FULL);
    let (second, two) = Service::start(FULL);
    // Nobody takes the click, so it holds up the thread that listens. More news
    // follow than zbus keeps for it, and zbus does not get to see the end.
    let (notifier, _clicks) = notifier_with([one, two], sync_channel(0));
    show(&notifier, &first, &[7, 8]);
    first.click(41);
    (0..100).for_each(|_| first.click(3));
    first.conn.close().unwrap();
    // One note finds out, the next one arrives.
    notifier.show(note(8, Kind::Ready));
    notifier.show(note(9, Kind::Ready));
    let Heard::Notify(old, title, ..) = second.heard() else {
        panic!()
    };
    assert_eq!((old, title.as_str()), (0, "9 & <b>"))
}
#[test]
fn a_late_answer_does_not_end_a_connection() {
    // Its notes would be forgotten with it.
    let error = |kind: io::ErrorKind| zbus::Error::from(io::Error::from(kind));
    assert!(!broken(&error(io::ErrorKind::TimedOut)));
    assert!(!broken(&zbus::Error::Unsupported));
    assert!(broken(&error(io::ErrorKind::BrokenPipe)))
}
#[test]
fn a_silent_bus_is_given_up() {
    // One says nothing at all, the other one never answers a question.
    for greeted in [false, true] {
        let (_bus, ours) = UnixStream::pair().unwrap();
        let mut ours = Some(Async::new(ours).unwrap());
        let next = move || {
            let ours = ours.take().ok_or(zbus::Error::Unsupported)?;
            let builder = if greeted {
                Builder::authenticated_socket(ours, GUID)?
            } else {
                Builder::socket(ours)
            };
            connect(builder, Duration::from_millis(50))
        };
        let notifier = Notifier::with(|_| (), |desk| Ok(Bus::new(desk, next)));
        assert_eq!(settled(&notifier), State::Off(MISSING.into()))
    }
}
#[test]
fn a_desktop_without_a_service_is_told_apart() {
    let (notifier, _clicks) = notifier([]);
    assert_eq!(settled(&notifier), State::Off(MISSING.into()));
    notifier.show(note(7, Kind::Ready));
    notifier.clear(7);
    assert_eq!(notifier.state(), State::Off(MISSING.into()))
}
