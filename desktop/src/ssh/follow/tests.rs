use super::*;
use crate::testing;
use huddlemux_core::actions::{Action, Approval};
use iced::widget::text_editor::Content;
use std::sync::Mutex;

/// What the other computer was asked, and what it answers next.
#[derive(Clone, Default)]
pub(in crate::ssh) struct Host(Arc<Mutex<(Vec<Value>, Vec<Value>)>>);
impl Host {
    pub(in crate::ssh) fn says(&self, v: Value) {
        self.0.lock().unwrap().1.push(v)
    }
    pub(in crate::ssh) fn asked(&self) -> Vec<Value> {
        std::mem::take(&mut self.0.lock().unwrap().0)
    }
    /// For a computer that answers by itself.
    pub(in crate::ssh) fn hears(&self, v: &Value) {
        self.0.lock().unwrap().0.push(v.clone())
    }
}
/// The messages of a minute ago, by the clock over there.
fn page(texts: &[(bool, &str)], now: i64) -> Value {
    let message = |(user, text): &(bool, &str)| json!({"user":user,"text":text,"at":now - 60});
    let messages: Vec<_> = texts.iter().map(message).collect();
    json!({
        "v":1,"writable":false,"sessions":[],"messages":messages,"older":"","revision":0,
        "active":false,"delta":"","offset":0,"notice":""
    })
}
/// The history of a chat, from a program that can follow it.
fn history(texts: &[(bool, &str)]) -> Value {
    let mut reply = page(texts, time::now());
    (reply["follow"], reply["page"]) = (json!(true), json!(true));
    reply
}
pub(in crate::ssh) fn told(state: &str, texts: &[(bool, &str)]) -> Value {
    // Its clock is an hour ahead.
    let now = time::now() + 3600;
    json!({"reply":page(texts, now),"state":state,"last":now - 5,"now":now})
}
pub(in crate::ssh) fn agent(status: &str) -> Value {
    json!([{"number":1,"role":"Explore","title":"Kargo paketi","status":status,"ms":4000}])
}
/// A chat of another computer whose history was read.
pub(in crate::ssh) fn app(follows: bool) -> (App, Host) {
    let (mut a, _) = App::new();
    a.far("Ofis", std::env::temp_dir());
    let host = Host::default();
    let peer = host.clone();
    let link = a.ssh.links.values_mut().next().unwrap();
    link.pipe = Pipe::to(move |v| {
        // What a long chat began with is looked for at any time (goal.rs). That is not one
        // of the questions that a test has an answer for.
        if v["op"] == "read" && v["before"].as_str().is_some_and(near_the_start) {
            return Ok(page(&[], 0));
        }
        // Neither is what the answers of such a chat have changed, nor where it stands.
        let turns = v["op"] == huddlemux_core::remote::bridge::turns::FEATURE;
        if turns || crate::ssh::stub::asks_place(&v) {
            return Ok(json!({}));
        }
        let mut both = peer.0.lock().unwrap();
        both.0.push(v.clone());
        match both.1.is_empty() {
            true => Ok(json!({})),
            false => {
                let v = both.1.remove(0);
                v["fails"].as_str().map_or(Ok(v.clone()), |e| Err(e.into()))
            }
        }
    });
    if !follows {
        link.follow = There::Old(false)
    }
    a.page = Page::Chat;
    let t = a.tab();
    t.chat.id = Some("terminal".into());
    t.ssh.as_mut().unwrap().key = 7;
    let mut old = history(&[(true, "Eski"), (false, "Eski yanıt")]);
    if !follows {
        old["follow"].take();
    }
    host.says(old);
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    assert_eq!(host.asked()[0]["follow"], true);
    (a, host)
}
fn near_the_start(place: &str) -> bool {
    let rooms = huddlemux_core::archive::goal::ROOMS;
    rooms.iter().any(|room| place == format!("{room}.0"))
}
/// Runs what was asked until its answer was taken.
pub(in crate::ssh) fn settle(a: &mut App, task: Task<Msg>) {
    testing::run(a, task, |msg| matches!(msg, Msg::Ssh(_)));
}
/// A second goes by.
pub(in crate::ssh) fn pulse(a: &mut App) {
    if let Some(s) = &mut a.tab().ssh {
        s.follow.asked = None
    }
    let task = a.ssh_pulse();
    settle(a, task)
}
fn texts(a: &App) -> Vec<(bool, &str)> {
    let docs = a.current().docs.iter();
    docs.map(|d| (d.user, d.raw.as_str())).collect()
}

#[test]
fn a_terminal_of_another_computer_is_seen_while_it_works() {
    let (mut a, host) = app(true);
    let mut news = told("runs", &[(true, "Yeni"), (false, "Bakıyorum.")]);
    news["agents"] = agent("Çalışıyor");
    host.says(news);
    pulse(&mut a);
    assert_eq!(host.asked()[0]["op"], "follow");
    assert_eq!(texts(&a)[2..], [(true, "Yeni"), (false, "Bakıyorum.")]);
    let t = a.current();
    assert!(t.runs_there() && !t.busy && !t.works());
    let turn = t.live().unwrap();
    assert_eq!(turn.agents[0].title, "Kargo paketi");
    // Its time is told by the clock of this computer.
    assert!((60..70).contains(&turn.seconds()));

    // The turn ends, and the sub-agent goes on. Nobody asks for a turn of Ortak.
    host.says(told("done", &[(false, "Biri sürüyor.")]));
    pulse(&mut a);
    assert!(!a.current().runs_there() && a.current().crew_works());
    host.says(json!({"agents":agent("Tamamlandı")}));
    pulse(&mut a);
    assert!(!a.current().crew_works());
    assert!(host.asked().iter().all(|v| v["op"] == "follow"));
    assert_eq!(
        texts(&a).last(),
        Some(&(false, "Bakıyorum.\n\nBiri sürüyor."))
    );

    // A log that was written anew is read again.
    host.says(json!({"anew":true}));
    host.says(history(&[(true, "Başka")]));
    pulse(&mut a);
    assert_eq!(texts(&a), [(true, "Başka")]);
}

#[test]
fn it_is_asked_seldom_and_never_beside_something_else() {
    let (mut a, host) = app(true);
    pulse(&mut a);
    assert_eq!(host.asked().len(), 1);
    let due = |a: &mut App| !a.ssh_due().is_empty();
    assert!(!due(&mut a), "it was asked just now");
    let watch = |a: &mut App| {
        let s = a.tab().ssh.as_mut().unwrap();
        s.follow.waits = false;
        s.follow.asked = Instant::now().checked_sub(Duration::from_secs(1));
    };
    watch(&mut a);
    assert!(due(&mut a));
    watch(&mut a);
    a.tab().ssh.as_mut().unwrap().follow.calm = CALM;
    assert!(!due(&mut a), "nothing has happened for a while");
    a.tab().ssh.as_mut().unwrap().follow.calm = 0;
    a.page = Page::Settings;
    assert!(!due(&mut a));
    a.page = Page::Chat;
    let link = a.ssh.links.values().next().unwrap().pipe.clone();
    assert!(!due(&mut a), "another answer is on its way");
    drop(link);
    a.tab().busy = true;
    assert!(!due(&mut a));
    a.tab().busy = false;
    assert!(due(&mut a));
}

#[test]
fn news_wait_for_the_answers_that_are_on_their_way() {
    let (mut a, _) = app(true);
    let id = a.current().id;
    let other = a.ssh.links.values().next().unwrap().pipe.clone();
    let _ = a.ssh_seen(id, Ok(told("runs", &[(true, "Yeni")])));
    assert_eq!(texts(&a).len(), 2);
    drop(other);
    let _ = a.ssh_take(id);
    assert_eq!(texts(&a)[2..], [(true, "Yeni"), (false, "")]);
}

#[test]
fn after_a_turn_of_ortak_the_log_is_followed_from_its_end() {
    let (mut a, host) = app(true);
    let t = a.tab();
    t.begin_turn("Soru".into(), None, None);
    let turn = t.turn;
    t.attempt().unwrap().end = Some(Instant::now());
    let watch = &mut t.ssh.as_mut().unwrap().follow;
    watch.step_back();
    pulse(&mut a);
    assert!(host.asked().is_empty(), "its end is not on the disk yet");
    a.tab().turn(turn).unwrap().end = Instant::now().checked_sub(SETTLED);
    pulse(&mut a);
    pulse(&mut a);
    let asked = host.asked();
    assert_eq!(
        (&asked[0]["behind"], &asked[1]["behind"]),
        (&json!(true), &json!(false))
    );
}

#[test]
fn an_older_ortak_there_is_named_once_and_never_asked() {
    let (mut a, host) = app(false);
    assert_eq!(a.current().notice, OLD);
    pulse(&mut a);
    assert!(host.asked().is_empty() && a.current().log.is_none());
    a.tab().notice.clear();
    let read = a.ssh_read(a.current().id, false);
    settle(&mut a, read);
    assert!(a.current().notice.is_empty());
}

#[test]
fn a_lost_connection_leaves_nothing_running() {
    let (mut a, host) = app(true);
    let mut news = told("runs", &[(true, "Yeni")]);
    news["agents"] = agent("Çalışıyor");
    host.says(news);
    pulse(&mut a);
    assert!(a.current().runs_there());
    a.ssh.links.values().next().unwrap().pipe.close();
    pulse(&mut a);
    let t = a.current();
    assert!(!t.runs_there() && !t.crew_works());
    let turn = t.docs.last().unwrap().attempt.as_ref().unwrap();
    assert_eq!(turn.agents[0].status, huddlemux_core::agents::Status::Lost);
}

#[test]
fn a_first_turn_does_not_stand_there_twice_after_a_new_connection() {
    let (mut a, host) = app(true);
    let first = told("runs", &[(true, "İlk soru"), (false, "Bakıyorum.")]);
    host.says(json!({"anew":true}));
    host.says(history(&[]));
    pulse(&mut a);
    host.says(first.clone());
    pulse(&mut a);
    let told = [(true, "İlk soru"), (false, "Bakıyorum.")];
    assert_eq!(texts(&a), told);
    a.tab().leave_terminal();
    a.tab().ssh.as_mut().unwrap().follow = Watch::default();
    let read = |a: &mut App, page| {
        host.says(page);
        let read = a.ssh_read(a.current().id, false);
        settle(a, read)
    };
    // The program there has no page of a chat that is not in its list yet.
    let mut none = history(&[]);
    none["page"] = json!(false);
    read(&mut a, none);
    assert_eq!(texts(&a), told);
    // The page holds nothing, for the turn that runs there is the first one.
    read(&mut a, history(&[]));
    assert!(texts(&a).is_empty());
    host.says(first);
    pulse(&mut a);
    assert_eq!(texts(&a), told);
    assert!(a.current().runs_there());
}

#[test]
fn a_long_turn_comes_in_parts_without_waiting() {
    let (mut a, host) = app(true);
    let mut part = told("runs", &[(true, "Uzun iş"), (false, "Bir")]);
    part["more"] = json!(true);
    host.says(part);
    host.says(told("done", &[(false, "İki")]));
    pulse(&mut a);
    assert_eq!(texts(&a)[2..], [(true, "Uzun iş"), (false, "Bir\n\nİki")]);
    assert_eq!(host.asked().len(), 2);
    assert!(!a.current().runs_there());
}

/// A terminal over there works on the chat.
fn working() -> (App, Host) {
    let (mut a, host) = app(true);
    let mut news = told("runs", &[(true, "Yeni"), (false, "Bakıyorum.")]);
    news["agents"] = agent("Çalışıyor");
    host.says(news);
    pulse(&mut a);
    host.asked();
    (a, host)
}

#[test]
fn a_chat_that_is_not_in_view_is_asked_seldom_until_it_rests() {
    let (mut a, host) = working();
    let id = a.current().id;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let other = a.ssh_tab(&space, huddlemux_core::connection::Connection::Claude, None);
    a.active = a.tabs.iter().position(|t| t.id == other).unwrap();
    let away = |a: &mut App, seconds| {
        let t = a.tabs.iter_mut().find(|t| t.id == id).unwrap();
        t.ssh.as_mut().unwrap().follow.asked =
            Instant::now().checked_sub(Duration::from_secs(seconds));
        let task = a.ssh_pulse();
        settle(a, task);
        let t = a.tabs.iter().find(|t| t.id == id).unwrap();
        (t.runs_there(), t.crew_works())
    };
    assert_eq!(away(&mut a, 2), (true, true));
    assert!(host.asked().is_empty());
    let mut end = told("done", &[(false, "Bitti.")]);
    end["agents"] = agent("Tamamlandı");
    host.says(end);
    assert_eq!(away(&mut a, 6), (false, false));
    assert_eq!(host.asked().len(), 1);
    assert_eq!(away(&mut a, 6), (false, false));
    assert!(host.asked().is_empty(), "nothing is expected of it");
}

#[test]
fn a_message_that_is_not_sent_changes_nothing() {
    let (mut a, host) = working();
    let id = a.current().id;
    let now = crate::held::Act::Now(id);
    let write = |a: &mut App, on| a.ssh.links.values_mut().next().unwrap().write = on;
    let stands = |a: &App| {
        let t = a.current();
        let runs = t.runs_there() && t.crew_works() && t.live().is_some();
        let held = t
            .held
            .as_ref()
            .is_some_and(|h| h.message.text == "Bir de şu");
        runs && !t.busy && held && t.draft.text().trim_end() == "Sonraki"
    };
    a.tab().draft = Content::with_text("Bir de şu");
    let _ = a.update(Msg::Send);
    a.tab().draft = Content::with_text("Sonraki");
    write(&mut a, false);
    let _ = a.update(now.clone().into());
    assert!(stands(&a));

    // Something else is on its way when the user insists.
    write(&mut a, true);
    a.tab().ssh.as_mut().unwrap().working = true;
    let _ = a.update(now.into());
    assert!(stands(&a));
    a.tab().ssh.as_mut().unwrap().working = false;
    // Older messages that cannot be read do not end it either.
    a.tab().ssh.as_mut().unwrap().before = "9.0".into();
    let read = a.ssh_read(id, true);
    host.says(json!({"fails":"Okunamadı."}));
    settle(&mut a, read);
    assert!(stands(&a) && !a.current().loading);
    assert_eq!(a.current().error, "Okunamadı.");
}

#[test]
fn a_watch_that_goes_on_is_seen_to_go_on() {
    let (mut a, host) = working();
    a.tab().leave_terminal();
    host.says(told("runs", &[(false, "Sürüyor.")]));
    pulse(&mut a);
    assert!(a.current().runs_there());
}

#[test]
fn a_question_keeps_its_turn_until_it_is_answered() {
    let (mut a, _) = app(true);
    let (id, turn) = (a.current().id, a.current().turn);
    let approval = Approval {
        action: Action::Remote("a".repeat(24)),
        title: "Komut".into(),
        detail: "cargo test".into(),
    };
    a.tab().approval = Some((1, approval));
    let _ = a.ssh_seen(id, Ok(told("runs", &[(true, "Yeni")])));
    assert_eq!((a.current().turn, texts(&a).len()), (turn, 2));
    assert!(a.ssh_due().is_empty());
    a.tab().approval = None;
    let _ = a.ssh_late();
    assert_eq!(texts(&a)[2..], [(true, "Yeni"), (false, "")]);
}

fn draft(a: &mut App, text: &str) {
    a.tab().draft = iced::widget::text_editor::Content::with_text(text);
    let _ = a.update(Msg::Send);
}
fn sees(a: &App, words: &str) -> bool {
    let mut w = testing::Window::of(iced::Size::new(1200., 900.));
    w.texts(a).iter().any(|t| t.contains(words))
}
#[test]
fn a_message_goes_out_when_the_terminal_over_there_is_done() {
    let (mut a, host) = working();
    host.asked();
    draft(&mut a, "Bir de şu");
    assert!(host.asked().is_empty() && a.current().held.is_some());
    assert!(sees(&a, "Terminaldeki yanıt bitince gönderilecek"));
    host.says(told("done", &[(false, "Bitti.")]));
    pulse(&mut a);
    let asked = host.asked();
    let sent = asked.iter().find(|v| v["op"] == "send").expect("sent");
    assert_eq!(sent["text"], "Bir de şu");
    assert!(a.current().held.is_none());
}
/// After a new connection the chat is read and followed at once. Each answer is brought by a
/// thread of its own, so the window may take the later one first.
#[test]
fn what_a_running_answer_has_said_is_there_once_whichever_answer_is_taken_first() {
    let mut wrong = Vec::new();
    for (asked, swapped) in [
        (["read", "follow"], false),
        (["read", "follow"], true),
        (["follow", "read"], false),
        (["follow", "read"], true),
    ] {
        let (mut a, _) = app(true);
        let said = told("runs", &[(true, "Uzun iş"), (false, "Bakıyorum.")]);
        // The program there tells the running answer once, and again after each read.
        let mut fresh = true;
        let pipe = Pipe::to(move |v| {
            Ok(match v["op"].as_str() {
                Some("read") if v["before"] == "" => {
                    fresh = true;
                    history(&[(true, "Eski"), (false, "Eski yanıt")])
                }
                Some("read") => page(&[], 0),
                Some("follow") if std::mem::take(&mut fresh) => said.clone(),
                _ => json!({}),
            })
        });
        let mut answers = asked.map(|op| {
            let answer = pipe.exchange(json!({"op":op,"before":""}));
            let op = match op {
                "read" => Op::Read(false),
                _ => Op::Follow,
            };
            (op, answer)
        });
        if swapped {
            answers.reverse()
        }
        let link = a.ssh.links.values_mut().next().unwrap();
        (link.pipe, link.last_check) = (pipe, Instant::now());
        let generation = link.generation;
        // Both are on their way. What they bring was asked above, in this order.
        let id = a.current().id;
        drop(a.ssh_read(id, false));
        let t = a.tab();
        let turn = t.turn;
        let s = t.ssh.as_mut().unwrap();
        // A new connection counts from the beginning.
        (s.seq, s.follow.waits) = (0, true);
        let space = s.space.clone();
        for (op, answer) in answers {
            let answer = Ui::Result(generation, space.clone(), id, turn, op, answer);
            let task = a.ssh_event(answer);
            settle(&mut a, task)
        }
        pulse(&mut a);
        pulse(&mut a);
        let seen = [
            (true, "Eski"),
            (false, "Eski yanıt"),
            (true, "Uzun iş"),
            (false, "Bakıyorum."),
        ];
        if texts(&a) != seen {
            wrong.push((asked, swapped, format!("{:?}", texts(&a))))
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The program there finishes an answer whose window was gone without a word.
#[test]
fn after_a_new_connection_an_answer_that_goes_on_there_is_followed_and_the_next_message_waits() {
    let (mut a, host) = app(true);
    host.asked();
    let t = a.tab();
    (t.turn, t.busy) = (t.turn + 1, true);
    t.begin_attempt("Uzun iş".into(), None);
    a.ssh_link().unwrap().pipe.close();
    pulse(&mut a);
    assert!(!a.current().busy);

    let news = Host::default();
    news.says(told("runs", &[(true, "Uzun iş"), (false, "Bakıyorum.")]));
    let (peer, heard) = (news.clone(), host.clone());
    a.ssh.abort();
    a.ssh.form = a.ssh_link().unwrap().profile.clone();
    let mut last = None;
    a.ssh.candidate = Some(Pipe::to(move |v| {
        heard.0.lock().unwrap().0.push(v.clone());
        Ok(match v["op"].as_str() {
            Some("read") if v["before"] == "" => {
                // After each read the running answer is told from its beginning again.
                peer.0.lock().unwrap().1.extend(last.take());
                history(&[(true, "Eski"), (false, "Eski yanıt")])
            }
            Some("read") => page(&[], 0),
            Some("follow") => {
                let news = peer.0.lock().unwrap().1.pop();
                last = news.clone().or(last.take());
                news.unwrap_or(json!({}))
            }
            Some("grant") => json!({"write":true}),
            _ => json!({"revision":1,"active":true}),
        })
    }));
    let link = a.ssh_link().unwrap();
    let (dir, generation) = (link.dir.clone(), a.ssh.generation);
    let id = a.current().ssh.as_ref().unwrap().space.clone();
    let id = id.rsplit('#').next().unwrap().to_owned();
    a.ssh.hello =
        json!({"version":"0.23.0","features":["follow"],"projects":[{"id":id,"dir":dir}]});
    let row = json!({"key":9,"session":"terminal","provider":"claude","title":"Eski"});
    let claude = json!([{"bin":"claude","installed":true}]);
    let data = json!({"dir":dir,"providers":claude,"list":{"sessions":[row]}});
    let task = a.ssh_event(Ui::Selected(generation, id, Ok(data)));
    settle(&mut a, task);
    let allowed = a.ssh_event(Ui::Grant(true));
    settle(&mut a, allowed);
    pulse(&mut a);
    let seen = [
        (true, "Eski"),
        (false, "Eski yanıt"),
        (true, "Uzun iş"),
        (false, "Bakıyorum."),
    ];
    assert_eq!(texts(&a), seen);
    assert!(a.current().runs_there() && !a.current().busy);
    draft(&mut a, "Bir de şu");
    assert!(a.current().held.is_some());
    pulse(&mut a);
    assert!(host.asked().iter().all(|v| v["op"] != "send"), "not yet");
    news.says(told("done", &[(false, "Bitti.")]));
    pulse(&mut a);
    pulse(&mut a);
    let asked = host.asked();
    let sent: Vec<_> = asked.iter().filter(|v| v["op"] == "send").collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["text"], "Bir de şu");
}
#[test]
fn writing_can_be_allowed_while_a_terminal_works_and_the_message_goes_then() {
    let (mut a, host) = working();
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    host.asked();
    draft(&mut a, "Bir de şu");
    assert!(sees(&a, "Yazmayı açınca gönderilecek") && sees(&a, "Yazmayı aç"));
    // The answer over there ends first. Without the right to write nothing goes out.
    host.says(told("done", &[(false, "Bitti.")]));
    pulse(&mut a);
    assert!(host.asked().iter().all(|v| v["op"] == "follow"));
    assert!(a.current().held.is_some());
    host.says(json!({"write":true}));
    let open = a.ssh_event(Ui::Grant(true));
    settle(&mut a, open);
    let ops: Vec<_> = host.asked().iter().map(|v| v["op"].clone()).collect();
    assert_eq!(ops[..2], ["grant", "send"]);
}
#[test]
fn a_new_connection_keeps_the_right_to_write_that_was_given_in_this_window() {
    let (mut a, host) = app(true);
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    let allow = |a: &mut App, host: &Host, on: bool| {
        host.says(json!({"write":on}));
        let task = a.ssh_event(Ui::Grant(on));
        settle(a, task)
    };
    let again = |a: &mut App, host: &Host| {
        let old = a.ssh_link().unwrap();
        old.pipe.close();
        a.ssh.abort();
        a.ssh.form = a.ssh_link().unwrap().profile.clone();
        let peer = host.clone();
        a.ssh.candidate = Some(Pipe::to(move |v| {
            peer.0.lock().unwrap().0.push(v.clone());
            Ok(json!({"write":v["write"]}))
        }));
        let dir = "/home/deniz/magaza";
        a.ssh.hello = json!({"version":"0.13.0","features":["follow"],
            "projects":[{"id":"proje","dir":dir}]});
        let data = json!({"dir":dir,"providers":[],"list":{"sessions":[]}});
        let task = a.ssh_event(Ui::Selected(a.ssh.generation, "proje".into(), Ok(data)));
        host.asked();
        settle(a, task);
        a.ssh_link().unwrap().write
    };
    allow(&mut a, &host, true);
    assert!(a.ssh_link().unwrap().write);
    assert!(again(&mut a, &host));
    // What the user has closed stays closed, also when the computer did not hear it.
    a.ssh_link().unwrap().pipe.close();
    let _ = a.ssh_event(Ui::Grant(false));
    assert!(!again(&mut a, &host));
    // A computer that was forgotten starts anew, and the others keep their right.
    allow(&mut a, &host, true);
    a.ssh.granted.insert("baska#proje".into());
    let profile = a.ssh_link().unwrap().profile.clone();
    let _ = a.ssh_event(Ui::Forget(profile));
    assert_eq!(a.ssh.granted.iter().collect::<Vec<_>>(), ["baska#proje"]);
}

#[test]
fn transient_follow_errors_pending_and_tab_wake_keep_multi_pc_sync_alive() {
    let (mut a, host) = app(true);
    let id = a.current().id;
    a.tab().ssh.as_mut().unwrap().cached_stamp = "100:500".into();

    // Pending response keeps `behind` intact and keeps live follow enabled.
    a.tab().ssh.as_mut().unwrap().follow.step_back();
    host.says(json!({"pending": true}));
    pulse(&mut a);
    {
        let f = &a.current().ssh.as_ref().unwrap().follow;
        assert!(f.on && f.behind);
    }

    // A transient error does NOT permanently disable live follow.
    host.says(json!({"fails": "geçici hata"}));
    pulse(&mut a);
    assert!(a.current().ssh.as_ref().unwrap().follow.on);

    // Subsequent message written on another PC arrives and invalidates cached_stamp.
    host.says(told(
        "done",
        &[(true, "Diğer PC sorusu"), (false, "Diğer PC yanıtı")],
    ));
    pulse(&mut a);
    assert_eq!(
        texts(&a)[2..],
        [(true, "Diğer PC sorusu"), (false, "Diğer PC yanıtı")]
    );
    assert!(a.current().ssh.as_ref().unwrap().cached_stamp.is_empty());

    // Even if follow was paused after repeated misses, focusing the tab wakes it right away.
    a.tab().ssh.as_mut().unwrap().follow.on = false;
    a.tab().ssh.as_mut().unwrap().follow.misses = MAX_MISSES;
    host.says(told("done", &[(true, "Tekrar"), (false, "Geldi")]));
    let woke = a.update(Msg::Focus(id));
    settle(&mut a, woke);
    assert!(a.current().ssh.as_ref().unwrap().follow.on);
    assert_eq!(texts(&a).last(), Some(&(false, "Geldi")));
}

#[test]
fn manual_disconnect_suspends_automatic_retries() {
    let (mut a, host) = app(true);
    let id = a.ssh.links.values().next().unwrap().profile.id();
    let task = a.ssh_event(Ui::Disconnect(id.clone()));
    settle(&mut a, task);
    pulse(&mut a);
    assert!(a.ssh.disconnected.contains(&id));
    assert!(!a.ssh.auto_retries.contains_key(&id));
    assert!(host.asked().is_empty());
}

#[test]
fn sync_details_show_only_acknowledged_sources() {
    let (mut a, host) = app(true);
    let mut w = testing::Window::of(iced::Size::new(1200., 900.));
    w.texts(&a);
    w.settle(&mut a);
    // Nothing is said about it while the connection lives, the dots have the details.
    assert!(!sees(&a, "Güncel değil"));
    let id = a.current().id;
    let task = a.update(Msg::Popup(Some(crate::app::Popup::SshAccess(id))));
    for reply in w.carry(&a, task) {
        let _ = a.update(reply);
    }
    assert!(sees(&a, "Sohbet · şimdi"));
    assert!(!sees(&a, "Alt ajanlar ·"));
    let mut v = told("runs", &[(true, "Yeni"), (false, "Başladı")]);
    v["agents"] = agent("Çalışıyor");
    host.says(v);
    pulse(&mut a);
    assert!(sees(&a, "Alt ajanlar · şimdi"));
    assert!(!sees(&a, "İzinler ·"));
}
