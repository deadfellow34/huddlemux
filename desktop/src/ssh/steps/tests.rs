use super::{
    super::follow::tests::{Host, agent, app, pulse, settle, told},
    *,
};
use crate::{
    aide::Act,
    preferences::{Depth, Set},
    story::Kind,
    testing::Window,
};

/// A chat of a computer whose program tells the steps.
fn far(depth: Depth) -> (App, Host) {
    let (mut a, host) = app(true);
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.push(FEATURE.into());
    let set = depth.set(&a.prefs);
    put(&mut a, set);
    host.asked();
    (a, host)
}
/// Changes a setting and lets a second go by.
fn put(a: &mut App, set: Set) {
    let before = a.prefs.clone();
    let mut prefs = before.clone();
    prefs.put(set);
    a.prefs = prefs;
    let task = a.ssh_deeper(&before);
    settle(a, task)
}
fn said(user: bool, text: &str) -> Value {
    json!({"user":user,"at":time::now() + 3500,"text":text})
}
fn ran(id: &str, command: &str, output: &str) -> Value {
    let status = if output.is_empty() {
        "Çalışıyor"
    } else {
        "Tamamlandı"
    };
    json!({"user":false,"at":time::now() + 3510,"step":{
        "id":id,"kind":"Bash","detail":"","status":status,"duration":null,"exit":null,
        "input":command,"output":output
    }})
}
/// The answer to `follow` with what was done. Its clock is an hour ahead.
fn news(state: &str, entries: &[Value]) -> Value {
    let mut v = told(state, &[]);
    v["entries"] = json!(entries);
    v
}
fn history(entries: &[Value], older: &str) -> Value {
    json!({
        "v":1,"writable":false,"sessions":[],"messages":[],"older":older,"revision":0,
        "active":false,"delta":"","offset":0,"notice":"","follow":true,"page":true,
        "entries":entries,"now":time::now() + 3600
    })
}
/// A page that is asked for by its place. Only the first one begins to follow the chat.
fn earlier(entries: &[Value], older: &str) -> Value {
    let mut v = history(entries, older);
    v.as_object_mut()
        .unwrap()
        .retain(|k, _| k != "follow" && k != "page");
    v
}
/// The questions of one kind, with how much of the steps they ask for.
fn asks(host: &Host, op: &str) -> Vec<String> {
    let all = host.asked().into_iter().filter(|v| v["op"] == op);
    all.map(|v| v["steps"].as_str().unwrap_or("-").to_owned())
        .collect()
}
fn steps(a: &App, doc: usize) -> Vec<(&str, &str)> {
    let turn = a.current().docs[doc].attempt.as_ref().unwrap();
    let steps = turn.steps.iter();
    steps
        .map(|s| (s.input.as_str(), s.output.as_str()))
        .collect()
}

#[test]
fn a_terminal_there_is_seen_with_its_thoughts_commands_and_outputs() {
    let (mut a, host) = far(Depth::Full);
    let thought = json!({"user":false,"at":time::now(),"thought":"Önce testlere bakmalıyım."});
    host.says(news(
        "runs",
        &[
            said(true, "Testler neden kırık?"),
            thought,
            ran("t1", "cargo test --token=abc", ""),
        ],
    ));
    pulse(&mut a);
    assert_eq!(asks(&host, "follow"), ["full"]);
    assert_eq!(steps(&a, 3), [("cargo test --token=abc", "")]);
    assert!(a.current().runs_there());
    host.says(news(
        "done",
        &[
            ran("t1", "cargo test --token=abc", "42 geçti"),
            said(false, "Hepsi geçiyor."),
        ],
    ));
    pulse(&mut a);
    assert_eq!(steps(&a, 3), [("cargo test --token=abc", "42 geçti")]);
    let texts = Window::new().texts(&a).join("\n");
    for words in ["cargo test --token=abc", "42 geçti"] {
        assert!(texts.contains(words), "{words} in {texts}")
    }
    let last = a.current().docs.last().unwrap();
    assert_eq!(last.raw, "Hepsi geçiyor.");
    assert_eq!(last.pieces[0].text, "Önce testlere bakmalıyım.");
    // The line over the message box and a phone show only what holds no secret.
    let turn = last.attempt.as_ref().unwrap();
    assert!(turn.steps[0].detail.is_empty());
    let day = a.current().docs[2].at.unwrap();
    assert!(
        (time::now() - day).abs() < 200,
        "told by the clock of this computer"
    );
}

#[test]
fn a_step_opens_with_a_press_at_the_other_levels_too() {
    let (mut a, host) = far(Depth::Medium);
    host.says(news(
        "runs",
        &[said(true, "Bak"), ran("t1", "make", "tamam oldu")],
    ));
    pulse(&mut a);
    assert_eq!(asks(&host, "follow"), ["short"]);
    let mut w = Window::new();
    let seen = |w: &mut Window, a: &App| w.texts(a).join("\n").contains("tamam oldu");
    assert!(!seen(&mut w, &a) && w.texts(&a).join("\n").contains("make"));
    let turn = a.current().docs[3].attempt.as_ref().unwrap().id;
    let _ = a.update(Msg::Step(turn, "t1".into()));
    assert!(seen(&mut w, &a));
    let off = Depth::Off.set(&a.prefs);
    put(&mut a, off);
    pulse(&mut a);
    assert_eq!(asks(&host, "follow"), ["names"]);
}

#[test]
fn an_older_host_is_not_asked_for_steps() {
    let (mut a, host) = app(true);
    let full = Depth::Full.set(&a.prefs);
    put(&mut a, full);
    host.asked();
    host.says(told("runs", &[(true, "Yeni"), (false, "Bakıyorum.")]));
    pulse(&mut a);
    assert_eq!(asks(&host, "follow"), ["-"]);
    assert_eq!(a.current().docs.len(), 4);
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    assert_eq!(asks(&host, "read"), ["-"]);
    assert!(!a.current().ssh.as_ref().unwrap().steps.again);
}

#[test]
fn a_stopped_turn_is_visible_after_reopening_even_without_steps() {
    let (mut a, host) = far(Depth::Off);
    for _ in 0..2 {
        host.says(history(
            &[
                said(true, "devam"),
                json!({"user":false,"at":time::now()+3502,"stopped":true}),
            ],
            "",
        ));
        let read = a.ssh_read(a.current().id, false);
        settle(&mut a, read);
        assert!(host.asked().iter().all(|v| v["op"] != "send"));
        let t = a.current();
        assert_eq!(t.docs.len(), 2);
        assert!(t.docs[0].user && t.docs[1].raw.is_empty());
        let attempt = t.docs[1].attempt.as_ref().unwrap();
        assert_eq!(attempt.status, crate::turn::Phase::Stopped);
        assert_eq!(t.docs[0].input, Some(attempt.input));
        let text = Window::new().texts(&a).join("\n");
        assert!(text.contains("Yanıt gelmeden durduruldu."), "{text}");
        assert!(!text.contains("kaydedilmiş bir yanıt yok"));
    }
}

#[test]
fn a_page_that_begins_in_a_turn_waits_for_its_beginning() {
    let (mut a, host) = far(Depth::Full);
    let mut newest = history(&[ran("t2", "ls", "b"), said(false, "Bitti.")], "90.2");
    newest["stamp"] = json!("101:321");
    host.says(newest);
    host.says(earlier(
        &[said(true, "Uzun iş"), ran("t1", "ls", "a")],
        "40.0",
    ));
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["before"], &asked[1]["before"]),
        (&json!(""), &json!("90.2"))
    );
    assert_eq!(a.current().docs.len(), 2);
    assert_eq!(steps(&a, 1), [("ls", "a"), ("ls", "b")]);
    let t = a.current();
    assert!(!t.loading && t.log.is_some(), "it is followed from now on");
    assert_eq!(t.ssh.as_ref().unwrap().before, "40.0");
    assert_eq!(t.ssh.as_ref().unwrap().cached_stamp, "101:321");

    // Older ones go before them, in the same way.
    host.says(earlier(&[said(false, "Eski yanıt")], "30.1"));
    host.says(earlier(&[said(true, "Eski"), ran("t0", "pwd", "/")], ""));
    let read = a.ssh_read(a.current().id, true);
    settle(&mut a, read);
    let raw: Vec<_> = a.current().docs.iter().map(|d| d.raw.as_str()).collect();
    assert_eq!(raw, ["Eski", "Eski yanıt", "Uzun iş", "Bitti."]);
    assert_eq!(steps(&a, 1), [("pwd", "/")]);
    assert!(a.current().ssh.as_ref().unwrap().before.is_empty());
    assert_eq!(a.current().ssh.as_ref().unwrap().cached_stamp, "101:321");

    // A fresh read revalidates the newest page. If the server no longer
    // supplies a stamp, an old one must not survive.
    host.asked();
    host.says(history(&[said(true, "Güncel")], ""));
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    assert_eq!(host.asked()[0]["stamp"], "101:321");
    assert!(a.current().ssh.as_ref().unwrap().cached_stamp.is_empty());
}

#[test]
fn a_turn_without_an_end_of_pages_is_shown_at_some_point() {
    let (mut a, host) = far(Depth::Full);
    for n in 0..PAGES + 3 {
        host.says(history(&[ran(&format!("t{n}"), "ls", "a")], "9.9"))
    }
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    assert_eq!(asks(&host, "read").len(), PAGES);
    assert_eq!(steps(&a, 0).len(), PAGES);
}

#[test]
fn what_was_read_before_is_read_again_when_more_is_to_be_seen() {
    let (mut a, host) = far(Depth::Medium);
    let turn = |n: usize, output: &str| {
        [
            said(true, &format!("Soru {n}")),
            ran(&format!("t{n}"), "make", output),
            said(false, &format!("Yanıt {n}")),
        ]
    };
    let pages = |output: &str| {
        host.says(history(&turn(3, output), "3.0"));
        host.says(earlier(&[turn(1, output), turn(2, output)].concat(), ""));
    };
    pages("kısa");
    for older in [false, true] {
        let read = a.ssh_read(a.current().id, older);
        settle(&mut a, read)
    }
    assert_eq!(a.current().docs.len(), 6);
    host.says(news("runs", &[said(true, "Süren")]));
    pulse(&mut a);
    host.asked();
    a.tab().ssh.as_mut().unwrap().cached_stamp = "123:456".into();
    // The user reads the second answer, and a terminal works on the chat.
    a.tab().viewport = 10.;
    let _ = a.tab().stand_at(3);
    assert_eq!(a.current().stands_at(), Some(3));
    let full = Depth::Full.set(&a.prefs);
    put(&mut a, full);
    pulse(&mut a);
    assert!(host.asked().iter().all(|v| v["op"] == "follow"));
    host.says(news("done", &[said(false, "Bitti.")]));
    pulse(&mut a);
    host.asked();
    host.says(history(
        &[
            turn(3, "uzun"),
            [
                said(true, "Süren"),
                ran("t4", "ls", "uzun"),
                said(false, "Bitti."),
            ],
        ]
        .concat(),
        "3.0",
    ));
    host.says(earlier(&[turn(1, "uzun"), turn(2, "uzun")].concat(), ""));
    pulse(&mut a);
    let requests = host.asked();
    let reads: Vec<_> = requests.iter().filter(|v| v["op"] == "read").collect();
    assert_eq!(reads.len(), 2);
    assert!(
        reads
            .iter()
            .all(|req| req["steps"] == "full" && req.get("stamp").is_none())
    );
    let t = a.current();
    assert_eq!(t.docs.len(), 8);
    assert!([1, 3, 5, 7].iter().all(|&i| steps(&a, i)[0].1 == "uzun"));
    assert_eq!(t.stands_at(), Some(3), "the user reads on");
    pulse(&mut a);
    assert!(asks(&host, "read").is_empty(), "once is enough");
    // Less is there already.
    let less = Depth::Medium.set(&a.prefs);
    put(&mut a, less);
    pulse(&mut a);
    assert!(asks(&host, "read").is_empty());
}

/// An answer that this window has asked for, as the host tells of it.
fn poll(a: &App, active: bool, more: Value) -> Value {
    let s = a.current().ssh.as_ref().unwrap();
    let mut v = json!({"context":{"used":1,"size":9,"at":0,"estimated":false},"phase":"",
    "summary":"Neden","note":"kısa not","thinking":true,"tools":[
        {"id":"t1","kind":"Bash","detail":"","status":"Çalışıyor","exit":null,"duration":null,"patch":""}
    ],"reply":{
        "v":1,"writable":true,"sessions":[],"messages":[],"older":"","revision":s.revision,
        "active":active,"delta":"","offset":s.offset,"notice":""
    }});
    let (all, new) = (v.as_object_mut().unwrap(), more.as_object().unwrap());
    all.extend(new.clone());
    v
}
fn own_turn(a: &mut App) {
    let t = a.tab();
    t.busy = true;
    t.steps_begin();
    t.begin_turn("Soru".into(), None, None);
    t.ssh.as_mut().unwrap().polling = false
}
/// A row of an answer that runs: its number, how much of the answer stands before it, and
/// how much of its text is known.
fn at(n: u64, after: usize, from: usize, part: Value) -> Value {
    let mut row = json!({"user":false,"at":null,"n":n,"after":after,"from":from});
    let part = part.as_object().unwrap().clone();
    row.as_object_mut().unwrap().extend(part);
    row
}
fn step_of(id: &str, command: &str, output: &str) -> Value {
    json!({"step":ran(id, command, output)["step"]})
}
/// Asks at once for what is new.
fn next(a: &mut App) {
    a.tab().ssh.as_mut().unwrap().polling = false;
    pulse(a)
}
fn pieces(a: &App) -> Vec<(Kind, usize, String)> {
    let doc = a.current().docs.last().unwrap();
    let pieces = doc.pieces.iter();
    pieces.map(|p| (p.kind, p.after, p.text.clone())).collect()
}

#[test]
fn an_answer_that_was_asked_for_here_shows_the_same() {
    let (mut a, host) = far(Depth::Full);
    own_turn(&mut a);
    let rows = [
        at(0, 0, 0, json!({"thought":"Neden = bu.\nBir de şu."})),
        at(1, 0, 0, step_of("t1", "make --token=abc", "")),
        at(2, 0, 0, json!({"remark":"Uzun not:\nşimdi"})),
        at(3, 0, 0, step_of("t2", "ls", "a")),
    ];
    host.says(poll(
        &a,
        true,
        json!({"entries":rows,"told":4,"left":false}),
    ));
    pulse(&mut a);
    let more = [at(2, 0, 16, json!({"remark":" derliyorum."}))];
    host.says(poll(
        &a,
        true,
        json!({"entries":more,"told":5,"left":false}),
    ));
    next(&mut a);
    let asked = host.asked();
    let seen: Vec<_> = asked.iter().map(|v| (&v["steps"], &v["seen"])).collect();
    let full = json!("full");
    assert_eq!(seen, [(&full, &json!(0)), (&full, &json!(4))]);
    let doc = a.current().docs.len() - 1;
    assert_eq!(steps(&a, doc), [("make --token=abc", ""), ("ls", "a")]);
    // Each stands where it was said, and not the short ones that every answer brings.
    let whole = [
        (Kind::Thought, 0, "Neden = bu.\nBir de şu.".to_owned()),
        (Kind::Remark, 1, "Uzun not:\nşimdi derliyorum.".to_owned()),
    ];
    assert_eq!(pieces(&a), whole);

    let last = [at(1, 0, 0, step_of("t1", "make --token=abc", "42 geçti"))];
    host.says(poll(
        &a,
        false,
        json!({"entries":last,"told":6,"left":true}),
    ));
    next(&mut a);
    assert_eq!(steps(&a, doc)[0], ("make --token=abc", "42 geçti"));
    assert!(!a.current().busy);
    // Not all of it fitted. The rest is in the history.
    assert!(a.current().ssh.as_ref().unwrap().steps.again);
}

#[test]
fn the_words_of_the_answer_stand_between_its_steps() {
    let (mut a, host) = far(Depth::Full);
    own_turn(&mut a);
    let text = "Önce bakıyorum.\n\nŞimdi yazıyorum.";
    let first = "Önce bakıyorum.\n\n".len();
    let rows = [
        at(0, first, 0, step_of("t1", "ls", "a")),
        at(1, text.len(), 0, json!({"thought":"Bitti sayılır."})),
        // Two thoughts of which nothing else stands between are two all the same.
        at(2, text.len(), 0, json!({"thought":"Bir de test."})),
    ];
    let mut v = poll(&a, true, json!({"entries":rows,"told":3,"left":false}));
    (v["reply"]["delta"], v["reply"]["offset"]) = (json!(text), json!(text.len()));
    host.says(v);
    pulse(&mut a);
    assert_eq!(a.current().docs.last().unwrap().raw, text);
    let none = String::new;
    let all = [
        (Kind::Answer, 0, none()),
        (Kind::Answer, 1, none()),
        (Kind::Thought, 1, "Bitti sayılır.".into()),
        (Kind::Thought, 1, "Bir de test.".into()),
    ];
    assert_eq!(pieces(&a), all);
}

#[test]
fn a_turn_goes_on_with_the_words_it_began_with() {
    let (mut a, host) = far(Depth::Off);
    own_turn(&mut a);
    host.says(poll(&a, true, json!({})));
    pulse(&mut a);
    assert_eq!(asks(&host, "poll"), ["-"]);
    let full = Depth::Full.set(&a.prefs);
    let rows = [
        at(0, 0, 0, json!({"thought":"Neden = bu."})),
        at(1, 0, 0, step_of("t1", "make", "a")),
    ];
    host.says(poll(
        &a,
        true,
        json!({"entries":rows,"told":3,"left":false}),
    ));
    a.tab().ssh.as_mut().unwrap().polling = false;
    put(&mut a, full);
    assert_eq!(asks(&host, "poll"), ["full"]);
    let thoughts = pieces(&a).into_iter().filter(|p| p.2.contains("Neden"));
    assert_eq!(thoughts.count(), 1);
    assert_eq!(steps(&a, a.current().docs.len() - 1), [("make", "a")]);
}

#[test]
fn the_plan_of_an_answer_keeps_the_rows_that_may_hold_a_secret() {
    let (mut a, host) = far(Depth::Full);
    own_turn(&mut a);
    let rows = ["Sürüyor · DB_PASSWORD=$X ile bağlan", "Bekliyor · Test"];
    let told = |a: &App| {
        let entries = json!([at(0, 0, 0, json!({"plan":rows}))]);
        let mut v = poll(a, true, json!({"entries":entries,"told":1,"left":false}));
        // The one for all windows leaves it out, and its words come as the note.
        (v["plan"], v["note"]) = (json!([rows[1]]), json!("DB_PASSWORD=$X ile bağlan"));
        v
    };
    host.says(told(&a));
    pulse(&mut a);
    let mut again = told(&a);
    again["entries"] = json!([]);
    host.says(again);
    next(&mut a);
    let doc = a.current().docs.last().unwrap();
    assert_eq!(doc.attempt.as_ref().unwrap().plan, rows);
    assert_eq!(pieces(&a).len(), 1, "and no remark");
}

#[test]
fn less_detail_in_the_middle_of_an_answer_leaves_what_was_told() {
    let (mut a, host) = far(Depth::Full);
    own_turn(&mut a);
    let rows = [
        at(0, 0, 0, json!({"thought":"Uzun düşünce = bu."})),
        at(1, 0, 0, step_of("t1", "make", "a")),
    ];
    host.says(poll(
        &a,
        true,
        json!({"entries":rows,"told":2,"left":false}),
    ));
    pulse(&mut a);
    let off = Depth::Off.set(&a.prefs);
    put(&mut a, off);
    host.asked();
    let quiet = |a: &mut App| {
        host.says(poll(a, true, json!({"entries":[],"told":2,"left":false})));
        next(a);
        let turn = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
        turn.last_event
    };
    let heard = quiet(&mut a);
    assert_eq!(asks(&host, "poll"), ["names"]);
    assert_eq!(
        quiet(&mut a),
        heard,
        "nothing has happened, so it is silent"
    );
    let whole = [(Kind::Thought, 0, "Uzun düşünce = bu.".to_owned())];
    assert_eq!(pieces(&a), whole);
    assert_eq!(steps(&a, a.current().docs.len() - 1), [("make", "a")]);
}

#[test]
fn an_answer_on_its_way_does_not_end_what_is_told_again() {
    let (mut a, host) = far(Depth::Medium);
    own_turn(&mut a);
    let rows = |output: &str, told: u64| {
        let thought = at(0, 0, 0, json!({"thought":"Bak."}));
        let rows = [thought, at(1, 0, 0, step_of("t1", "make", output))];
        json!({"entries":rows,"told":told,"left":false})
    };
    host.says(poll(&a, true, rows("kısa", 2)));
    pulse(&mut a);
    // The next question is out when the level goes up.
    let late = a.ssh_pulse();
    let set = Depth::Full.set(&a.prefs);
    put(&mut a, set);
    host.says(poll(&a, true, json!({"entries":[],"told":2,"left":false})));
    settle(&mut a, late);
    host.asked();
    host.says(poll(&a, true, rows("uzun", 2)));
    next(&mut a);
    assert_eq!(host.asked()[0]["seen"], 0);
    let doc = a.current().docs.len() - 1;
    assert_eq!(steps(&a, doc), [("make", "uzun")]);
    assert_eq!(pieces(&a).len(), 1, "the thought stands there once");

    // The first reading of a chat is on its way.
    a.tab().busy = false;
    let medium = Depth::Medium.set(&a.prefs);
    put(&mut a, medium);
    a.tab().docs.clear();
    let late = a.ssh_read(a.current().id, false);
    let set = Depth::Full.set(&a.prefs);
    put(&mut a, set);
    host.says(history(&[said(true, "Bak"), ran("t1", "ls", "kısa")], ""));
    host.says(history(&[said(true, "Bak"), ran("t1", "ls", "uzun")], ""));
    settle(&mut a, late);
    pulse(&mut a);
    assert_eq!(steps(&a, 1), [("ls", "uzun")]);
}

/// An Ortak in a terminal there has the chat open.
fn terminal(a: &mut App) {
    a.tab().ssh.as_mut().unwrap().terminal = "a".repeat(24)
}
/// What that terminal tells of one of its turns.
fn there(turn: u64, prompt: &str, more: Value) -> Value {
    let now = time::now() + 3600;
    let mut v = json!({"context":{"used":1,"size":9,"at":0,"estimated":false},"phase":"",
        "summary":"Neden","note":"kısa not","thinking":true,"tools":[
            {"id":"t1","kind":"Bash","detail":"","status":"Çalışıyor","exit":null,"duration":null,"patch":""}
        ],"agents":[],"turn":turn,"offset":0,"prompt":prompt,"delta":"","ok":false,"done":false,
        "at":now - 20,"now":now});
    let more = more.as_object().unwrap().clone();
    v.as_object_mut().unwrap().extend(more);
    v
}
/// The questions to that terminal: the turn, what is known of it, and whether it is over.
fn watched(host: &Host) -> Vec<(u64, u64, u64, bool, String)> {
    let all = host.asked().into_iter().filter(|v| v["op"] == "watch");
    let ask = |v: Value| {
        let n = |name: &str| v[name].as_u64().unwrap_or(99);
        let steps = v["steps"].as_str().unwrap_or("-").to_owned();
        (n("turn"), n("offset"), n("seen"), v["over"] == true, steps)
    };
    all.map(ask).collect()
}
fn full(turn: u64, offset: u64, seen: u64, over: bool) -> (u64, u64, u64, bool, String) {
    (turn, offset, seen, over, "full".into())
}

#[test]
fn a_terminal_of_ortak_there_shows_the_same() {
    let (mut a, host) = far(Depth::Full);
    terminal(&mut a);
    let text = "Bakıyorum.\n\n";
    let rows = [
        at(0, 0, 0, json!({"thought":"Neden = bu."})),
        at(1, text.len(), 0, step_of("t1", "make --token=abc", "")),
        at(2, text.len(), 0, json!({"plan":["Sürüyor · PASSWORD=$X"]})),
    ];
    let more = json!({"entries":rows,"told":3,"left":false,"delta":text,"offset":text.len()});
    host.says(there(1, "Derle", more));
    pulse(&mut a);
    let doc = a.current().docs.len() - 1;
    assert_eq!((doc, a.current().docs[2].raw.as_str()), (3, "Derle"));
    assert_eq!(steps(&a, doc), [("make --token=abc", "")]);
    let kinds: Vec<_> = pieces(&a).iter().map(|p| (p.0, p.1)).collect();
    let order = [(Kind::Thought, 0), (Kind::Answer, 0), (Kind::Plan, 1)];
    assert_eq!(kinds, order);
    let turn = |a: &App| {
        let turn = a.current().docs[doc].attempt.as_ref().unwrap();
        (turn.end.is_some(), turn.plan.clone())
    };
    assert_eq!(turn(&a), (false, vec!["Sürüyor · PASSWORD=$X".to_owned()]));

    // It has ended, but not all of its steps came with this answer.
    let all = text.to_owned() + "Bitti.";
    let more = json!({"entries":[at(3, all.len(), 0, step_of("t2", "ls", "a"))],"told":4,"left":true,
        "delta":"Bitti.","offset":all.len(),"done":true,"ok":true});
    host.says(there(1, "", more));
    next(&mut a);
    assert!(!turn(&a).0);
    let more = json!({"entries":[at(1, 0, 0, step_of("t1", "make --token=abc", "42 geçti"))],"told":5,
        "left":false,"offset":all.len(),"done":true,"ok":true});
    host.says(there(1, "", more.clone()));
    next(&mut a);
    assert!(turn(&a).0);
    assert_eq!(a.current().docs[doc].raw, all);
    let both = [("make --token=abc", "42 geçti"), ("ls", "a")];
    assert_eq!(steps(&a, doc), both);
    let (n, end) = (text.len() as u64, all.len() as u64);
    let asked = [
        full(0, 0, 0, true),
        full(1, n, 3, false),
        full(1, end, 4, false),
    ];
    assert_eq!(watched(&host), asked);

    // The next turn there begins a new answer, with rows that count from the beginning.
    let rows = [at(0, 0, 0, step_of("t1", "pwd", "/"))];
    host.says(there(
        2,
        "Neredesin?",
        json!({"entries":rows,"told":1,"left":false}),
    ));
    next(&mut a);
    assert_eq!(watched(&host), [full(1, end, 5, true)]);
    assert_eq!(steps(&a, doc), both);
    assert_eq!(steps(&a, doc + 2), [("pwd", "/")]);
    // It is closed. What was seen stays.
    host.says(json!({"closed":true}));
    next(&mut a);
    assert!(a.current().ssh.as_ref().unwrap().released);
    assert_eq!(steps(&a, doc + 2), [("pwd", "/")]);
    next(&mut a);
    assert_eq!(watched(&host), [full(2, 0, 1, false)]);
}

#[test]
fn the_level_can_change_while_a_terminal_of_ortak_works() {
    let (mut a, host) = far(Depth::Medium);
    terminal(&mut a);
    let rows = |output: &str| {
        let thought = at(0, 0, 0, json!({"thought":"Bak."}));
        let rows = [thought, at(1, 0, 0, step_of("t1", "make", output))];
        json!({"entries":rows,"told":2,"left":false})
    };
    host.says(there(1, "Derle", rows("kısa")));
    pulse(&mut a);
    // A question is out when more is to be seen. Its answer does not count.
    a.tab().ssh.as_mut().unwrap().polling = false;
    let late = a.ssh_pulse();
    let set = Depth::Full.set(&a.prefs);
    put(&mut a, set);
    let nothing = json!({"entries":[],"told":2,"left":false});
    host.says(there(1, "", nothing.clone()));
    settle(&mut a, late);
    host.says(there(1, "", rows("uzun")));
    next(&mut a);
    let doc = a.current().docs.len() - 1;
    assert_eq!(steps(&a, doc), [("make", "uzun")]);
    assert_eq!(pieces(&a).len(), 1, "the thought stands there once");
    let set = Depth::Off.set(&a.prefs);
    put(&mut a, set);
    host.asked();
    host.says(there(1, "", nothing));
    next(&mut a);
    assert_eq!(watched(&host), [(1, 0, 2, false, "names".to_owned())]);
    assert_eq!(steps(&a, doc), [("make", "uzun")]);
}

#[test]
fn an_older_terminal_there_shows_the_names_as_before() {
    let (mut a, host) = far(Depth::Full);
    terminal(&mut a);
    host.says(there(1, "Derle", json!({"plan":["Bekliyor · Test"]})));
    pulse(&mut a);
    let doc = a.current().docs.last().unwrap();
    let turn = doc.attempt.as_ref().unwrap();
    assert_eq!((turn.steps.len(), turn.plan.len()), (1, 1));
    assert!(turn.steps[0].input.is_empty());
    assert!(doc.pieces.iter().any(|p| p.text == "Neden"));
}

#[test]
fn a_turn_whose_beginning_was_read_stands_there_once() {
    // "Derle" was asked twice. The second time is now, and the log has its beginning.
    let now = time::now() + 3600;
    let ask = |at: i64| json!({"user":true,"at":at,"text":"Derle"});
    let entries = [
        ask(now - 500),
        ran("t0", "make", "eski"),
        ask(now - 19),
        ran("t1", "make", ""),
    ];
    for (entries, before) in [(&entries[..], 4), (&entries[..2], 2)] {
        let (mut a, host) = far(Depth::Full);
        host.says(history(entries, ""));
        let read = a.ssh_read(a.current().id, false);
        settle(&mut a, read);
        assert_eq!(a.current().docs.len(), before);
        host.asked();
        terminal(&mut a);
        let rows = [at(0, 0, 0, step_of("t1", "make", "yeni"))];
        host.says(there(
            1,
            "Derle",
            json!({"entries":rows,"told":1,"left":false}),
        ));
        pulse(&mut a);
        assert_eq!(a.current().docs.len(), 4);
        assert_eq!(steps(&a, 1), [("make", "eski")]);
        assert_eq!(steps(&a, 3), [("make", "yeni")]);
    }
}

#[test]
fn the_commands_of_a_sub_agent_are_seen_and_told_again_when_more_is_to_be_seen() {
    let (mut a, host) = far(Depth::Medium);
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features
        .push(huddlemux_core::remote::bridge::aide::FEATURE.into());
    let mut crew = news("runs", &[said(true, "Paketlere bak")]);
    crew["agents"] = agent("Çalışıyor");
    host.says(crew);
    pulse(&mut a);
    let turn = a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .id;
    let _ = a.update(Act::Open(turn, 1).into());
    host.asked();
    let later = |a: &mut App| {
        if let Some(sheet) = &mut a.tab().aides.open {
            sheet.far.rested()
        }
        let ask = a.aide_due().map(|(id, op, req)| a.ssh_request(id, op, req));
        settle(a, ask.unwrap_or_else(Task::none))
    };
    let work = |output: &str| {
        let entries = [said(true, "Kargoya bak"), ran("t1", "rg TODO src", output)];
        json!({"entries":entries,"now":time::now() + 3600})
    };
    host.says(work("kısa çıktı"));
    later(&mut a);
    assert_eq!(asks(&host, "aide"), ["short"]);
    let mut w = Window::new();
    let texts = w.texts(&a).join("\n");
    assert!(
        texts.contains("rg TODO src") && !texts.contains("kısa çıktı"),
        "{texts}"
    );
    let sheet = |a: &App| {
        let sheet = a.current().aides.open.as_ref().unwrap();
        let turn = sheet.docs[1].attempt.as_ref().unwrap();
        (sheet.docs.len(), turn.id, turn.steps[0].output.clone())
    };
    let _ = a.update(Msg::Step(sheet(&a).1, "t1".into()));
    assert!(w.texts(&a).join("\n").contains("kısa çıktı"));

    let full = Depth::Full.set(&a.prefs);
    // Nothing goes out yet.
    a.tab().loading = true;
    put(&mut a, full);
    a.tab().loading = false;
    host.asked();
    host.says(work("uzun çıktı"));
    later(&mut a);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["steps"], &asked[0]["first"]),
        (&json!("full"), &json!(true))
    );
    let (docs, _, output) = sheet(&a);
    assert_eq!((docs, output.as_str()), (2, "uzun çıktı"));
    assert!(
        w.texts(&a).join("\n").contains("uzun çıktı"),
        "it lies open by itself"
    );

    // A question for the next entries is out when the level goes up. Its answer would
    // take the place of all that was told before.
    let less = Depth::Medium.set(&a.prefs);
    a.tab().loading = true;
    put(&mut a, less);
    a.tab().loading = false;
    a.tab().aides.open.as_mut().unwrap().far.rested();
    let (id, op, req) = a.aide_due().unwrap();
    assert_eq!(req["first"], false);
    let late = a.ssh_request(id, op, req);
    a.tab().loading = true;
    let full = Depth::Full.set(&a.prefs);
    put(&mut a, full);
    a.tab().loading = false;
    host.says(json!({"entries":[said(false, "Yarım")]}));
    settle(&mut a, late);
    assert_eq!(sheet(&a).0, 2);
    host.asked();
    host.says(work("hepsi"));
    later(&mut a);
    assert_eq!(host.asked()[0]["first"], true);
    assert_eq!((sheet(&a).0, sheet(&a).2), (2, "hepsi".to_owned()));
}

#[test]
fn a_question_that_codex_goes_on_without_is_seen_while_its_next_tool_runs() {
    let (mut a, host) = far(Depth::Full);
    own_turn(&mut a);
    let question = "Bu işlem hizmeti durdurur. Kısa kesintiye izin veriyor musun?";
    let choices = ["Kesintisiz ilerle", "Yeniden başlat"];
    let text = format!("{question}\n- {}\n- {}\n", choices[0], choices[1]);
    let rows = [
        at(0, 0, 0, json!({"remark":"Önce inceliyorum."})),
        at(1, text.len(), 0, step_of("t1", "ls", "")),
    ];
    let mut frame = poll(&a, true, json!({"entries":rows,"told":2,"left":false}));
    frame["reply"]["delta"] = json!(text);
    frame["reply"]["offset"] = json!(text.len());
    // An older host tells only the text, and that is no question by itself.
    host.says(frame.clone());
    pulse(&mut a);
    let asks = |a: &App| {
        Window::new()
            .texts(a)
            .iter()
            .any(|s| s == "Codex sana soruyor")
    };
    a.tab().chat.connection = huddlemux_core::connection::Connection::Codex;
    assert!(!asks(&a));
    let options = choices.map(|label| json!({"label":label,"detail":""}));
    frame["standing"] = json!([{"id":"m/0","title":"","text":question,"many":false,"free":true,"secret":false,"options":options}]);
    frame["reply"]["delta"] = json!("");
    host.says(frame);
    pulse(&mut a);
    assert!(a.current().busy);
    let labels = Window::new().texts(&a);
    for label in [question, choices[0], choices[1]] {
        assert!(labels.iter().any(|s| s == label), "{labels:?}");
    }
    assert!(asks(&a) && a.current().draft.is_empty());
    let key = (a.current().id, a.current().turn);
    a.standing_act(key, crate::permit::StandingAct::Close);
    assert!(!asks(&a));
}

#[test]
fn a_first_answer_names_its_session_for_the_list_only() {
    let (mut a, host) = far(Depth::Full);
    a.tab().chat.id = None;
    own_turn(&mut a);
    host.says(poll(&a, true, json!({"live_session":"--help"})));
    pulse(&mut a);
    assert_eq!(a.current().listed_id(), None);
    a.tab().ssh.as_mut().unwrap().polling = false;
    host.says(poll(&a, true, json!({"live_session":"fresh"})));
    pulse(&mut a);
    let t = a.current();
    assert!(t.busy && t.chat.id.is_none() && t.interrupt_session().is_none());
    assert_eq!(t.listed_id(), Some("fresh"));
}
