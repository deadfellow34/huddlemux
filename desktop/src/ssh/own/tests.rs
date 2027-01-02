use super::*;
use crate::{
    app::Page,
    ssh::follow::tests::{Host, app, pulse, settle},
    worker::Command,
};
use huddlemux_core::agents::Status;
use iced::widget::text_editor::Content;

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

/// The program over there was updated, and a new connection has met the new one.
fn updated(a: &mut App) -> bool {
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().version = "0.23.1".into();
    a.ssh.hello = json!({"version":"0.23.2"});
    let _ = a.ssh_outgrow(&space);
    a.ssh.links[&space].pipe.closed()
}
#[test]
fn an_update_over_there_ends_nothing_that_was_left_running() {
    let (mut a, _) = stage();
    assert!(!updated(&mut a), "two sub-agents work");
    // Only a command is left, such as a server.
    let (mut a, host) = app(true);
    a.tab().docs.clear();
    host.says(json!({"revision":1,"active":true}));
    let mut left = poll(1, false, "Sunucu açık", "works", &[]);
    left["chores"] = json!([{"id":"00000000000000ab","title":"npm run dev","age":3,"ends":true}]);
    host.says(left);
    says(&mut a, "Sunucuyu aç");
    assert!(!a.current().busy && a.current().chores().len() == 1);
    assert!(!updated(&mut a), "a command runs");
    // With nothing left the new one takes over.
    host.says(poll(1, false, "Sunucu açık", "", &[]));
    pulse(&mut a);
    assert!(a.current().chores().is_empty());
    assert!(updated(&mut a));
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

/// The host tells the end of an answer whose chat went on in another window.
#[test]
fn a_chat_that_goes_on_in_another_window_is_read_again_without_an_error() {
    let (mut a, host) = stage();
    let gone = "Son durum bilinemiyor";
    host.says(poll(1, false, "", "", &[(1, gone), (2, DONE)]));
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll"]);
    assert_eq!(crew(&a, 1), [(1, Status::Lost), (2, Status::Complete)]);
    let turn = a.current().turn;
    let ended = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
    a.tab().turn(turn).unwrap().end = Some(ended);
    let message = |user, text: &str| json!({"user":user,"text":text,"at":1});
    host.says(json!({"anew":true}));
    host.says(json!({
        "v":1,"writable":true,"sessions":[],"older":"","notice":"","revision":1,"active":false,
        "delta":"","offset":0,"follow":true,"page":true,
        "messages":[
            message(true, "İncele"), message(false, "Başladı"),
            message(true, "Öbür pencereden"), message(false, "Tamam")
        ]
    }));
    pulse(&mut a);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["op"], &asked[0]["behind"]),
        (&json!("follow"), &json!(true))
    );
    assert_eq!(asked[1]["op"], "read");
    let t = a.current();
    assert!(
        t.error.is_empty() && !t.ssh.as_ref().unwrap().lost,
        "{}",
        t.error
    );
    let texts: Vec<_> = t.docs.iter().map(|d| d.raw.as_str()).collect();
    assert_eq!(texts, ["İncele", "Başladı", "Öbür pencereden", "Tamam"]);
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
fn a_permission_there_between_two_answers_leaves_no_empty_answer() {
    let (mut a, host) = stage();
    let turn = a.current().turn;
    host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]));
    host.says(json!({"revision":2,"active":true}));
    let mut asks = poll(2, true, "", "", &[(1, DONE), (2, LIVE)]);
    asks["permits"] =
        json!([{"token":"k".repeat(24),"action":"Bash","detail":"{\"command\":\"touch a\"}"}]);
    host.says(asks);
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll", "listen", "poll"]);
    let t = a.current();
    assert!(
        t.busy && t.docs.len() == 3 && t.waiting(),
        "the card stands there"
    );

    // It was answered, and nothing else was said. The sub-agent works on.
    host.says(poll(2, false, "", "works", &[(1, DONE), (2, LIVE)]));
    pulse(&mut a);
    let t = a.current();
    assert!(!t.busy && !t.waiting() && t.error.is_empty());
    assert_eq!((t.docs.len(), t.turn), (2, turn));
    use Status::*;
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Running)]);
    asked(&host);

    // It is asked about as before, and what the assistant says next is a turn.
    host.says(poll(2, false, "", "speaks", &[(1, DONE), (2, DONE)]));
    host.says(json!({"revision":3,"active":true}));
    host.says(poll(3, true, "Bitti.", "", &[(1, DONE), (2, DONE)]));
    pulse(&mut a);
    assert_eq!(asked(&host), ["poll", "listen", "poll"]);
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Complete)]);
    let t = a.current();
    assert!(t.docs.len() == 3 && t.docs[2].raw == "Bitti.");
}

/// The answer of the queue with this row, and the poll that was on its way before it.
fn crosses(a: &mut App, before: Value, row: Value) {
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    let (space, id, turn, seq) = (s.space.clone(), t.id, t.turn, s.seq);
    let mut come = |n, op, v| {
        let reply = Ui::Result(0, space.clone(), id, turn, op, Ok((seq + n, v)));
        a.update(message(reply))
    };
    let first = come(1, Op::Poll, before);
    let queue = json!({"version":"2","serial":2,"paused":false,"rows":[row]});
    let second = come(2, Op::Queue, queue);
    settle(a, iced::Task::batch([first, second]))
}
#[test]
fn the_queue_answers_although_a_turn_of_its_own_was_over_meanwhile() {
    let (mut a, host) = stage();
    let turn = a.current().turn;
    host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]));
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(2, true, "", "", &[(1, DONE), (2, LIVE)]));
    pulse(&mut a);
    asked(&host);
    // Enter goes to the queue of that turn, which ends without a word in that moment.
    a.tab().draft = Content::with_text("Sonra bunu");
    let _ = a.ssh_follow(crate::follow::Action::Add);
    assert!(a.current().turn == turn + 1 && a.current().followups.pending.is_some());
    let over = poll(2, false, "", "works", &[(1, DONE), (2, LIVE)]);
    let row = json!({"id":1,"turn":turn + 1,"text":"Sonra bunu"});
    crosses(&mut a, over, row);
    let t = a.current();
    assert!(t.followups.pending.is_none() && t.error.is_empty());
    assert_eq!(t.draft.text().trim(), "");
    // It goes out now, and once.
    let asked = host.asked();
    let sends = asked.iter().filter(|v| v["op"] == "send");
    assert_eq!(
        sends.map(|v| &v["text"]).collect::<Vec<_>>(),
        ["Sonra bunu"]
    );
}
#[test]
fn the_queue_answers_although_the_assistant_began_by_itself_meanwhile() {
    let (mut a, host) = stage();
    let turn = a.current().turn;
    let queue = &mut a.tab().followups.queue;
    queue.add("Sonra bunu".into(), turn).unwrap();
    let _ = a.ssh_follow(crate::follow::Action::Remove(1));
    assert!(a.current().followups.pending.is_some());
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(2, true, "Biri ", "", &[(1, DONE), (2, LIVE)]));
    let speaks = poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]);
    let row = json!({"id":2,"turn":turn,"text":"Başka"});
    crosses(&mut a, speaks, row);
    let t = a.current();
    assert!(t.busy && t.turn == turn + 1 && t.followups.pending.is_none());
    assert_eq!(t.followups.queue.rows()[0].text, "Başka");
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

/// The rows with what a newer host calls the log of each.
fn aliased(mut v: Value) -> Value {
    for row in v["agents"].as_array_mut().unwrap() {
        row["alias"] = json!(format!("{:016x}", row["number"].as_u64().unwrap()))
    }
    v
}
/// The questions for the sheet in view, after a second has gone by for it.
fn reads(a: &mut App, host: &Host) -> Vec<Value> {
    if let Some(sheet) = &mut a.tab().aides.open {
        sheet.far.rested()
    }
    let ask = a.aide_due().map(|(id, op, req)| a.ssh_request(id, op, req));
    settle(a, ask.unwrap_or_else(Task::none));
    let _ = a.follow_aides();
    let asked = host.asked().into_iter();
    asked.filter(|v| v["op"] == "aide").collect()
}
fn read(a: &App) -> Vec<&str> {
    let sheet = a.current().aides.open.as_ref().unwrap();
    sheet.docs.iter().map(|d| d.raw.as_str()).collect()
}
#[test]
fn a_sub_agent_of_an_earlier_answer_is_read_on_until_it_ends() {
    let (mut a, host) = stage();
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.push("aide".into());
    let turn = a.current().turn;
    host.says(aliased(poll(
        1,
        false,
        "",
        "works",
        &[(1, LIVE), (2, LIVE)],
    )));
    pulse(&mut a);
    let _ = a.update(crate::aide::Act::Open(turn, 2).into());
    host.asked();
    let task = json!({"user":true,"text":"Kargoya bak"});
    host.says(json!({"entries":[task]}));
    let ask = &reads(&mut a, &host)[0];
    assert!(ask["alias"].is_null() && ask["first"] == true);
    assert_eq!(read(&a), ["Kargoya bak"]);

    // The other one has ended, and the assistant says so in a turn of its own.
    let speaks = poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]);
    host.says(aliased(speaks));
    host.says(json!({"revision":2,"active":true}));
    let says = poll(2, true, "Biri bitti.", "", &[(1, DONE), (2, LIVE)]);
    host.says(aliased(says));
    pulse(&mut a);
    assert_eq!(a.current().turn, turn + 1);
    host.asked();
    // A question that was on its way comes too late for the turn before.
    let sheet = a.tab().aides.open.as_mut().unwrap();
    let serial = sheet.serial();
    sheet.far.sent_in(turn);
    let id = a.current().id;
    a.aide_told(id, serial, Err("stale".into()));
    let said = json!({"user":false,"text":"Paket 1 temiz"});
    host.says(json!({"entries":[task, said]}));
    let ask = &reads(&mut a, &host)[0];
    assert_eq!(ask["alias"], format!("{:016x}", 2));
    assert_eq!((&ask["first"], &ask["revision"]), (&json!(true), &json!(2)));
    assert_eq!(read(&a), ["Kargoya bak", "Paket 1 temiz"]);
    host.says(json!({"entries":[{"user":false,"text":"Paket 2 temiz"}]}));
    assert_eq!(reads(&mut a, &host)[0]["first"], false);
    assert_eq!(read(&a).len(), 2);

    // It has ended. Whoever opens it now reads all of it once.
    let done = poll(2, true, "", "", &[(1, DONE), (2, DONE)]);
    host.says(aliased(done));
    pulse(&mut a);
    let _ = a.update(crate::aide::Act::Open(turn, 1).into());
    host.asked();
    host.says(json!({"entries":[{"user":true,"text":"Depoya bak"}]}));
    let ask = &reads(&mut a, &host)[0];
    assert_eq!(ask["alias"], format!("{:016x}", 1));
    assert_eq!(read(&a), ["Depoya bak"]);
    assert!(reads(&mut a, &host).is_empty());
}
#[test]
fn an_older_host_is_not_asked_for_a_sub_agent_of_an_earlier_answer() {
    let (mut a, host) = stage();
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.push("aide".into());
    let turn = a.current().turn;
    host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, LIVE)]));
    host.says(json!({"revision":2,"active":true}));
    host.says(poll(2, true, "Biri bitti.", "", &[(1, DONE), (2, LIVE)]));
    pulse(&mut a);
    host.asked();
    let _ = a.update(crate::aide::Act::Open(turn, 2).into());
    assert!(reads(&mut a, &host).is_empty());
    assert!(shows(&a, "yalnızca son mesajın alt ajanlarını okur"));
}

#[test]
fn one_agent_there_is_stopped_from_its_sheet() {
    let (mut a, host) = stage();
    a.page = Page::Chat;
    let turn = a.current().turn;
    let row = a.current().docs[1].attempt.as_ref().unwrap().agents[1].clone();
    assert!(a.current().may_stop(turn, &row));
    // What a command has started is nobody's to end.
    let mut apart = row.clone();
    apart.outside = true;
    assert!(!a.current().may_stop(turn, &apart));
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

fn with_chores(mut v: Value, rows: Value) -> Value {
    v["chores"] = rows;
    v
}
fn sees(a: &App, words: &str) -> bool {
    let all = crate::testing::Window::new().texts(a);
    all.iter().any(|t| t.contains(words))
}
#[test]
fn the_commands_there_are_seen_and_ended_from_here() {
    let (mut a, host) = stage();
    a.page = Page::Chat;
    assert!(!sees(&a, "Arkada"));
    let row =
        |id: &str, title: &str, age: u64| json!({"id":id,"title":title,"age":age,"ends":true});
    let one = row("00000000000000aa", "npm run dev", 125);
    // While the answer is written, and after it.
    host.says(json!({"revision":2,"active":true}));
    let live = poll(2, true, "Yan", "", &[]);
    host.says(with_chores(live, json!([one, {"id":"x"}, {"title":"y"}])));
    says(&mut a, "Bir de bu");
    assert!(a.current().busy);
    assert!(sees(&a, "Arkada çalışıyor: npm run dev") && sees(&a, "2 dakikadır"));
    let since = a.current().chores()[0].since;
    host.says(with_chores(
        poll(2, false, "", "works", &[]),
        json!([row("00000000000000aa", "npm run dev", 125)]),
    ));
    a.tab().ssh.as_mut().unwrap().offset = 0;
    pulse(&mut a);
    assert!(!a.current().busy && sees(&a, "Arkada çalışıyor: npm run dev"));
    assert_eq!(
        a.current().chores()[0].since,
        since,
        "its time does not jump"
    );
    host.asked();
    let _ = a.update(crate::chores::Act::Show.into());
    let task = a.chore_act(crate::chores::Act::End("00000000000000aa".into()));
    settle(&mut a, task);
    // It has run for two minutes, so the user is asked first.
    assert!(host.asked().is_empty() && sees(&a, "Durdurulsun mu?"));
    let task = a.chore_act(crate::chores::Act::EndNow("00000000000000aa".into()));
    settle(&mut a, task);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["op"], &asked[0]["chore"]),
        (&json!("end-agent"), &json!("00000000000000aa"))
    );
    assert!(sees(&a, "Durduruluyor…"));
    host.says(poll(2, false, "", "works", &[]));
    pulse(&mut a);
    assert!(!sees(&a, "Arkada"));
}
#[test]
fn a_command_there_is_shown_with_what_it_prints() {
    let (mut a, host) = stage();
    a.page = Page::Chat;
    let rows = json!([{"id":"00000000000000aa","title":"Sunucu","age":1,"ends":true}]);
    // One answer for both questions, for the list and for the output.
    let mut all = with_chores(poll(1, false, "", "works", &[]), rows);
    all["command"] = json!("cd web\nnpm run dev");
    all["printed"] = json!("hazır");
    host.says(all.clone());
    pulse(&mut a);
    host.asked();
    let _ = a.update(crate::chores::Act::Look("00000000000000aa".into()).into());
    (0..3).for_each(|_| host.says(all.clone()));
    pulse(&mut a);
    let asked = host.asked();
    let log = asked.iter().find(|v| v["op"] == "chore-log-v1").unwrap();
    assert_eq!(log["chore"], "00000000000000aa");
    assert!(sees(&a, "npm run dev") && sees(&a, "hazır"));
    // The page of a server comes with the list, or with what it prints.
    let _ = a.update(crate::chores::Act::Leave.into());
    assert!(!sees(&a, "Aç · localhost"));
    let page = "http://localhost:5173/";
    let rows = json!([{"id":"00000000000000aa","title":"Sunucu","age":2,"ends":true,"page":page}]);
    a.tab().left_there(&json!({"chores":rows}));
    assert!(sees(&a, "Aç · localhost:5173"));
    let _ = a.update(crate::chores::Act::Look("00000000000000aa".into()).into());
    let serial = a.current().chore_serial();
    let told = json!({"command":"cd web\nnpm run dev","printed":"http://localhost:8080"});
    let tab = a.current().id;
    a.chore_told(tab, serial, Ok(told));
    assert!(
        sees(&a, "Aç · localhost:5173"),
        "a visitor can write into its log"
    );
    // The list alone does not tell the command, and takes nothing back.
    let rows = json!([{"id":"00000000000000aa","title":"Sunucu","age":2,"ends":true}]);
    let v = json!({"chores":rows});
    a.tab().left_there(&v);
    assert!(sees(&a, "npm run dev"));
}
#[test]
fn an_older_program_there_cannot_show_an_output() {
    let (mut a, host) = stage();
    a.page = Page::Chat;
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|f| f != "chore-log-v1");
    let rows = json!([{"id":"00000000000000aa","title":"Sunucu","age":1,"ends":true}]);
    host.says(with_chores(poll(1, false, "", "works", &[]), rows));
    pulse(&mut a);
    let _ = a.update(crate::chores::Act::Look("00000000000000aa".into()).into());
    host.asked();
    pulse(&mut a);
    assert!(host.asked().iter().all(|v| v["op"] != "chore-log-v1"));
    assert!(sees(&a, "Oradaki sürümü güncelleyince"));
}
#[test]
fn nothing_is_said_of_commands_behind_a_lost_connection() {
    let (mut a, host) = stage();
    let rows = json!([{"id":"00000000000000aa","title":"npm run dev","age":1,"ends":true}]);
    host.says(with_chores(poll(1, false, "", "works", &[]), rows));
    pulse(&mut a);
    assert_eq!(a.current().chores().len(), 1);
    a.ssh.links.values().next().unwrap().pipe.close();
    pulse(&mut a);
    assert!(a.current().chores().is_empty());
}
#[test]
fn closing_a_chat_ends_what_works_there_even_in_a_session_of_its_own() {
    for own in [false, true] {
        let (mut a, host) = stage();
        let s = a.tab().ssh.as_mut().unwrap();
        s.delivery.issue(&mut json!({"op":"send"}), own).unwrap();
        let rows = json!([{"id":"00000000000000aa","title":"npm run dev","age":1,"ends":true}]);
        host.says(with_chores(poll(1, false, "", "works", &[]), rows));
        pulse(&mut a);
        host.asked();
        let id = a.current().id;
        let task = a.update(Msg::Close(id));
        settle(&mut a, task);
        assert!(a.asks_stop() && asked(&host).is_empty());
        assert!(sees(&a, "arkada bıraktığı komutlar durur"));
        a.look_long();
        let task = a.answered(true);
        settle(&mut a, task);
        assert!(a.tabs.iter().all(|t| t.id != id));
        // The end of the connection does not end a session of its own.
        let ends: &[&str] = if own {
            &["cancel", "release"]
        } else {
            &["release"]
        };
        let asked = asked(&host);
        assert!(
            asked.starts_with(&ends.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>()),
            "{own}: {asked:?}"
        );
    }
}

/// Something of an answer with full access goes on there.
fn freed(conn: Connection) -> (App, Host) {
    let (mut a, host) = stage();
    a.ssh_offers(&["claude", "codex", "agy"]);
    let t = a.tab();
    t.chat.connection = conn;
    (t.chat.mode, t.rights.mode) = (Mode::Full, Mode::Full);
    t.ssh.as_mut().unwrap().sent_mode = Mode::Full;
    (a, host)
}
fn picks(a: &mut App, mode: Mode) {
    let task = a.update(crate::composer::modes::Act::Pick(mode).into());
    settle(a, task)
}
fn shows(a: &App, words: &str) -> bool {
    let texts = crate::testing::Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}
const AGY: Connection = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);

#[test]
fn full_access_that_is_taken_back_after_the_answer_is_taken_back_there() {
    for conn in [AGY, Connection::Claude] {
        let (mut a, host) = freed(conn);
        host.says(json!({"rights":"provider"}));
        picks(&mut a, Mode::Provider);
        let sent = host.asked();
        assert_eq!(
            (&sent[0]["op"], &sent[0]["mode"]),
            (&json!("modes"), &json!("provider"))
        );
        assert!(shows(&a, "Kendi ayarların") && !shows(&a, "Tam yetki"));
        // Nothing more has to be told, and the host hears the mode once more.
        let with = |mut v: Value| {
            v["rights"] = json!("provider");
            v
        };
        host.says(with(poll(1, false, "", "speaks", &[(1, DONE), (2, DONE)])));
        host.says(json!({"revision":2,"active":true,"rights":"provider"}));
        host.says(with(poll(2, true, "Bitti", "", &[])));
        pulse(&mut a);
        let sent = host.asked();
        let ops: Vec<_> = sent.iter().map(|v| get(v, "op")).collect();
        assert_eq!(ops, ["poll", "listen", "poll"]);
        assert_eq!(sent[1]["mode"], "provider");
        assert!(a.current().busy && !shows(&a, "Tam yetki"));
        // Another window with the chat has picked something else.
        let mut other = poll(2, true, "", "", &[]);
        (other["rights"], other["reply"]["offset"]) = (json!("full"), json!(5));
        host.says(other);
        pulse(&mut a);
        assert_eq!(asked(&host), ["poll"], "it is not taken back from here");
        assert!(shows(&a, "Tam yetki"));
    }
}

/// While an answer is streaming, its mode can be changed and the status
/// line below the message box shows any reason the host gives for refusing.
fn answering_in(conn: Connection, mode: Mode) -> (App, Host) {
    let (mut a, host) = stage();
    a.ssh_offers(&["claude", "agy"]);
    let t = a.tab();
    t.chat.connection = conn;
    (t.chat.mode, t.rights.mode) = (mode, mode);
    (t.busy, t.response) = (true, Some(t.docs.len() - 1));
    (a, host)
}

fn poll_mode(a: &mut App, host: &Host, rights: Mode, reported: Option<&str>) {
    let s = a.current().ssh.as_ref().unwrap();
    let mut frame = poll(s.revision, true, "", "", &[]);
    frame["reply"]["offset"] = json!(s.offset);
    frame["rights"] = json!(rights.name());
    if let Some(mode) = reported {
        frame["mode"] = json!(mode);
    }
    host.says(frame);
    pulse(a);
    assert_eq!(asked(host), ["poll"]);
}

#[test]
fn a_refused_mode_change_shows_the_retained_mode_and_reason_until_retried() {
    for (conn, before, picked) in [
        (Connection::Claude, Mode::Ask, Mode::Edits),
        (Connection::Claude, Mode::Edits, Mode::Ask),
        (AGY, Mode::Provider, Mode::Full),
    ] {
        let (mut a, host) = answering_in(conn, before);
        let change = |a: &mut App| {
            picks(a, picked);
            if picked == Mode::Full {
                assert!(a.asks_full());
                let task = a.update(crate::composer::modes::Act::Full(true).into());
                settle(a, task);
            }
        };
        host.says(json!({"fails":"Oturum değişti."}));
        change(&mut a);
        assert_eq!(asked(&host), ["modes"]);
        assert_eq!(
            (a.current().chat.mode, a.current().rights.mode),
            (before, picked)
        );
        let texts = crate::testing::Window::new().texts(&a);
        assert!(texts.iter().any(|v| v == before.label()), "{texts:?}");
        assert!(!texts.iter().any(|v| v == picked.label()), "{texts:?}");
        assert!(shows(&a, "Oturum değişti."));
        assert!(a.tab().mode_request().is_none());
        host.says(json!({"rights":picked.name()}));
        change(&mut a);
        assert_eq!(asked(&host), ["modes"]);
        assert_eq!(a.current().chat.mode, picked);
        assert!(!shows(&a, "Oturum değişti."));
    }
}

#[test]
fn a_refused_mode_change_does_not_override_a_later_choice_or_turn() {
    for another_turn in [false, true] {
        let (mut a, host) = answering_in(Connection::Claude, Mode::Ask);
        host.says(json!({"fails":"Oturum değişti."}));
        let task = a.update(crate::composer::modes::Act::Pick(Mode::Edits).into());
        if another_turn {
            settle(&mut a, task);
            a.tab().turn += 1;
        } else {
            picks(&mut a, Mode::Ask);
            settle(&mut a, task);
        }
        assert_eq!(asked(&host), ["modes"]);
        assert!(!shows(&a, "Oturum değişti."));
    }
}

#[test]
fn a_refused_mode_change_yields_to_the_hosts_current_mode() {
    let (mut a, host) = answering_in(Connection::Claude, Mode::Edits);
    host.says(json!({"fails":"Oturum değişti."}));
    picks(&mut a, Mode::Ask);
    assert_eq!(asked(&host), ["modes"]);
    assert!(shows(&a, "Oturum değişti."));
    // Another window changed the same chat while this one was waiting.
    // The provider can still report that the previous mode is in force.
    for reported in [None, Some(Mode::Edits), Some(Mode::Ask)] {
        poll_mode(&mut a, &host, Mode::Ask, reported.map(Mode::name));
        let real = reported.unwrap_or(Mode::Ask);
        let texts = crate::testing::Window::new().texts(&a);
        assert!(texts.iter().any(|s| s == real.label()), "{texts:?}");
        assert_eq!(shows(&a, "Oturum değişti."), real != Mode::Ask);
    }
}

#[test]
fn a_mode_change_in_another_window_shows_what_the_provider_applied() {
    let (mut a, host) = answering_in(Connection::Claude, Mode::Edits);
    for (reported, label) in [
        ("edits", Mode::Edits.label()),
        ("?", "Asistanın modu"),
        ("ask", Mode::Ask.label()),
    ] {
        poll_mode(&mut a, &host, Mode::Ask, Some(reported));
        let texts = crate::testing::Window::new().texts(&a);
        assert!(texts.iter().any(|s| s == label), "{texts:?}");
        assert_eq!(a.current().rights.mode, Mode::Edits);
    }
}

#[test]
fn a_mode_that_the_host_does_not_take_is_not_claimed() {
    // An older host, one that goes on with an older program for this chat, and Codex.
    for (conn, rules, tries) in [
        (AGY, false, vec![]),
        (AGY, true, vec!["modes"]),
        (Connection::Codex, true, vec![]),
    ] {
        let (mut a, host) = freed(conn);
        if !rules {
            let word = huddlemux_core::remote::bridge::RULES;
            let links = a.ssh.links.values_mut();
            links.for_each(|link| link.features.retain(|w| w != word));
            a.far_names()
        }
        if !tries.is_empty() {
            host.says(json!({"fails":"Oturum değişti."}));
        }
        picks(&mut a, Mode::Provider);
        assert_eq!(asked(&host), tries);
        assert!(shows(&a, "Şu an “Tam yetki” sürüyor"));
        // It is not asked again and again.
        host.says(poll(1, false, "", "works", &[(1, DONE), (2, LIVE)]));
        pulse(&mut a);
        assert_eq!(asked(&host), ["poll"]);
        // An agent can be held back as soon as it goes on by itself.
        host.says(poll(1, false, "", "speaks", &[(1, DONE), (2, DONE)]));
        host.says(json!({"revision":2,"active":true}));
        host.says(poll(2, true, "Bitti", "", &[]));
        if conn == AGY {
            host.says(json!({}));
        }
        pulse(&mut a);
        let mut sent = vec!["poll", "listen", "poll"];
        sent.extend((conn == AGY).then_some("modes"));
        assert_eq!(asked(&host), sent);
        assert_eq!(shows(&a, "Tam yetki"), conn != AGY);
        // The host goes back to what the last message brought.
        let mut end = poll(2, false, "", "works", &[(1, DONE), (2, LIVE)]);
        end["reply"]["offset"] = json!(5);
        host.says(end);
        if !tries.is_empty() {
            host.says(json!({"fails":"Oturum değişti."}));
        }
        pulse(&mut a);
        assert!(!a.current().busy && shows(&a, "Şu an “Tam yetki” sürüyor"));
    }
}

#[test]
fn a_message_that_is_refused_takes_no_full_access_back() {
    let (mut a, host) = freed(Connection::Codex);
    picks(&mut a, Mode::Ask);
    host.says(json!({"fails":"Oturum kullanımda."}));
    says(&mut a, "Bir de bu");
    assert_eq!(asked(&host), ["send"]);
    assert!(!a.current().busy && shows(&a, "Şu an “Tam yetki” sürüyor"));
}

/// The host decides that when the message comes: something of an earlier answer may still work
/// in its own process, and the next one is answered there as well.
#[test]
fn the_host_says_whether_an_answer_goes_on_without_this_computer() {
    for (wanted, told, needed) in [
        (true, Some(false), true),
        (true, Some(true), false),
        (false, Some(true), false),
        // An older host does not say it.
        (true, None, false),
        (false, None, true),
    ] {
        let (mut a, _host) = app(true);
        let link = a.ssh_link().unwrap().generation;
        let t = a.tab();
        (t.busy, t.turn) = (true, t.turn + 1);
        let (id, turn) = (t.id, t.turn);
        let s = t.ssh.as_mut().unwrap();
        let mut ask = json!({"op":"send"});
        s.delivery.issue(&mut ask, wanted).unwrap();
        let mut reply = json!({
            "_key":s.key,"revision":s.revision + 1,"active":true,
            "delivery_id":ask["delivery_id"],"delivery":"received"
        });
        if let Some(told) = told {
            reply["persistent"] = json!(told)
        }
        let (space, before) = (s.space.clone(), s.revision);
        let reply = Ok((s.seq + 1, reply));
        let _ = a.ssh_reply(link, &space, id, turn, Op::Run, reply);
        let t = a.current();
        assert!(t.busy && t.error.is_empty(), "{}", t.error);
        let s = t.ssh.as_ref().unwrap();
        assert_eq!(s.revision, before + 1, "the reply was taken");
        let case = (wanted, told);
        assert_eq!(s.needs_connection(), needed, "{case:?}");
        assert_eq!(s.delivery.live_ticket().is_none(), needed, "{case:?}");
    }
}
#[test]
fn what_could_come_next_is_asked_for_and_read_after_the_answer() {
    use huddlemux_core::{connection::Connection, remote::bridge::NEXT};
    let stage = |knows: bool| {
        let (mut a, host) = app(true);
        if knows {
            let link = a.ssh.links.values_mut().next().unwrap();
            link.features.push(NEXT.into())
        }
        a.tab().docs.clear();
        a.tab().chat.connection = Connection::Claude;
        host.says(json!({"revision":1,"active":true}));
        host.says(poll(1, false, "Bitti", "", &[]));
        says(&mut a, "Düzelt");
        assert!(!a.current().busy);
        (a, host)
    };
    let (mut a, host) = stage(true);
    assert_eq!(host.asked()[0]["suggests"], true);
    assert!(a.next_words().is_none());
    // The assistant thinks of it a moment later, and the chat is asked for nothing more then.
    let mut told = poll(1, false, "Bitti", "", &[]);
    told["next"] = json!("Testleri çalıştır");
    host.says(told);
    pulse(&mut a);
    assert_eq!(a.next_words(), Some("Testleri çalıştır"));
    host.asked();
    pulse(&mut a);
    assert!(!asked(&host).contains(&"poll".to_owned()));
    // Without it the chat goes on as it was, also when the host can say nothing.
    let (mut a, host) = stage(true);
    host.asked();
    host.says(json!({"fails":"Sohbet yok."}));
    pulse(&mut a);
    assert!(asked(&host).contains(&"poll".to_owned()));
    assert!(a.current().error.is_empty() && !a.current().hopes());
    // An older host is not asked.
    let (mut a, host) = stage(false);
    assert!(host.asked()[0]["suggests"].is_null());
    pulse(&mut a);
    assert!(!asked(&host).contains(&"poll".to_owned()));
}

const BUILD: &str = "00000000000000aa";
/// A chat whose answer is there and has left a command running, in a process that needs no
/// connection.
fn builds() -> (App, Host) {
    builds_beside(json!([]))
}
/// A run of Codex that a script over there has started. It ends neither with the answer nor
/// with the assistant.
fn scripted() -> Value {
    json!([{"number":1,"title":"Harita","status":LIVE,"ms":10,"by":"codex","outside":true}])
}
/// The same while these agents work there.
fn builds_beside(crew: Value) -> (App, Host) {
    let (mut a, host) = app(true);
    a.tab().docs.clear();
    let link = a.ssh.links.values_mut().next().unwrap();
    link.write = true;
    let more = [lasting::RUNS, "delivery-v1"].map(String::from);
    link.features.extend(more);
    host.says(json!({"revision":1,"active":true}));
    let row = json!([{"id":BUILD,"title":"cargo build","age":90,"ends":true}]);
    let mut told = with_chores(poll(1, false, "Derliyorum.", "works", &[]), row);
    told["agents"] = crew;
    host.says(told);
    says(&mut a, "Derle");
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    assert!(!t.busy && t.chores().len() == 1 && s.delivery.live_ticket().is_some());
    assert!(!s.uncertain && s.offset == "Derliyorum.".len());
    (a, host)
}
/// The connection breaks and comes back. `attach` is the answer of the host when the chat asks
/// for its process again. Gives what the host was asked since then.
fn breaks(a: &mut App, attach: Result<Value, String>) -> Host {
    breaks_with(a, attach, &[(true, "Derle"), (false, "Derliyorum.")])
}
/// The same. `log` is what stands there when it is back.
fn breaks_with(a: &mut App, attach: Result<Value, String>, log: &[(bool, &str)]) -> Host {
    let old = a.ssh_link().unwrap();
    let (profile, dir) = (old.profile.clone(), old.dir.clone());
    old.pipe.close();
    pulse(a);
    let t = a.current();
    assert!(t.ssh.as_ref().unwrap().lost && t.chores().is_empty());
    let space = t.ssh.as_ref().unwrap().space.clone();
    let root = space.rsplit('#').next().unwrap().to_owned();
    a.ssh.granted.insert(space);
    a.ssh.abort();
    a.ssh.form = profile;
    a.ssh.automatic = true;
    let host = Host::default();
    let heard = host.clone();
    let row = json!([{"id":BUILD,"title":"cargo build","age":120,"ends":true}]);
    let told = with_chores(poll(1, false, "", "works", &[]), row);
    let line = |(user, text): &(bool, &str)| json!({"user":user,"text":text,"at":1_797_752_400});
    let lines: Vec<_> = log.iter().map(line).collect();
    let page = json!({"v":1,"writable":true,"sessions":[],"messages":lines,"older":"",
        "revision":0,"active":false,"delta":"","offset":0,"notice":"","follow":true,"page":true});
    a.ssh.candidate = Some(Pipe::to(move |v| {
        heard.hears(&v);
        match v["op"].as_str() {
            Some("grant") => Ok(json!({"write":true})),
            Some("attach") => attach.clone(),
            Some("read") => Ok(page.clone()),
            Some("poll") => {
                let mut told = told.clone();
                let all = "Derliyorum.";
                let from = v["offset"].as_u64().unwrap() as usize;
                told["reply"]["delta"] = json!(all[from..]);
                told["reply"]["offset"] = json!(all.len());
                Ok(told)
            }
            _ => Ok(json!({})),
        }
    }));
    let features = ["follow", lasting::RUNS, "delivery-v1", OWN_TURNS];
    a.ssh.hello = json!({"version":"0.23.6","features":features,
        "projects":[{"id":root,"dir":dir}]});
    let row = json!({"key":3,"session":"terminal","provider":"claude","title":"Derle"});
    let claude = json!([{"bin":"claude","installed":true}]);
    let data = json!({"dir":dir,"providers":claude,"list":{"sessions":[row]}});
    let task = a.ssh_event(Ui::Selected(a.ssh.generation, root, Ok(data)));
    settle(a, task);
    host
}
#[test]
fn a_command_there_is_still_seen_after_a_short_break() {
    let (mut a, _) = builds();
    a.tab().fresh = false;
    let attached = json!({"key":9,"revision":1,"session":"terminal","provider":"claude",
        "active":true,"queue":{"version":"v1","serial":0,"paused":false,"rows":[]}});
    let host = breaks(&mut a, Ok(attached));
    for _ in 0..3 {
        pulse(&mut a)
    }
    let t = a.current();
    let words = t.standing(a.ink()).unwrap().words;
    assert_eq!(words, "1 komut arkada çalışıyor");
    assert!(t.works(), "closing it asks first");
    let s = t.ssh.as_ref().unwrap();
    assert!(!t.busy && !t.loading && !s.uncertain && !s.reattach);
    assert_eq!((s.key, &*t.error), (9, ""));
    // The answer stands as it was, and is no news.
    let last = t.docs.last().unwrap();
    assert_eq!((t.docs.len(), &*last.raw), (2, "Derliyorum."));
    assert!(!t.fresh);
    let asked = asked(&host);
    let times = |op: &str| asked.iter().filter(|a| *a == op).count();
    assert_eq!((times("read"), times("attach"), times("send")), (1, 1, 0));
    // It can be ended from here as before.
    let task = a.chore_act(crate::chores::Act::EndNow(BUILD.into()));
    settle(&mut a, task);
    let ends = host.asked();
    assert!(ends.iter().any(|v| v["chore"] == BUILD && v["key"] == 9));
}
#[test]
fn a_run_of_a_script_brings_no_answer_back_after_a_short_break() {
    let (mut a, _) = builds_beside(scripted());
    assert!(a.current().crew_goes_on());
    a.tab().fresh = false;
    let attached = json!({"key":9,"revision":1,"session":"terminal","provider":"claude",
        "active":true,"queue":{"version":"v1","serial":0,"paused":false,"rows":[]}});
    let host = breaks(&mut a, Ok(attached));
    for _ in 0..3 {
        pulse(&mut a)
    }
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    assert!(!t.busy && !t.loading && !s.uncertain && !s.reattach);
    assert_eq!((s.key, &*t.error, t.fresh), (9, "", false));
    let last = t.docs.last().unwrap();
    assert_eq!((t.docs.len(), &*last.raw), (2, "Derliyorum."));
    let asked = asked(&host);
    let times = |op: &str| asked.iter().filter(|a| *a == op).count();
    assert_eq!((times("read"), times("attach"), times("send")), (1, 1, 0));
}
#[test]
fn a_cancelled_answer_is_not_in_doubt_because_a_script_goes_on() {
    let (mut a, _) = builds_beside(scripted());
    let t = a.tab();
    let s = t.ssh.as_mut().unwrap();
    // Nothing of the assistant itself works any more.
    s.beside = Beside::Nothing;
    let (id, turn, space) = (t.id, t.turn, s.space.clone());
    let ticket = s.delivery.live_ticket().unwrap().to_owned();
    let link = a.ssh_link().unwrap();
    let generation = link.generation;
    link.pipe.close();
    pulse(&mut a);
    let s = a.tab().ssh.as_mut().unwrap();
    assert!(s.lost && !s.uncertain);
    s.lost = false;
    let receipt = json!({"provider":"claude","session":"terminal","delivery_id":ticket,
        "delivery":"accepted","state":"cancelled"});
    let _ = a.ssh_reply(generation, &space, id, turn, Op::Receipt, Ok((9, receipt)));
    let t = a.current();
    assert!(!t.ssh.as_ref().unwrap().uncertain && t.notice.is_empty());
}
#[test]
fn a_chat_whose_command_ended_during_the_break_is_read_again() {
    let (mut a, _) = builds();
    let host = breaks(&mut a, Err("Bu istek eskidi.".into()));
    // Which answer comes first decides how soon the chat asks for its process.
    for _ in 0..3 {
        pulse(&mut a)
    }
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    assert!(!t.loading && !s.uncertain && !s.reattach && !t.works());
    assert_eq!(s.key, 3);
    let once = asked(&host);
    let times = |op: &str| once.iter().filter(|a| *a == op).count();
    assert!(times("read") > 0, "{once:?}");
    assert_eq!((times("attach"), times("send")), (1, 0), "{once:?}");
    // It is not asked for again.
    for _ in 0..3 {
        pulse(&mut a)
    }
    assert!(!asked(&host).contains(&"attach".into()));
}
#[test]
fn an_answer_that_nobody_heard_during_the_break_stands_in_the_chat() {
    let (mut a, _) = builds();
    let attached = json!({"key":9,"revision":1,"session":"terminal","provider":"claude",
        "active":true,"queue":{"version":"v1","serial":0,"paused":false,"rows":[]}});
    // The build ended, the assistant spoke of it, and a server still runs there.
    let log = [
        (true, "Derle"),
        (false, "Derliyorum."),
        (false, "Derleme bitti."),
    ];
    let host = breaks_with(&mut a, Ok(attached), &log);
    for _ in 0..3 {
        pulse(&mut a)
    }
    let t = a.current();
    let all: String = t.docs.iter().map(|d| d.raw.as_str()).collect();
    assert_eq!(all.matches("Derleme bitti.").count(), 1, "{all}");
    assert_eq!(all.matches("Derliyorum.").count(), 1, "{all}");
    assert!(!t.loading && !t.busy && t.error.is_empty());
    // It may still wait for somebody who listens, and would be told twice then.
    let s = t.ssh.as_ref().unwrap();
    assert!(!s.reattach && s.key == 3 && !t.works());
    let early = asked(&host);
    assert!(!early.contains(&"attach".into()) && !early.contains(&"send".into()));
    // Later the server is there again, and nothing is said once more.
    let left = a.tab().ssh.as_mut().unwrap().left.as_mut().unwrap();
    left.grew = Some(Instant::now().checked_sub(UNHEARD).unwrap());
    for _ in 0..3 {
        pulse(&mut a)
    }
    let t = a.current();
    let all: String = t.docs.iter().map(|d| d.raw.as_str()).collect();
    assert_eq!(all, "DerleDerliyorum.Derleme bitti.");
    let words = t.standing(a.ink()).unwrap().words;
    assert!(t.works() && words.contains("1 komut"), "{words}");
    assert_eq!((t.ssh.as_ref().unwrap().key, t.loading), (9, false));
}

#[test]
fn audit_revoke_while_full_in_flight() {
    use crate::composer::modes::Act;
    let (mut a, host) = stage();
    a.ssh_offers(&["agy"]);
    a.tab().chat.connection = AGY;
    a.tab().busy = true;
    assert_eq!(a.current().chat.mode, Mode::Provider);
    let _ = a.update(Act::Pick(Mode::Full).into());
    let sent = a.update(Act::Full(true).into());
    host.says(json!({"rights":"full"}));
    host.says(json!({"rights":"provider"}));
    // Delay dispatching the first reply until after the user revokes full access.
    let replies = crate::testing::answers(sent);
    picks(&mut a, Mode::Provider);
    for m in replies {
        if matches!(m, Msg::Ssh(_)) {
            let next = a.update(m);
            settle(&mut a, next);
        }
    }
    let modes: Vec<_> = host
        .asked()
        .into_iter()
        .filter(|v| v["op"] == "modes")
        .map(|v| get(&v, "mode"))
        .collect();
    assert_eq!(a.current().rights.mode, Mode::Provider);
    assert_eq!(modes, ["full", "provider"]);
}
