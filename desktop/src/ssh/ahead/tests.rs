use super::*;
use crate::{app::Page, follow::Action, ssh::follow::tests::settle, story::Kind, worker::Command};
use iced::widget::text_editor::Content;
use std::sync::Mutex;

const REFUSED: &str = "Uzak sıra değişti. Yeniden bağlanıp mesajları denetle.";

/// The other computer, with the rules of its queue (`remote::bridge::queue`) and of a turn.
#[derive(Default)]
struct Host {
    rows: Vec<Value>,
    last: u64,
    version: u64,
    paused: bool,
    /// The ticket of the message that is reserved, and whether it goes into an answer.
    claimed: Option<(String, bool)>,
    accepted: Vec<(u64, String)>,
    revision: u64,
    runs: bool,
    words: String,
    entries: Vec<Value>,
    /// So many messages have gone into the answer, and the last one that was read.
    count: u64,
    read: Value,
    from: String,
    heard: Vec<Value>,
    /// It is as old as 0.23.6, and does not go on with a queue while its first message is unread.
    old: bool,
}
impl Host {
    fn code(&self) -> String {
        format!("{:024}", self.version)
    }
    fn state(&self, look: bool) -> Value {
        let active = self.claimed.is_some();
        let (ticket, steering) = self.claimed.clone().unwrap_or_default();
        let hides = usize::from(active && !look && !steering);
        let accepted: Vec<_> = self.accepted.iter().map(|(id, _)| *id).collect();
        let deliveries = self.accepted.iter();
        let deliveries: serde_json::Map<_, _> = deliveries
            .map(|(id, ticket)| (id.to_string(), json!(ticket)))
            .collect();
        json!({"version":self.code(),"serial":self.last,"paused":self.paused || active && look,
            "rows":self.rows[hides..],"claimed":ticket,"uncertain":0,"accepted":accepted,
            "accepted_deliveries":deliveries,"resume":active && !self.paused,
            "steering":steering})
    }
    fn place(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|row| row["id"] == id)
    }
    /// Another window changes the queue.
    fn elsewhere(&mut self, change: impl FnOnce(&mut Vec<Value>)) {
        change(&mut self.rows);
        self.version += 1
    }
    fn adds(&mut self, text: &str) {
        self.last += 1;
        let row = json!({"id":self.last,"turn":1,"text":text,"file_revision":0});
        self.elsewhere(|rows| rows.push(row))
    }
    /// The agent has read the message that is reserved.
    fn reads(&mut self) {
        let (ticket, steering) = self.claimed.take().expect("a message is reserved");
        let id = number(&self.rows.remove(0), "id");
        self.accepted.insert(0, (id, ticket.clone()));
        if steering {
            self.read = json!({"steering":"accepted","steer_delivery_id":ticket,
                "steer_at":self.words.len(),"steer_row":0,"queue_from":self.from,
                "queue_version":self.code()})
        }
    }
    fn change(&mut self, v: &Value) -> Result<Value, String> {
        let key = number(v, "entry");
        let (held, place) = (self.claimed.is_some(), self.place(key));
        let first = held && place == Some(0);
        let refused = match v["change"].as_str().unwrap() {
            "resume" => held && self.old,
            "up" => held && place == Some(1),
            "down" | "end" | "edit" | "remove" => first,
            _ => false,
        };
        if v["version"] != json!(self.code()) || refused {
            return Err(REFUSED.into());
        }
        match (v["change"].as_str().unwrap(), place) {
            ("add", _) => {
                self.last += 1;
                let row = json!({"id":self.last,"turn":v["turn"],"text":v["text"],
                    "file_revision":0});
                self.rows.push(row)
            }
            ("pause", _) => self.paused = true,
            ("resume", _) => self.paused = false,
            ("remove", Some(i)) => drop(self.rows.remove(i)),
            ("edit", Some(i)) => self.rows[i]["text"] = v["text"].clone(),
            ("up", Some(i)) if i > 0 => self.rows.swap(i - 1, i),
            _ => {}
        }
        self.version += 1;
        Ok(self.state(false))
    }
    fn claims(&mut self, v: &Value, steering: bool) -> Result<(), String> {
        let place = self.place(number(v, "entry"));
        let same = place.is_some_and(|i| self.rows[i]["text"] == v["text"]);
        if v["version"] != json!(self.code())
            || self.claimed.is_some()
            || !same
            || !steering && (self.paused || place != Some(0))
        {
            return Err(REFUSED.into());
        }
        let row = self.rows.remove(place.unwrap());
        self.rows.insert(0, row);
        self.from = self.code();
        self.version += 1;
        self.claimed = Some((get(v, "delivery_id"), steering));
        Ok(())
    }
    fn answer(&mut self, v: &Value) -> Result<Value, String> {
        let ticket =
            json!({"delivery_id":v["delivery_id"],"persistent":true,"delivery":"received"});
        let mut told = ticket;
        match v["op"].as_str().unwrap_or_default() {
            "queue" if v["change"] == "snapshot" => return Ok(self.state(true)),
            "queue" => return self.change(v),
            "send" => {
                if v["entry"].is_u64() {
                    self.claims(v, false)?;
                    told["queue"] = self.state(false)
                }
                self.revision += 1;
                (self.runs, self.count, self.read) = (true, 0, Value::Null);
                (self.words, self.entries) = Default::default();
                told["revision"] = json!(self.revision);
                told["active"] = json!(true)
            }
            op @ ("steer" | "queue-steer-v1") => {
                if !self.runs || v["serial"] != self.count {
                    return Err("Etkin tur yönlendirmeye açık değil.".into());
                }
                if op != "steer" {
                    self.claims(v, true)?;
                    told["queue_from"] = json!(self.from);
                    told["queue_version"] = json!(self.code())
                }
                self.count += 1;
                self.read = json!({"steering":""})
            }
            "poll" => {
                let from = number(v, "offset") as usize;
                told = json!({"reply":{"v":1,"revision":self.revision,"active":self.runs,
                    "delta":self.words[from..],"offset":self.words.len()},"session":"uzak",
                    "steering":"ready","steer_serial":self.count,"entries":self.entries});
                let read = self.read.as_object().into_iter().flatten();
                read.for_each(|(k, v)| told[k] = v.clone())
            }
            "receipt" => {
                let read = self.accepted.iter().any(|(_, t)| v["delivery_id"] == *t);
                told["delivery"] = json!(if read { "accepted" } else { "received" });
                told["state"] = json!(if self.runs { "running" } else { "done" })
            }
            "attach" => {
                told = json!({"key":9,"revision":self.revision,"session":"uzak",
                    "provider":"claude","active":true,"queue":self.state(true)})
            }
            "read" => {
                told = json!({"v":1,"writable":true,"sessions":[],"messages":[],"older":"",
                    "revision":self.revision,"active":false,"delta":"","offset":0,"notice":"",
                    "queue":self.state(true)})
            }
            _ => told = json!({}),
        }
        Ok(told)
    }
}

type There = Arc<Mutex<Host>>;
/// A chat over there whose queue holds these messages. Nothing runs yet.
fn chat(texts: &[&str]) -> (App, There) {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    a.page = Page::Chat;
    a.prefs.direct = true;
    let there = There::default();
    let host = there.clone();
    {
        let mut host = there.lock().unwrap();
        texts.iter().for_each(|text| host.adds(text))
    }
    connects(&mut a, move |v| {
        let mut host = host.lock().unwrap();
        host.heard.push(v.clone());
        host.answer(&v)
    });
    let t = a.tab();
    t.chat.id = Some("uzak".into());
    t.ssh.as_mut().unwrap().key = 7;
    let state = there.lock().unwrap().state(true);
    restore_queue(t, &state, false).unwrap();
    (a, there)
}
fn connects(a: &mut App, answer: impl FnMut(Value) -> Result<Value, String> + Send + 'static) {
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.pipe = Pipe::to(answer);
    let more = ["delivery-v1", "queue-claims-v1", "persistent-v1"];
    for name in more.into_iter().chain(["queue-steer-v1"]) {
        if !link.knows(name) {
            link.features.push(name.into())
        }
    }
}
/// The window asks how the answer stands.
fn looks(a: &mut App) {
    let s = a.tab().ssh.as_mut().unwrap();
    s.last_poll = None;
    let task = a.ssh_pulse();
    settle(a, task)
}
fn acts(a: &mut App, action: Action) {
    let task = a.queue_action(action);
    settle(a, task)
}
/// The first message of the queue begins a turn. Nobody has read it yet.
fn begun(texts: &[&str]) -> (App, There) {
    let (mut a, there) = chat(texts);
    let task = a.dequeue();
    settle(&mut a, task);
    looks(&mut a);
    assert!(a.current().busy && a.current().accepts_directions());
    assert!(!there.lock().unwrap().claimed.as_ref().unwrap().1);
    (a, there)
}
/// A turn that began with a message from the box.
fn running(texts: &[&str]) -> (App, There) {
    let (mut a, there) = chat(texts);
    let task = a.ssh_dispatch(Command::Send("Başla".to_owned().into()), None);
    settle(&mut a, task);
    there.lock().unwrap().words.push_str("Bakıyorum. ");
    looks(&mut a);
    assert!(a.current().accepts_directions());
    (a, there)
}
/// The messages that the host was to put into the answer, whether it took them or not.
fn steered(there: &There) -> Vec<String> {
    let host = there.lock().unwrap();
    let steers = host.heard.iter().filter(|v| v["op"] == "queue-steer-v1");
    steers.map(|v| get(v, "text")).collect()
}
fn waiting(a: &App) -> Vec<&str> {
    let rows = a.current().followups.queue.rows().iter();
    rows.map(|row| row.text.as_str()).collect()
}
/// What the user has said within the running answer, as the chat shows it.
fn said(a: &App) -> Vec<&str> {
    let pieces = a.current().docs.last().unwrap().pieces.iter();
    let words = pieces.filter(|piece| piece.kind == Kind::Word);
    words.map(|piece| piece.text.as_str()).collect()
}
fn silent(a: &App) {
    let t = a.current();
    assert_eq!((t.error.as_str(), t.notice.as_str()), ("", ""));
    assert!(!t.followups.queue.paused);
}
/// The moment in which it is tried again has come.
fn later(a: &mut App) {
    let s = a.tab().ssh.as_mut().unwrap();
    s.ahead.after = s.ahead.after.map(|_| Instant::now());
    looks(a)
}

#[test]
fn a_message_for_the_answer_waits_until_the_one_that_began_it_was_read() {
    for by_step in [false, true] {
        let (mut a, there) = begun(&["İlk", "İkinci", "Üçüncü"]);
        acts(&mut a, Action::Into(2));
        looks(&mut a);
        // The host is not even asked. It would have to refuse it.
        assert_eq!(steered(&there), [""; 0]);
        assert!(a.current().followups.wants_steer(2));
        silent(&a);
        {
            let mut host = there.lock().unwrap();
            host.reads();
            match by_step {
                true => host
                    .entries
                    .push(json!({"n":0,"after":0,"step":{"id":"a","kind":"Bash"}})),
                false => host.words.push_str("Bakıyorum."),
            }
        }
        looks(&mut a);
        assert_eq!(steered(&there), ["İkinci"], "by a step: {by_step}");
        assert!(a.current().followups.goes(2));
        there.lock().unwrap().reads();
        looks(&mut a);
        assert_eq!((said(&a), waiting(&a)), (vec!["İkinci"], vec!["Üçüncü"]));
        silent(&a);
    }
}

#[test]
fn a_message_that_waits_for_the_answer_can_be_left_in_the_queue_again() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    acts(&mut a, Action::Into(2));
    acts(&mut a, Action::Keep(2));
    there.lock().unwrap().reads();
    there.lock().unwrap().words.push_str("Bakıyorum.");
    looks(&mut a);
    assert_eq!(steered(&there), [""; 0]);
    assert_eq!(waiting(&a), ["İkinci"]);
    silent(&a);
}

/// The host still has the first message reserved, and the window believes that it was read.
#[test]
fn a_refusal_for_the_message_before_it_is_no_error_and_the_message_goes_by_itself() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    a.tab().ssh.as_mut().unwrap().delivery.accepted_claim();
    acts(&mut a, Action::Into(2));
    assert_eq!(steered(&there), ["İkinci"]);
    assert!(a.current().followups.wants_steer(2));
    assert!(a.current().followups.direction.is_none());
    silent(&a);
    // Not with every look at the answer.
    looks(&mut a);
    looks(&mut a);
    assert_eq!(steered(&there).len(), 1);
    later(&mut a);
    assert_eq!(steered(&there).len(), 2);
    there.lock().unwrap().reads();
    later(&mut a);
    assert_eq!(steered(&there).len(), 3);
    assert!(a.current().followups.goes(2));
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!(said(&a), ["İkinci"]);
    silent(&a);
}

#[test]
fn a_message_goes_into_the_answer_after_another_window_has_changed_the_queue() {
    let (mut a, there) = running(&["Bir", "İki"]);
    there.lock().unwrap().adds("Başka pencereden");
    acts(&mut a, Action::Into(2));
    assert_eq!(steered(&there), ["İki", "İki"]);
    assert!(a.current().followups.goes(2));
    assert_eq!(waiting(&a), ["Bir", "İki", "Başka pencereden"]);
    silent(&a);
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!(said(&a), ["İki"]);
    // The next change is about the queue as it stands now.
    acts(&mut a, Action::Remove(1));
    assert_eq!(waiting(&a), ["Başka pencereden"]);
    silent(&a);
}

#[test]
fn a_message_that_was_read_meanwhile_is_shown_in_the_answer_and_not_sent_again() {
    let (mut a, there) = running(&["Bir", "İki"]);
    let host = there.clone();
    connects(&mut a, move |v| {
        let mut host = host.lock().unwrap();
        host.heard.push(v.clone());
        let reply = host.answer(&v)?;
        if v["op"] == "queue-steer-v1" {
            // Our exact ticket was accepted, but only the snapshot tells us so.
            host.reads();
            host.read = Value::Null;
            return Err(REFUSED.into());
        }
        Ok(reply)
    });
    acts(&mut a, Action::Into(1));
    assert_eq!((said(&a), waiting(&a)), (vec!["Bir"], vec!["İki"]));
    assert!(a.current().followups.direction.is_none());
    silent(&a);
    looks(&mut a);
    assert_eq!(steered(&there).len(), 1);
}

#[test]
fn somebody_elses_receipt_cannot_put_our_old_text_in_the_answer() {
    for ticket in ["b".repeat(32), String::new()] {
        let (mut a, there) = running(&["Bir", "İki"]);
        {
            let mut host = there.lock().unwrap();
            host.elsewhere(|rows| rows[0]["text"] = json!("Başka"));
            host.claimed = Some((ticket, true));
            host.reads();
            (host.read, host.count) = (Value::Null, 1);
        }
        a.tab().ssh.as_mut().unwrap().steer_serial = 1;
        acts(&mut a, Action::Into(1));
        assert!(said(&a).is_empty());
        assert_eq!(waiting(&a), ["İki"]);
        assert!(a.current().followups.queue.paused);
        assert_eq!(a.current().error, CHANGED);
    }
}

#[test]
fn retrying_an_add_does_not_lend_an_old_attachment_to_a_replaced_row() {
    for text in ["Bir", "Değişti"] {
        let (mut a, there) = running(&["Bir"]);
        let old = crate::pictures::kept(vec!["old.png".into()]);
        {
            let mut host = there.lock().unwrap();
            host.rows[0]["expected_files"] = json!(1);
            host.rows[0]["file_revision"] = json!(41);
            restore_queue(a.tab(), &host.state(false), false).unwrap();
            a.tab().followups.insert_pictures(1, old.clone());
            host.elsewhere(|rows| {
                rows[0]["file_revision"] = json!(42);
                rows[0]["text"] = json!(text)
            });
        }
        a.tab().draft = Content::with_text("Yeni");
        acts(&mut a, Action::Add);
        let t = a.current();
        let f = &t.followups;
        assert_eq!(waiting(&a), [text, "Yeni"]);
        assert_eq!(f.queue.rows()[0].file_revision, 42);
        assert!(f.missing_files(&f.queue.rows()[0]));
        assert!(f.queue.paused && !f.ready);
        assert_eq!(t.pictures, old);
        assert_eq!(t.draft.text(), "Bir");
    }
}

#[test]
fn retrying_an_add_never_releases_a_replaced_text_row() {
    let (mut a, there) = running(&["Bir", "İki"]);
    there
        .lock()
        .unwrap()
        .elsewhere(|rows| rows[0]["text"] = json!("Başka iş"));
    a.tab().draft = Content::with_text("Yeni");
    acts(&mut a, Action::Add);
    ends(&mut a, &there);
    assert_eq!(sent(&there), ["Başla"]);
    assert_eq!(waiting(&a), ["Başka iş", "İki", "Yeni"]);
    assert!(a.current().followups.queue.paused && !a.current().followups.ready);
    assert_eq!(a.current().error, CHANGED);
}

#[test]
fn retrying_an_add_never_releases_a_different_head() {
    for removed in [false, true] {
        let (mut a, there) = running(&["Bir", "İki"]);
        {
            let mut host = there.lock().unwrap();
            if removed {
                host.elsewhere(|rows| rows.clear());
                host.adds("Başka iş");
            } else {
                host.elsewhere(|rows| rows.swap(0, 1));
            }
        }
        a.tab().draft = Content::with_text("Yeni");
        acts(&mut a, Action::Add);
        ends(&mut a, &there);
        assert_eq!(sent(&there), ["Başla"]);
        assert_eq!(waiting(&a).last(), Some(&"Yeni"));
        assert!(a.current().followups.queue.paused && !a.current().followups.ready);
        assert_eq!(a.current().error, CHANGED);
    }
}

#[test]
fn stale_queue_save_does_not_promote_the_edited_row_into_an_automatic_send() {
    for moved in [false, true] {
        let (mut a, there) = running(&["Bir", "İki"]);
        acts(&mut a, Action::Edit(2));
        a.tab().followups.editing = Some((2, Content::with_text("Düzenlenen")));
        if moved {
            there.lock().unwrap().elsewhere(|rows| rows.swap(0, 1));
        } else {
            there.lock().unwrap().adds("Üç");
        }
        acts(&mut a, Action::Save);
        ends(&mut a, &there);
        if moved {
            assert_eq!(sent(&there), ["Başla"]);
            assert_eq!(waiting(&a), ["Düzenlenen", "Bir"]);
            assert!(a.current().followups.queue.paused && !a.current().followups.ready);
            assert_eq!(a.current().error, CHANGED);
        } else {
            assert_eq!(sent(&there), ["Başla", "Bir"]);
            assert_eq!(waiting(&a), ["Düzenlenen", "Üç"]);
        }
    }
}

#[test]
fn stale_queue_move_cannot_apply_the_same_step_twice() {
    let (mut a, there) = running(&["Bir", "İki", "Üç"]);
    there.lock().unwrap().elsewhere(|rows| rows.swap(1, 2));
    acts(&mut a, Action::Earlier(3));
    ends(&mut a, &there);
    assert_eq!(sent(&there), ["Başla"]);
    assert_eq!(waiting(&a), ["Bir", "Üç", "İki"]);
    assert!(a.current().followups.queue.paused && !a.current().followups.ready);
    assert_eq!(a.current().error, CHANGED);
    let host = there.lock().unwrap();
    assert_eq!(host.heard.iter().filter(|v| v["change"] == "up").count(), 1);
}

#[test]
fn an_edit_over_there_cannot_take_over_a_waiting_request_to_steer() {
    for removed in [false, true] {
        let (mut a, there) = running(&["Bir", "İki"]);
        acts(&mut a, Action::Into(1));
        acts(&mut a, Action::Into(2));
        assert!(a.current().followups.wants_steer(2));
        there.lock().unwrap().elsewhere(|rows| match removed {
            true => drop(rows.remove(1)),
            false => rows[1]["text"] = json!("Değişti"),
        });
        a.tab().draft = Content::with_text("Üç");
        acts(&mut a, Action::Add);
        let t = a.current();
        assert!(t.followups.goes(1) && !t.followups.wants_steer(2));
        assert!(t.followups.queue.paused && !t.followups.ready);
        assert_eq!(t.error, CHANGED);
        assert!(t.draft.text().trim().is_empty());
        there.lock().unwrap().reads();
        looks(&mut a);
        looks(&mut a);
        assert_eq!(steered(&there), ["Bir"]);
        assert_eq!(said(&a), ["Bir"]);
        let left = if removed {
            vec!["Üç"]
        } else {
            vec!["Değişti", "Üç"]
        };
        assert_eq!(waiting(&a), left);
        assert!(a.current().followups.queue.paused);
    }
}

#[test]
fn a_message_that_another_window_has_changed_is_not_sent_and_the_user_is_told() {
    for removed in [false, true] {
        let (mut a, there) = running(&["Bir", "İki"]);
        there.lock().unwrap().elsewhere(|rows| match removed {
            true => drop(rows.remove(0)),
            false => rows[0]["text"] = json!("Bambaşka"),
        });
        let steer = a.queue_action(Action::Into(1));
        acts(&mut a, Action::Into(2));
        settle(&mut a, steer);
        looks(&mut a);
        assert_eq!(steered(&there), ["Bir"]);
        let t = a.current();
        assert_eq!(t.error, CHANGED);
        assert!(t.followups.queue.paused && !t.followups.directs());
        let there = if removed {
            vec!["İki"]
        } else {
            vec!["Bambaşka", "İki"]
        };
        assert_eq!(waiting(&a), there);
        assert!(!t.ssh.as_ref().unwrap().queue_changes.is_empty());
    }
}

#[test]
fn a_host_that_goes_on_refusing_is_not_asked_for_ever() {
    let (mut a, there) = running(&["Bir"]);
    let host = there.clone();
    connects(&mut a, move |v| {
        let mut host = host.lock().unwrap();
        host.heard.push(v.clone());
        match v["op"] == "queue-steer-v1" {
            true => Err(REFUSED.into()),
            false => host.answer(&v),
        }
    });
    acts(&mut a, Action::Into(1));
    (0..5).for_each(|_| later(&mut a));
    assert_eq!(steered(&there).len(), usize::from(TRIES));
    let t = a.current();
    assert!(t.error == CHANGED && t.followups.queue.paused);
    assert_eq!(waiting(&a), ["Bir"]);
}

#[test]
fn a_change_that_still_means_the_same_is_made_in_the_queue_as_it_stands() {
    let adds = |a: &mut App| a.tab().draft = Content::with_text("Yeni");
    type Case = (fn(u64) -> Action, u64, &'static [&'static str]);
    let cases: [Case; 5] = [
        (|_| Action::Add, 0, &["Bir", "İki", "Üç", "Başka", "Yeni"]),
        (Action::Remove, 2, &["Bir", "Üç", "Başka"]),
        (Action::Earlier, 3, &["Bir", "Üç", "İki", "Başka"]),
        // Another window has taken it out already.
        (Action::Remove, 9, &["Bir", "İki", "Üç", "Başka"]),
        (|_| Action::Toggle, 0, &["Bir", "İki", "Üç", "Başka"]),
    ];
    for (action, id, left) in cases {
        let (mut a, there) = running(&["Bir", "İki", "Üç"]);
        if id == 9 {
            a.tab().followups.queue.add("Silinmiş".into(), 1).unwrap();
            let last = a.current().followups.queue.rows().last().unwrap().id;
            there.lock().unwrap().last = 90;
            there.lock().unwrap().adds("Başka");
            acts(&mut a, action(last));
        } else {
            there.lock().unwrap().adds("Başka");
            adds(&mut a);
            acts(&mut a, action(id));
        }
        assert_eq!(waiting(&a), left);
        let t = a.current();
        assert_eq!((t.error.as_str(), t.notice.as_str()), ("", ""));
        let paused = matches!(action(id), Action::Toggle);
        assert_eq!(
            (t.followups.queue.paused, there.lock().unwrap().paused),
            (paused, paused)
        );
        assert!(t.followups.pending.is_none());
    }
}

#[test]
fn a_message_can_be_added_while_another_one_is_on_its_way() {
    let (mut a, there) = running(&["Bir"]);
    // Both leave before the first answer comes back, as over a slow connection.
    let steer = a.queue_action(Action::Into(1));
    a.tab().draft = Content::with_text("Sonra bu");
    let add = a.queue_action(Action::Add);
    settle(&mut a, steer);
    settle(&mut a, add);
    assert_eq!(waiting(&a), ["Bir", "Sonra bu"]);
    assert!(a.current().followups.goes(1));
    assert_eq!(a.current().draft.text().trim(), "");
    silent(&a);
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!((said(&a), waiting(&a)), (vec!["Bir"], vec!["Sonra bu"]));
    silent(&a);
}

#[test]
fn a_queue_that_was_paused_only_here_goes_on_while_its_first_message_is_being_read() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    a.tab().followups.queue.pause();
    acts(&mut a, Action::Toggle);
    assert_eq!(waiting(&a), ["İkinci"]);
    silent(&a);
    assert!(there.lock().unwrap().claimed.is_some());
}

#[test]
fn resuming_a_stale_ssh_queue_never_sends_an_unseen_replacement() {
    let resume = |a: &mut App| {
        acts(a, Action::Toggle);
        if a.current().followups.ready && !a.current().busy {
            let task = a.dequeue();
            settle(a, task);
        }
    };
    for changed in [None, Some(0usize), Some(1)] {
        let (mut a, there) = chat(&["Bir", "İki"]);
        acts(&mut a, Action::Toggle);
        assert!(a.current().followups.queue.paused && there.lock().unwrap().paused);
        there.lock().unwrap().elsewhere(|rows| {
            if let Some(i) = changed {
                rows[i]["text"] = json!("Başka bir işlem");
            }
        });
        resume(&mut a);
        if let Some(i) = changed {
            assert_eq!(sent(&there), Vec::<String>::new());
            assert!(there.lock().unwrap().paused);
            let mut expected = ["Bir", "İki"];
            expected[i] = "Başka bir işlem";
            assert_eq!(waiting(&a), expected);
            assert!(a.current().followups.queue.paused && !a.current().followups.ready);
            assert_eq!(a.current().error, CHANGED);
            // The refreshed queue can still be released by a new click.
            resume(&mut a);
            assert_eq!(sent(&there), [expected[0]]);
        } else {
            assert_eq!(sent(&there), ["Bir"]);
        }
    }
}

#[test]
fn a_queue_goes_on_while_its_first_message_is_being_read() {
    for old in [false, true] {
        let (mut a, there) = begun(&["İlk", "İkinci"]);
        there.lock().unwrap().old = old;
        acts(&mut a, Action::Toggle);
        assert!(there.lock().unwrap().paused && a.current().followups.queue.paused);
        acts(&mut a, Action::Toggle);
        let t = a.current();
        assert_eq!(t.followups.queue.paused, old);
        // Nobody has changed anything, so nothing of the kind is said.
        assert_eq!(t.error, if old { UNREAD } else { "" });
        assert_eq!(there.lock().unwrap().paused, old);
        // It was no change of the message that is being read.
        there.lock().unwrap().reads();
        looks(&mut a);
        acts(&mut a, Action::Toggle);
        assert_eq!(a.current().followups.queue.paused, !old);
    }
}

/// The answer is over, and what waits may go.
fn ends(a: &mut App, there: &There) {
    {
        let mut host = there.lock().unwrap();
        host.words.push_str("Tamam.");
        host.runs = false
    }
    (0..3).for_each(|_| looks(a));
    if a.current().followups.ready && !a.current().busy {
        let task = a.dequeue();
        settle(a, task)
    }
}
/// The messages that began a turn.
fn sent(there: &There) -> Vec<String> {
    let host = there.lock().unwrap();
    let sends = host.heard.iter().filter(|v| v["op"] == "send");
    sends.map(|v| get(v, "text")).collect()
}

#[test]
fn a_message_that_found_no_way_into_the_answer_goes_after_it() {
    // The answer ends with the next look, or while the window waits to try it once more.
    for (looked, refused) in [(false, false), (true, false), (false, true)] {
        let (mut a, there) = begun(&["İlk", "İkinci", "Üçüncü"]);
        if refused {
            a.tab().ssh.as_mut().unwrap().delivery.accepted_claim();
        }
        acts(&mut a, Action::Into(2));
        if looked {
            looks(&mut a)
        }
        assert_eq!(steered(&there).len(), usize::from(refused));
        assert!(a.current().followups.wants_steer(2));
        there.lock().unwrap().reads();
        ends(&mut a, &there);
        assert_eq!(sent(&there), ["İlk", "İkinci"]);
        assert_eq!(waiting(&a), ["Üçüncü"]);
        silent(&a);
    }
}

/// It was meant for an answer that did not come to its end.
#[test]
fn a_message_for_an_answer_that_was_stopped_waits_for_the_user() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    acts(&mut a, Action::Into(2));
    a.tab().cancelled = true;
    there.lock().unwrap().reads();
    ends(&mut a, &there);
    assert_eq!(sent(&there), ["İlk"]);
    assert!(a.current().followups.queue.paused);
    assert_eq!(waiting(&a), ["İkinci"]);
}

/// The connection breaks while the answer runs, and the window goes on with it.
fn comes_back(a: &mut App) {
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    for _ in 0..9 {
        let t = a.current();
        let s = t.ssh.as_ref().unwrap();
        let lost = Err("Bağlantı koptu.".into());
        let _ = a.ssh_reply(
            0,
            &space,
            t.id,
            t.turn,
            Op::Poll,
            lost.map(|v| (s.seq + 1, v)),
        );
    }
    assert!(!a.current().busy);
    let row = json!({"key":9,"session":"uzak","provider":"claude"});
    assert!(moved::rejoin(a.tab(), &space, &[row]));
    let t = a.tab();
    let s = t.ssh.as_mut().unwrap();
    s.reattach = true;
    let ticket = s.delivery.live_ticket().unwrap().to_owned();
    let ask = s.delivery.attaches(&ticket);
    let id = t.id;
    let task = a.ssh_request(id, Op::Reattach, ask);
    settle(a, task);
    assert!(a.current().busy, "{}", a.current().error);
}

#[test]
fn a_message_on_its_way_stays_so_when_the_connection_comes_back() {
    let (mut a, there) = running(&["Bir", "İki"]);
    acts(&mut a, Action::Into(1));
    comes_back(&mut a);
    looks(&mut a);
    let f = &a.current().followups;
    assert!(f.goes(1) && !f.goes(2));
    // The second one waits for it, and nothing is sent twice.
    acts(&mut a, Action::Into(2));
    assert!(a.current().followups.wants_steer(2));
    assert_eq!(steered(&there), ["Bir"]);
    there.lock().unwrap().reads();
    looks(&mut a);
    looks(&mut a);
    assert_eq!(said(&a), ["Bir"]);
    assert_eq!(steered(&there), ["Bir", "İki"]);
    assert_eq!(a.current().error, "");
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!((said(&a), waiting(&a)), (vec!["Bir", "İki"], vec![]));
}

/// The host counts more messages than this window after a break, but only the one that was
/// found on its way has to be looked for by its ticket.
#[test]
fn the_next_message_after_a_break_is_followed_like_any_other() {
    let (mut a, there) = running(&["Bir", "İki"]);
    acts(&mut a, Action::Into(1));
    comes_back(&mut a);
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!(said(&a), ["Bir"]);
    // A look that began before is answered first, and the host refuses the message once.
    there.lock().unwrap().adds("Başka pencereden");
    let s = a.tab().ssh.as_mut().unwrap();
    s.last_poll = None;
    let look = a.ssh_pulse();
    let steer = a.queue_action(Action::Into(2));
    settle(&mut a, look);
    settle(&mut a, steer);
    assert_eq!(steered(&there), ["Bir", "İki", "İki"]);
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!(said(&a), ["Bir", "İki"]);
    assert_eq!(waiting(&a), ["Başka pencereden"]);
    silent(&a);
}

#[test]
fn a_queue_goes_on_after_a_break_as_before() {
    for paused in [false, true] {
        let (mut a, there) = begun(&["İlk", "İkinci"]);
        if paused {
            acts(&mut a, Action::Toggle)
        }
        comes_back(&mut a);
        // The first one is reserved, which looks like a pause from outside.
        assert_eq!(a.current().followups.queue.paused, paused);
        assert_eq!(
            (a.current().error.as_str(), a.current().watched_first()),
            ("", Some(1))
        );
        there.lock().unwrap().reads();
        ends(&mut a, &there);
        let went = if paused {
            vec!["İlk"]
        } else {
            vec!["İlk", "İkinci"]
        };
        assert_eq!(sent(&there), went);
        assert_eq!(a.current().error, "");
    }
}

#[test]
fn reconnecting_never_sends_a_queue_edited_by_another_window() {
    let (mut a, there) = running(&["Bir", "İki"]);
    there
        .lock()
        .unwrap()
        .elsewhere(|rows| rows[0]["text"] = json!("Başka iş"));
    comes_back(&mut a);
    ends(&mut a, &there);
    assert_eq!(sent(&there), ["Başla"]);
    assert_eq!(waiting(&a), ["Başka iş", "İki"]);
    assert!(a.current().followups.queue.paused && !a.current().followups.ready);
}

#[test]
fn reconnecting_after_an_unconfirmed_pause_or_removal_never_sends_the_head() {
    for action in [Action::Toggle, Action::Remove(1)] {
        let (mut a, there) = running(&["Bir", "İki"]);
        // The connection drops before the host receives this request.
        drop(a.queue_action(action));
        assert!(a.current().followups.pending.is_some());
        comes_back(&mut a);
        ends(&mut a, &there);
        assert_eq!(sent(&there), ["Başla"]);
        assert_eq!(waiting(&a), ["Bir", "İki"]);
        assert!(a.current().followups.queue.paused && !a.current().followups.ready);
    }
}

/// Enter sends into the answer, and the message that began it is still the first of the queue.
#[test]
fn words_from_the_box_wait_in_the_queue_until_the_first_message_was_read_after_a_break() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    comes_back(&mut a);
    let thought = json!({"n":0,"after":0,"thought":"Önce şuna bakayım."});
    there.lock().unwrap().entries.push(thought);
    looks(&mut a);
    assert_eq!(a.current().watched_first(), Some(1));
    a.tab().draft = Content::with_text("Bir de bu");
    acts(&mut a, Action::Steer);
    let t = a.current();
    assert_eq!((t.error.as_str(), t.draft.text().trim()), ("", ""));
    assert!(t.followups.wants_steer(3));
    {
        let mut host = there.lock().unwrap();
        host.reads();
        host.words.push_str("Bakıyorum.")
    }
    (0..3).for_each(|_| looks(&mut a));
    assert_eq!(steered(&there), ["Bir de bu"]);
    there.lock().unwrap().reads();
    looks(&mut a);
    assert_eq!((said(&a), waiting(&a)), (vec!["Bir de bu"], vec!["İkinci"]));
    silent(&a);
}

#[test]
fn a_message_can_be_written_while_the_first_one_is_still_unread_after_a_break() {
    let (mut a, there) = begun(&["İlk", "İkinci"]);
    comes_back(&mut a);
    looks(&mut a);
    // The chat shows the first one, and the queue only what waits behind it.
    assert_eq!(a.current().watched_first(), Some(1));
    a.tab().draft = Content::with_text("Bir de bu");
    acts(&mut a, Action::Add);
    let t = a.current();
    assert_eq!((t.error.as_str(), t.draft.text().trim()), ("", ""));
    // It thinks. A host as old as 0.23.6 does not take that for a sign.
    let thought = json!({"n":0,"after":0,"thought":"Önce şuna bakayım."});
    there.lock().unwrap().entries.push(thought);
    looks(&mut a);
    acts(&mut a, Action::Into(2));
    assert!(a.current().followups.wants_steer(2));
    assert_eq!(a.current().error, "");
    assert_eq!(waiting(&a), ["İlk", "İkinci", "Bir de bu"]);
    {
        let mut host = there.lock().unwrap();
        host.reads();
        host.words.push_str("Bakıyorum.")
    }
    (0..3).for_each(|_| looks(&mut a));
    assert_eq!(a.current().watched_first(), None);
    assert_eq!(steered(&there), ["İkinci"]);
    assert_eq!(waiting(&a), ["İkinci", "Bir de bu"]);
    assert_eq!(a.current().error, "");
}

#[test]
fn the_next_turn_begins_after_another_window_has_changed_the_queue() {
    let (mut a, there) = chat(&["Bir", "İki"]);
    there.lock().unwrap().adds("Başka");
    let task = a.dequeue();
    settle(&mut a, task);
    let sends: Vec<Value> = {
        let host = there.lock().unwrap();
        let sends = host.heard.iter().filter(|v| v["op"] == "send");
        sends.cloned().collect()
    };
    assert_eq!(sends.len(), 2);
    // The ticket of the refused one is used up.
    assert_ne!(sends[0]["delivery_id"], sends[1]["delivery_id"]);
    let t = a.current();
    assert!(t.busy && t.docs.iter().filter(|d| d.user).count() == 1);
    assert_eq!(waiting(&a), ["İki", "Başka"]);
    silent(&a);
    there.lock().unwrap().reads();
    there.lock().unwrap().words.push_str("Tamam.");
    looks(&mut a);
    assert!(!a.current().first_unread());
    // One that was changed does not begin a turn by itself.
    let (mut a, there) = chat(&["Bir", "İki"]);
    there
        .lock()
        .unwrap()
        .elsewhere(|rows| rows[0]["text"] = json!("Bambaşka"));
    let task = a.dequeue();
    settle(&mut a, task);
    assert_eq!(sent(&there).len(), 1);
    let t = a.current();
    assert!(!t.busy && t.followups.queue.paused);
    assert_eq!(t.error, CHANGED);
}

#[test]
fn a_look_that_fails_leaves_the_words_of_the_host() {
    let (mut a, there) = running(&["Bir"]);
    let host = there.clone();
    connects(&mut a, move |v| {
        let mut host = host.lock().unwrap();
        match v["op"].as_str().unwrap_or_default() {
            "queue-steer-v1" => Err(REFUSED.into()),
            "queue" => Err("Yanıt yok.".into()),
            _ => host.answer(&v),
        }
    });
    acts(&mut a, Action::Into(1));
    let t = a.current();
    assert_eq!(t.error, REFUSED);
    assert!(t.followups.queue.paused && t.followups.direction.is_none());
}
