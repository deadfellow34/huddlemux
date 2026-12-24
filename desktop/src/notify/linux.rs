//! The notification service that a Linux desktop offers on the session bus:
//! <https://specifications.freedesktop.org/notification-spec/latest/>.
use super::{
    Kind, Note, State,
    chats::Chats,
    text::escape,
    worker::{Desk, System},
};
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};
use zbus::{
    blocking::{Connection, MessageIterator},
    connection::Builder,
    message::{Message, Sequence, Type},
    zvariant::Value,
};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
/// The signals of the service: clicks and closed notes.
const RULE: &str = "type='signal',sender='org.freedesktop.Notifications',interface='org.freedesktop.Notifications'";
/// The bus may have to start the service first.
const TIMEOUT: Duration = Duration::from_secs(10);
const MISSING: &str = "Masaüstünün bildirim hizmetine ulaşılamadı. Masaüstü bildirimlerini aç ya da dunst gibi bir bildirim hizmeti kur.";
/// What desktop/packaging installs: a desktop file and an icon by these names.
const DESKTOP_FILE: &str = "huddlemux-desktop";
const ICON: &str = "huddlemux";

pub struct Bus {
    desk: Arc<Desk>,
    connect: Box<dyn FnMut() -> zbus::Result<Connection>>,
    link: Option<Link>,
}
pub fn open(desk: &Arc<Desk>) -> Result<Bus, String> {
    Ok(Bus::new(desk, || connect(Builder::session()?, TIMEOUT)))
}
/// The limit of zbus is for questions only. A bus that lets Ortak in and then says
/// nothing would hold the thread for good.
fn connect(builder: Builder<'_>, limit: Duration) -> zbus::Result<Connection> {
    let build = builder.method_timeout(limit).build();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    runtime
        .block_on(async { tokio::time::timeout(limit, build).await })
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
        .map(Connection::from)
}
/// Whether the connection has ended. Every question fails from then on, but
/// `is_closed` says so only later. An answer that is merely late proves nothing.
fn broken(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::InputOutput(e) if e.kind() != io::ErrorKind::TimedOut)
}
impl Bus {
    fn new(desk: &Arc<Desk>, connect: impl FnMut() -> zbus::Result<Connection> + 'static) -> Self {
        Self {
            desk: desk.clone(),
            connect: Box::new(connect),
            link: None,
        }
    }
    /// Asks the service something and reports whether it answered. The connection
    /// is made when it is needed: the bus and the service can start, end and come
    /// back while Ortak runs.
    fn ask<T>(&mut self, question: impl FnOnce(&Link) -> zbus::Result<T>) {
        let link = match self.link.take().filter(|link| !link.conn.is_closed()) {
            Some(link) => Ok(link),
            None => (self.connect)().and_then(|conn| Link::new(conn, &self.desk)),
        };
        let answered = link.is_ok_and(|link| {
            let answer = question(&link);
            if !answer.as_ref().is_err_and(broken) {
                self.link = Some(link)
            }
            answer.is_ok()
        });
        self.desk.report(if answered {
            State::Ready
        } else {
            State::Off(MISSING.into())
        })
    }
}
impl System for Bus {
    fn show(&mut self, note: Note) {
        self.ask(|link| link.show(&note))
    }
    fn clear(&mut self, chat: u64) {
        if let Some(link) = &self.link {
            link.clear(chat)
        }
    }
    fn check(&mut self) {
        self.ask(Link::abilities)
    }
    fn close(&mut self) {
        if let Some(link) = self.link.take() {
            link.close()
        }
    }
}

/// A note as its service knows it. The next service counts from one again, so a
/// number belongs to the unique name that its service has on the bus.
struct Place {
    service: String,
    id: u32,
    /// Where the message that says so stands in the order of arrival.
    since: Sequence,
}
impl Place {
    fn new(from: &Message, id: u32) -> Self {
        let service = from.header().sender().map(ToString::to_string);
        Self {
            service: service.unwrap_or_default(),
            id,
            since: from.recv_position(),
        }
    }
    fn is(&self, other: &Self) -> bool {
        (self.id, &self.service) == (other.id, &other.service)
    }
}
type Shown = Mutex<Chats<Place>>;
fn lock(shown: &Shown) -> MutexGuard<'_, Chats<Place>> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}
struct Link {
    conn: Connection,
    shown: Arc<Shown>,
}
impl Link {
    /// Starts to listen for clicks. That thread ends with the connection.
    fn new(conn: Connection, desk: &Arc<Desk>) -> zbus::Result<Self> {
        let messages = MessageIterator::from(&conn);
        conn.call_method(Some(BUS), BUS_PATH, Some(BUS), "AddMatch", &RULE)?;
        let shown = Arc::new(Shown::default());
        let (desk, known) = (desk.clone(), shown.clone());
        let thread = thread::Builder::new().name("notify-clicks".into());
        thread.spawn(move || {
            for message in messages.map_while(Result::ok) {
                hear(&message, &desk, &known)
            }
        })?;
        Ok(Self { conn, shown })
    }
    /// What the service of this desktop can do. Starts it if necessary.
    fn abilities(&self) -> zbus::Result<Message> {
        let name = "GetCapabilities";
        self.conn
            .call_method(Some(SERVICE), PATH, Some(SERVICE), name, &())
    }
    fn show(&self, note: &Note) -> zbus::Result<()> {
        // Asked every time, because another service can have taken over.
        let abilities = self.abilities()?;
        let service = Place::new(&abilities, 0).service;
        let abilities: Vec<String> = abilities.body().deserialize()?;
        let can = |what: &str| abilities.iter().any(|own| own == what);
        let body = if can("body-markup") {
            escape(&note.body)
        } else {
            note.body.clone()
        };
        // "default" is a click on the note itself. Its label is rarely shown.
        let actions: &[&str] = if can("actions") {
            &["default", "Aç"]
        } else {
            &[]
        };
        let hints = HashMap::from([("desktop-entry", Value::from(DESKTOP_FILE))]);
        // 0 keeps a note until it is closed, -1 leaves the time to the desktop.
        let time = if note.kind == Kind::Waiting { 0 } else { -1 };
        let old = match lock(&self.shown).get(note.chat) {
            Some(old) if old.service == service => old.id,
            _ => 0,
        };
        let (title, body) = (&*note.title, &*body);
        let args = ("Huddlemux", old, ICON, title, body, actions, hints, time);
        let answer = self
            .conn
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "Notify", &args)?;
        let place = Place::new(&answer, answer.body().deserialize()?);
        let oldest = lock(&self.shown).put(note.chat, place);
        if let Some((_, place)) = oldest {
            self.withdraw(&place)
        }
        Ok(())
    }
    fn clear(&self, chat: u64) {
        let place = lock(&self.shown).take(chat);
        if let Some(place) = place {
            self.withdraw(&place)
        }
    }
    /// Asks the service that has the note, not the one that may run now. It fails
    /// if that one or the note is gone, which is fine.
    fn withdraw(&self, place: &Place) {
        let (service, name) = (Some(&*place.service), "CloseNotification");
        let service = service.filter(|service| !service.is_empty());
        let _ = self
            .conn
            .call_method(service, PATH, Some(SERVICE), name, &(place.id,));
    }
    fn close(self) {
        let next = || lock(&self.shown).first();
        while let Some((_, place)) = next() {
            self.withdraw(&place)
        }
        let _ = self.conn.close();
    }
}
/// The service tells every program about every note, so most of them belong to
/// others.
fn hear(message: &Message, desk: &Desk, shown: &Shown) {
    let header = message.header();
    let (Type::Signal, Some(name)) = (message.message_type(), header.member()) else {
        return;
    };
    let body = message.body();
    match name.as_str() {
        "ActionInvoked" => {
            let Ok((id, "default")) = body.deserialize::<(u32, &str)>() else {
                return;
            };
            let place = Place::new(message, id);
            let chat = lock(shown).chat(|own| own.is(&place));
            if let Some(chat) = chat {
                desk.click(chat)
            }
        }
        "NotificationClosed" => {
            if let Ok((id, _reason)) = body.deserialize::<(u32, u32)>() {
                let place = Place::new(message, id);
                let mut shown = lock(shown);
                // A note can take over the number of one that the user has just
                // closed. The news of that is older than the number.
                let chat = shown.chat(|own| own.is(&place) && own.since < place.since);
                if let Some(chat) = chat {
                    shown.take(chat);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
