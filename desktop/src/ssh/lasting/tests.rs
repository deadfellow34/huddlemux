use super::*;
use crate::{
    app::App,
    platform::Prefs,
    ssh::follow::tests::{app, pulse, told},
    worker::Command,
};

const RUN: &str = "0123456789abcdef0123456789abcdef";

fn able(a: &mut App) {
    let link = a.ssh.links.values_mut().next().unwrap();
    link.write = true;
    link.features = [RUNS, "delivery-v1"].map(String::from).to_vec();
}
type Heard = Arc<std::sync::Mutex<Vec<Value>>>;
/// A chat whose answer runs over there. This window has just been opened again, and that
/// computer answers each question with what `says` has for it.
fn opened(says: impl Fn(&str) -> Value + Send + 'static) -> (App, Heard) {
    let (mut a, host) = app(true);
    able(&mut a);
    host.says(told("runs", &[(true, "Yeni"), (false, "Bakıyorum.")]));
    pulse(&mut a);
    assert!(a.current().runs_there() && !a.current().busy);
    let heard = a.far_says(move |v| {
        let op = get(v, "op");
        match says(&op) {
            Value::Null if op == "follow" => Ok(json!({"pending":true})),
            Value::Null => Err("Bu istek eskidi.".into()),
            told => Ok(told),
        }
    });
    (a, heard)
}
fn run(more: Value) -> Value {
    let mut row = json!({"delivery_id":RUN,"persistent":true,"provider":"claude",
        "session":"terminal","state":"running","delivery":"accepted","revision":3});
    for (name, value) in more.as_object().into_iter().flatten() {
        row[name] = value.clone()
    }
    json!({"runs":[row]})
}
fn ops(heard: &Heard) -> Vec<String> {
    let heard = std::mem::take(&mut *heard.lock().unwrap());
    heard.iter().map(|v| get(v, "op")).collect()
}

#[test]
fn both_are_on_until_the_user_turns_them_off() {
    let mut prefs = Prefs::parse(b"{}");
    assert!(prefs.far.lasting && prefs.far.awake);
    let far = Far {
        lasting: false,
        awake: true,
    };
    prefs.put(Set::Far(far));
    assert_eq!(Prefs::parse(prefs.encode().as_bytes()).far, far);
}
#[test]
fn a_message_says_whether_its_answer_goes_on_alone_and_keeps_that_computer_awake() {
    let sent = |a: &mut App| {
        let heard = a.far_hears();
        let task = a.ssh_dispatch(Command::Send("Başla".into()), None);
        crate::testing::run(a, task, |_| false);
        let heard = heard.lock().unwrap();
        let one = heard.iter().find(|v| v["op"] == "send").unwrap();
        (one["persistent"].clone(), one["awake"].clone())
    };
    let (mut a, _) = app(true);
    able(&mut a);
    assert_eq!(sent(&mut a), (json!(true), json!(true)));
    let (mut a, _) = app(true);
    able(&mut a);
    let _ = a.update(
        Set::Far(Far {
            lasting: false,
            awake: false,
        })
        .into(),
    );
    assert_eq!(sent(&mut a), (json!(false), json!(false)));
    // A host that cannot do it is not asked for it.
    let (mut a, _) = app(true);
    able(&mut a);
    a.ssh.links.values_mut().next().unwrap().features.remove(0);
    assert_eq!(sent(&mut a).0, json!(false));
}
#[test]
fn an_answer_that_ran_on_without_the_window_is_taken_up_again() {
    let (mut a, heard) = opened(|op| match op {
        "runs" => run(json!({})),
        "attach" => json!({"key":9,"revision":3,"session":"terminal","provider":"claude",
            "active":true}),
        // It is told from its beginning, with the permission that nobody could answer.
        "poll" => json!({"reply":{"v":1,"revision":3,"active":true,"offset":20,
            "delta":"Baştan anlatıldı."},"session":"terminal",
            "permits":[{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]}),
        _ => Value::Null,
    });
    pulse(&mut a);
    let t = a.current();
    assert_eq!(t.error, "");
    assert!(t.busy && !t.runs_there() && !t.ssh.as_ref().unwrap().uncertain);
    let said: Vec<_> = t.docs.iter().map(|d| d.raw.as_str()).collect();
    assert_eq!(said[2..], ["Yeni", "Baştan anlatıldı."]);
    assert_eq!(t.pending.len(), 1);
    let asked = heard.lock().unwrap();
    let attach = asked.iter().find(|v| v["op"] == "attach").unwrap();
    assert_eq!(attach["delivery_id"], RUN);
    // Closing writing here must not stop what another window may have begun.
    assert_eq!(attach["found"], true);
    assert!(asked.iter().all(|v| v["op"] != "send"));
}
#[test]
fn an_answer_of_somebody_else_is_only_followed() {
    for other in [
        json!({"session":"other"}),
        json!({"provider":"codex"}),
        json!({"state":"done"}),
        json!({"own":true}),
        json!({"delivery_id":"../../x"}),
    ] {
        let told = run(other.clone());
        let (mut a, heard) = opened(move |op| match op {
            "runs" => told.clone(),
            _ => Value::Null,
        });
        pulse(&mut a);
        let asked = ops(&heard);
        let has = |op: &str| asked.iter().any(|one| one == op);
        assert!(has("runs") && !has("attach"), "{other}: {asked:?}");
        assert!(a.current().runs_there() && !a.current().busy);
        // It is asked once for each turn.
        pulse(&mut a);
        assert!(!ops(&heard).contains(&"runs".into()), "{other}");
    }
}
#[test]
fn a_run_known_from_the_queue_is_taken_up_once() {
    let mut d = super::super::delivery::Delivery::default();
    d.observe_claim(RUN, 4);
    assert!(d.live_ticket().is_none());
    assert!(d.takes_up(RUN) && d.live_ticket() == Some(RUN));
    assert!(d.gives_up());
    assert!(!d.takes_up(RUN), "it was tried before");
}
#[test]
fn a_run_that_is_over_meanwhile_leaves_no_doubt_behind() {
    let (mut a, heard) = opened(|op| match op {
        "runs" => run(json!({})),
        _ => Value::Null,
    });
    pulse(&mut a);
    assert!(ops(&heard).contains(&"attach".into()));
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    assert!(!t.busy && !s.uncertain && !s.reattach);
    assert_eq!(s.delivery.label(), "");
}
#[test]
fn the_queue_goes_on_after_a_short_break_unless_the_user_had_stopped_it() {
    for (paused, claims, goes) in [
        (false, true, true),
        (true, true, false),
        (false, false, false),
    ] {
        let (mut a, _) = app(true);
        able(&mut a);
        let link = a.ssh.links.values_mut().next().unwrap();
        link.features.extend(claims.then(|| CLAIMS.into()));
        let line = link.generation;
        let t = a.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Soru".into(), None);
        t.followups.queue.add("Sonra".into(), t.turn).unwrap();
        t.followups.queue.paused = paused;
        let (id, turn) = (t.id, t.turn);
        let s = t.ssh.as_mut().unwrap();
        s.runs_alone();
        s.arrived();
        let space = s.space.clone();
        while a.current().busy {
            let gone = Err("Bağlantı koptu.".into());
            let _ = a.ssh_reply(line, &space, id, turn, Op::Poll, gone);
        }
        assert!(a.current().followups.queue.paused);
        a.tab().ssh.as_mut().unwrap().reattach = true;
        let attached = json!({"key":9,"revision":2,"session":"terminal","provider":"claude",
            "active":true,"queue":{"version":"v2","serial":1,"paused":false,
                "rows":[{"id":1,"turn":turn,"text":"Sonra"}]}});
        let _ = a.ssh_reply(line, &space, id, turn, Op::Reattach, Ok((1, attached)));
        let t = a.current();
        assert!(t.busy && !t.followups.ready && t.followups.queue.rows().len() == 1);
        assert_eq!(!t.followups.queue.paused, goes, "{paused} {claims}");
    }
}
