//! What somebody could try to get a yes that the user has not given.
use super::super::tests::{call, pair, room};
use super::*;
use crate::worker::{Handle, Request};
use huddlemux_core::{
    digest::{hex, sha256},
    stream::{Choice, Question},
};
use std::sync::mpsc::Receiver;

const APPROVES: Rights = Rights {
    write: false,
    cancel: false,
    decide: false,
    approve: true,
};
/// A window whose only chat is shared and waits for an answer.
struct Desk {
    hub: Hub,
    app: App,
    id: String,
    given: Receiver<(u64, u64, Answer)>,
}
fn command(line: &str) -> Ask {
    let detail = json!({"command":line,"cwd":"/srv/proje"}).to_string();
    Ask {
        session: Some("Aynı komut sorulmaz.".into()),
        ..Ask::new("Bash", &detail)
    }
}
impl Desk {
    fn new(ask: Ask) -> Self {
        let (hub, id, mut tab) = room(Connection::Claude);
        let (worker, given) = Handle::asking(8);
        (tab.busy, tab.turn, tab.worker) = (true, 7, Some(worker));
        tab.begin_attempt("Soru".into(), None);
        tab.turn = 7;
        tab.pending = vec![Request::of(12, 7, 6, ask, None)];
        let mut app = App::new().0;
        app.tabs = vec![tab];
        hub.sync(&app);
        Self {
            hub,
            app,
            id,
            given,
        }
    }
    fn page(&self, (token, _): &(String, String)) -> Value {
        let path = format!("sessions/{}", self.id);
        match call(&self.hub, &path, token, "", Value::Null) {
            Page::Json(body, None) => serde_json::from_str(&body).unwrap(),
            _ => panic!("no page"),
        }
    }
    /// What an honest page sends for the request that it shows.
    fn order(&self, page: &Value, op: &str, more: Value) -> (String, Value) {
        let permit = &page["permit"];
        let digest = hex(&sha256(permit["body"].as_str().unwrap().as_bytes()));
        let mut data = json!({"op":op,"rev":page["rev"],"turn":page["turn"],"digest":digest});
        for (key, value) in more.as_object().unwrap() {
            data[key] = value.clone();
        }
        let name = permit["id"].as_str().unwrap();
        (format!("sessions/{}/approvals/{name}", self.id), data)
    }
    fn send(&self, who: &(String, String), order: &(String, Value)) -> &'static str {
        match call(&self.hub, &order.0, &who.0, &who.1, order.1.clone()) {
            Page::Json(..) => "taken",
            Page::Conflict => "changed",
            _ => "refused",
        }
    }
    fn end(&self, who: &(String, String), op: &str) -> Value {
        match call(
            &self.hub,
            &format!("operations/{op}"),
            &who.0,
            "",
            Value::Null,
        ) {
            Page::Json(body, _) => serde_json::from_str::<Value>(&body).unwrap()["state"].clone(),
            _ => Value::Null,
        }
    }
    fn work(&mut self) {
        let _ = self.hub.consume(&mut self.app);
        self.hub.sync(&self.app)
    }
    fn answers(&self) -> Vec<Answer> {
        self.given.try_iter().map(|(_, _, answer)| answer).collect()
    }
}

#[test]
fn a_yes_reaches_the_assistant_once_and_is_told_in_the_chat_and_the_log() {
    let mut desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, APPROVES);
    let page = desk.page(&phone);
    let body: Value = serde_json::from_str(page["permit"]["body"].as_str().unwrap()).unwrap();
    assert!(body["detail"].as_str().unwrap().contains("npm test"));
    assert_eq!(body["chat"], "Gizli konu");
    let yes = desk.order(&page, "yes-000000000001", json!({"allow":true}));
    assert_eq!(desk.send(&phone, &yes), "taken");
    // The same order once more is the same order.
    assert_eq!(desk.send(&phone, &yes), "taken");
    assert_eq!(desk.hub.0.lock().unwrap().queue.len(), 1);
    desk.work();
    assert_eq!(desk.answers(), [Answer::Allow]);
    assert_eq!(desk.end(&phone, "yes-000000000001"), "accepted");
    let told = &desk.app.tabs[0].docs.last().unwrap().pieces;
    let told: Vec<_> = told.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(told, ["npm test\nTelefondan izin verildi · Tarayıcı"]);
    let log = desk.hub.0.lock().unwrap().told.pop_back().unwrap().words;
    assert!(
        log.contains("izin verildi") && log.contains("npm test"),
        "{log}"
    );
    // Played back later, under a new number and for whatever waits then.
    desk.app.tabs[0].pending = vec![Request::of(12, 7, 8, command("npm test"), None)];
    desk.hub.sync(&desk.app);
    let page = desk.page(&phone);
    let mut again = yes.clone();
    again.1["op"] = json!("yes-000000000002");
    assert_eq!(desk.send(&phone, &again), "changed");
    again.1["rev"] = page["rev"].clone();
    assert_eq!(desk.send(&phone, &again), "changed");
    desk.work();
    assert!(desk.answers().is_empty());
}

#[test]
fn nobody_else_can_use_what_was_shown_to_one_device() {
    let mut desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, APPROVES);
    let watcher = pair(&desk.hub, Rights::default());
    let reader = Rights {
        decide: true,
        ..Default::default()
    };
    let reader = pair(&desk.hub, reader);
    let other = pair(&desk.hub, APPROVES);
    let page = desk.page(&phone);
    let yes = desk.order(&page, "yes-000000000001", json!({"allow":true}));
    // Whoever may not answer does not even see it.
    assert_eq!(desk.page(&watcher)["permit"], Value::Null);
    assert_eq!(desk.page(&reader)["permit"]["body"], Value::Null);
    assert_eq!(desk.send(&watcher, &yes), "refused");
    assert_eq!(desk.send(&reader, &yes), "changed");
    assert_eq!(desk.send(&other, &yes), "changed");
    // A page of somebody else has no proof of this one, whatever cookie comes with it.
    for proof in ["", "pair", other.1.as_str()] {
        let forged = (phone.0.clone(), proof.to_owned());
        assert_eq!(desk.send(&forged, &yes), "refused");
    }
    let stranger = ("0".repeat(48), phone.1.clone());
    assert_eq!(desk.send(&stranger, &yes), "refused");
    desk.work();
    assert!(desk.answers().is_empty());
}

#[test]
fn an_answer_to_another_text_or_with_more_in_it_is_refused() {
    let mut desk = Desk::new(command("rm -rf build"));
    let phone = pair(&desk.hub, APPROVES);
    let page = desk.page(&phone);
    let order = |op: &str, more: Value| desk.order(&page, op, more);
    let mut lied = order("lie-000000000001", json!({"allow":true,"read":true}));
    lied.1["digest"] = json!(hex(&sha256(b"ls")));
    assert_eq!(desk.send(&phone, &lied), "changed");
    for (n, more) in [
        // It deletes and was not read to its end.
        json!({"allow":true}),
        json!({"allow":"yes","read":true}),
        json!({"answers":[["always"]],"read":true}),
        json!({"decision":"session","read":true}),
    ]
    .into_iter()
    .enumerate()
    {
        let op = format!("odd-00000000000{n}");
        assert_eq!(desk.send(&phone, &order(&op, more)), "refused");
    }
    // Nobody can make a yes last, also not beside a good one.
    let more = json!({"allow":true,"read":true,"session":true,"lasting":true});
    let sneaky = order("yes-000000000001", more);
    assert_eq!(desk.send(&phone, &sneaky), "taken");
    desk.work();
    assert_eq!(desk.answers(), [Answer::Allow]);
}

#[test]
fn an_order_dies_with_its_right_its_device_and_its_request() {
    type Between = fn(&mut Desk);
    let changes: [(&str, Between); 7] = [
        ("right", |d| {
            for device in d.hub.0.lock().unwrap().devices.values_mut() {
                device.rights.approve = false
            }
        }),
        ("device", |d| d.hub.0.lock().unwrap().devices.clear()),
        ("share", |d| d.hub.revoke()),
        ("answered at the computer", |d| {
            d.app.tabs[0].pending.clear();
        }),
        ("another request under the same number", |d| {
            d.app.tabs[0].pending[0].ask = command("rm -rf /")
        }),
        ("another turn", |d| d.app.tabs[0].turn = 8),
        ("too late", |d| {
            let mut s = d.hub.0.lock().unwrap();
            let permit = s.slots[0].permit.as_mut().unwrap();
            permit.offer.age(huddlemux_core::remote::permit::GOOD)
        }),
    ];
    for (name, change) in changes {
        let mut desk = Desk::new(command("npm test"));
        let phone = pair(&desk.hub, APPROVES);
        let page = desk.page(&phone);
        let yes = desk.order(&page, "yes-000000000001", json!({"allow":true}));
        assert_eq!(desk.send(&phone, &yes), "taken", "{name}");
        change(&mut desk);
        let _ = desk.hub.consume(&mut desk.app);
        assert!(desk.answers().is_empty(), "{name}");
        assert!(desk.hub.0.lock().unwrap().told.is_empty(), "{name}");
    }
}

#[test]
fn what_waits_for_long_gets_a_new_name_and_keeps_its_text() {
    let desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, APPROVES);
    let before = desk.page(&phone);
    let yes = desk.order(&before, "yes-000000000001", json!({"allow":true}));
    {
        let mut s = desk.hub.0.lock().unwrap();
        let permit = s.slots[0].permit.as_mut().unwrap();
        permit.offer.age(huddlemux_core::remote::permit::GOOD)
    }
    assert_eq!(desk.send(&phone, &yes), "changed");
    desk.hub.sync(&desk.app);
    let after = desk.page(&phone);
    assert_eq!(after["permit"]["body"], before["permit"]["body"]);
    assert_ne!(after["permit"]["id"], before["permit"]["id"]);
    let mut late = desk.order(&after, "yes-000000000002", json!({"allow":true}));
    late.0 = yes.0;
    assert_eq!(desk.send(&phone, &late), "changed");
    // It is not made anew all the time: a page would never come to rest.
    desk.hub.sync(&desk.app);
    assert_eq!(desk.page(&phone)["rev"], after["rev"]);
}

#[test]
fn questions_go_to_the_assistant_in_own_words_and_a_no_with_its_reason() {
    let question = Question {
        free: true,
        options: vec![Choice::new("SQLite", ""), Choice::new("Postgres", "")],
        ..Question::new("a", "Veritabanı", "Hangisi?")
    };
    let mut desk = Desk::new(Ask::with_questions("Soru", vec![question]));
    let phone = pair(&desk.hub, APPROVES);
    let page = desk.page(&phone);
    let own = json!({"answers":[["Dosyada kalsın"]]});
    let own = desk.order(&page, "own-000000000001", own);
    assert_eq!(desk.send(&phone, &own), "taken");
    desk.work();
    let row = vec![vec!["Dosyada kalsın".to_owned()]];
    assert_eq!(desk.answers(), [Answer::Choices(row)]);
    assert!(desk.app.tabs[0].followups.queue.rows().is_empty());

    let mut desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, APPROVES);
    let page = desk.page(&phone);
    let no = json!({"allow":false,"note":"Önce sor."});
    let no = desk.order(&page, "no-0000000000001", no);
    assert_eq!(desk.send(&phone, &no), "taken");
    desk.work();
    assert_eq!(desk.answers(), [Answer::DenyWith("Önce sor.".into())]);
    let told = &desk.app.tabs[0].docs.last().unwrap().pieces;
    assert!(
        told.iter()
            .any(|p| p.text.contains("Telefondan reddedildi"))
    );
}

#[test]
fn a_device_that_answers_stays_for_the_share_and_others_do_not() {
    let desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, APPROVES);
    let watcher = pair(&desk.hub, Rights::default());
    let mut s = desk.hub.0.lock().unwrap();
    for device in s.devices.values_mut() {
        device.last -= IDLE
    }
    s.expire();
    assert!(s.devices.contains_key(&phone.0) && !s.devices.contains_key(&watcher.0));
}

#[test]
fn a_device_that_listens_stays_only_while_it_listens() {
    use huddlemux_core::remote::Page;
    let desk = Desk::new(command("npm test"));
    let phone = pair(&desk.hub, Rights::default());
    let stream = super::super::tests::call(&desk.hub, "news/now", &phone.0, "", Value::Null);
    let Page::Events(mut news) = stream else {
        panic!()
    };
    let past = |by: Duration, listened: bool| {
        let mut s = desk.hub.0.lock().unwrap();
        let device = s.devices.get_mut(&phone.0).unwrap();
        device.last -= by;
        if listened {
            device.news = device.news.map(|at| at - by)
        }
    };
    past(IDLE, false);
    assert!(news().is_some(), "the page is open");
    // The page is gone. Nobody who finds the phone later gets in.
    past(IDLE, true);
    assert!(news().is_none());
    let mut s = desk.hub.0.lock().unwrap();
    s.expire();
    assert!(!s.devices.contains_key(&phone.0));
}
