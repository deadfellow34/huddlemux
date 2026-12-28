use super::*;
use crate::{
    app::Page,
    ssh::follow::tests::{Host, app, pulse, settle},
    worker::Command,
};
use huddlemux_core::agents::Status;

const LIVE: &str = "Çalışıyor";
const DONE: &str = "Tamamlandı";

fn rows(rows: &[(u64, &str)]) -> Value {
    let row = |(n, status): &(u64, &str)| json!({"number":n,"title":format!("{n}"),"status":status,"ms":10});
    rows.iter().map(row).collect()
}
/// One answer of the host to a poll.
fn poll(revision: u64, active: bool, text: &str, beside: &str, crew: &[(u64, &str)]) -> Value {
    let mut v = json!({
        "reply":{
            "v":1,"writable":true,"sessions":[],"messages":[],"older":"","notice":"",
            "revision":revision,"active":active,"delta":text,"offset":text.len()
        },
        "permits":[],"agents":rows(crew)
    });
    if !beside.is_empty() {
        v["beside"] = json!(beside)
    }
    v
}
fn asked(host: &Host) -> Vec<String> {
    host.asked().iter().map(|v| get(v, "op")).collect()
}
fn says(a: &mut App, text: &str) {
    let task = a.ssh_dispatch(Command::Send(text.to_owned().into()), None);
    settle(a, task)
}
/// The sub-agents in the answer of a document.
fn crew(a: &App, doc: usize) -> Vec<(u64, Status)> {
    let rows = &a.current().docs[doc].attempt.as_ref().unwrap().agents;
    rows.iter().map(|row| (row.number, row.status)).collect()
}
/// A chat whose answer is there while two sub-agents of it still work.
fn stage() -> (App, Host) {
    let (mut a, host) = app(true);
    a.tab().docs.clear();
    host.says(json!({"revision":1,"active":true}));
    host.says(poll(1, false, "Başladı", "works", &[(1, LIVE), (2, LIVE)]));
    says(&mut a, "İncele");
    assert_eq!(asked(&host), ["send", "poll"]);
    let t = a.current();
    assert!(!t.busy && t.ssh.as_ref().unwrap().beside == Beside::Works);
    (a, host)
}

#[test]
fn a_new_message_takes_the_agents_there_along() {
    let (mut a, host) = stage();
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(2, true, "Yan", "", &[(1, LIVE), (2, LIVE)]));
    says(&mut a, "Bir de bu");
    use Status::*;
    assert_eq!(crew(&a, 1), []);
    assert_eq!(crew(&a, 3), [(1, Running), (2, Running)]);
    asked(&host);
    // They are asked about after the answer as well, and the log is left alone meanwhile.
    host.says(poll(2, false, "ıt", "works", &[(1, DONE), (2, LIVE)]).clone());
    a.tab().ssh.as_mut().unwrap().offset = 0;
    pulse(&mut a);
    host.says(poll(2, false, "", "works", &[(1, DONE), (2, DONE)]));
    a.tab().ssh.as_mut().unwrap().offset = 0;
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll", "poll"]);
    assert_eq!(crew(&a, 3), [(1, Complete), (2, Complete)]);
    assert!(!a.current().rests());
}

#[test]
fn a_message_that_is_refused_leaves_the_agents_there_at_work() {
    let (mut a, host) = stage();
    let offset = a.current().ssh.as_ref().unwrap().offset;
    assert!(offset > 0);
    host.says(json!({"fails":"Oturum kullanımda."}));
    says(&mut a, "Bir de bu");
    use Status::*;
    assert_eq!(asked(&host), ["send"]);
    let t = a.current();
    assert_eq!((t.busy, &*t.error), (false, "Oturum kullanımda."));
    assert_eq!(crew(&a, 3), [(1, Running), (2, Running)]);
    // They are asked about as before, and nothing of the last answer comes again.
    host.says(poll(1, false, "", "works", &[(1, DONE), (2, LIVE)]));
    pulse(&mut a);
    let polls = host.asked();
    assert_eq!(polls.len(), 1);
    assert_eq!(
        (&polls[0]["op"], &polls[0]["offset"]),
        (&json!("poll"), &json!(offset))
    );
    assert_eq!(crew(&a, 3), [(1, Complete), (2, Running)]);
    assert_eq!(a.current().ssh.as_ref().unwrap().beside, Beside::Works);
}

#[test]
fn a_program_there_that_ends_them_is_not_believed_to_keep_them() {
    let (mut a, host) = stage();
    a.tab().ssh.as_mut().unwrap().hears = false;
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(2, true, "", "", &[]));
    says(&mut a, "Bir de bu");
    assert_eq!(crew(&a, 1), [(1, Status::Lost), (2, Status::Lost)]);
}

#[test]
fn what_the_assistant_there_says_by_itself_is_a_turn() {
    let (mut a, host) = stage();
    host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]));
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(
        2,
        true,
        "Biri ",
        "",
        &[(1, DONE), (2, LIVE), (3, LIVE)],
    ));
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll", "listen", "poll"]);
    let t = a.current();
    let own = t.docs.last().unwrap();
    assert!(t.busy && t.docs.len() == 3 && own.attempt.as_ref().unwrap().own);
    assert_eq!(own.raw, "Biri ");
    // Each stays with the answer that has begun it.
    use Status::*;
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Running)]);
    assert_eq!(crew(&a, 2), [(3, Running)]);

    // The connection is lost: nobody doubts that a message arrived, and all are lost.
    a.ssh.links.values().next().unwrap().pipe.close();
    pulse(&mut a);
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Lost)]);
    assert_eq!(crew(&a, 2), [(3, Lost)]);
    let s = a.current().ssh.as_ref().unwrap();
    assert!(!s.uncertain && s.beside == Beside::Nothing);
}

#[test]
fn a_turn_that_was_over_before_it_was_heard_leaves_no_trace() {
    let (mut a, host) = stage();
    let turn = a.current().turn;
    host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]));
    host.says(json!({"fails":"stale"}));
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll", "listen"]);
    let t = a.current();
    assert!(!t.busy && t.docs.len() == 2 && t.turn == turn && t.error.is_empty());
    use Status::*;
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Running)]);
    // The next answer of the host counts as before.
    host.says(poll(1, false, "", "", &[(1, DONE), (2, DONE)]));
    pulse(&mut a);
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Complete)]);
    assert!(a.current().ssh.as_ref().unwrap().beside == Beside::Nothing);
}

#[test]
fn an_open_card_or_a_message_comes_before_what_the_assistant_adds() {
    let (mut a, host) = stage();
    a.tab().loading = true;
    let s = a.tab().ssh.as_mut().unwrap();
    s.beside = Beside::Speaks;
    assert!(a.tab().listen_there().is_none());
    a.tab().loading = false;
    a.tab().ssh.as_mut().unwrap().polling = true;
    assert!(a.tab().listen_there().is_none());
    assert_eq!(a.current().docs.len(), 2);
    drop(host);
}

#[test]
fn one_agent_there_is_stopped_from_its_sheet() {
    let (mut a, host) = stage();
    a.page = Page::Chat;
    let turn = a.current().turn;
    let row = a.current().docs[1].attempt.as_ref().unwrap().agents[1].clone();
    assert!(a.current().may_stop(turn, &row));
    let id = a.current().id;
    let task = a.far_ends_agent(id, row.number);
    settle(&mut a, task);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["op"], &asked[0]["agent"]),
        (&json!("end-agent"), &json!(2))
    );
    // Neither with an older program nor when it is over.
    let s = a.tab().ssh.as_mut().unwrap();
    s.beside = Beside::Nothing;
    assert!(!a.current().may_stop(turn, &row));
    let s = a.tab().ssh.as_mut().unwrap();
    (s.beside, s.hears) = (Beside::Works, false);
    assert!(!a.current().may_stop(turn, &row));
}
