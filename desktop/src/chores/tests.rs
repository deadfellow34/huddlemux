//! What an assistant leaves running, and what it says without being asked.
use super::*;
use crate::{
    elsewhere::tests as log,
    testing::Window,
    worker::{Handle, Output, Wire},
};
use huddlemux_core::{
    agents::Status,
    json,
    stream::Event::{Agents, Chores as Left},
};

pub(super) fn chore(id: &str, title: &str, minutes: u64) -> Chore {
    let past = Duration::from_secs(minutes * 60 + 5);
    Chore {
        since: Instant::now().checked_sub(past).unwrap(),
        ends: true,
        ..Chore::new(id, title)
    }
}
/// A chat whose answer is there and whose assistant still runs.
pub(super) fn app() -> (App, std::sync::mpsc::Receiver<Input>) {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.page = crate::app::Page::Chat;
    let (worker, asked) = Handle::idle();
    let t = a.tab();
    t.chat.cwd = "/srv/proje".into();
    t.turn = 1;
    t.begin_attempt("Sunucuyu başlat".into(), None);
    t.apply_output(Output::Delta("Çalışıyor.".into()));
    t.apply_output(Output::Done(Box::new(t.chat.clone()), Ok(())));
    t.worker = Some(worker);
    (a, asked)
}
pub(super) fn arrive(a: &mut App, turn: u64, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        id: a.current().id,
        turn,
        value,
    }));
}
pub(super) fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}

#[test]
fn a_command_that_runs_on_stands_over_the_box_and_in_the_panel() {
    let (mut a, _asked) = app();
    assert!(!sees(&a, "Arkada"));
    let one = chore("b1", "npm run dev", 12);
    arrive(&mut a, 1, Output::Notice(Left(vec![one.clone()])));
    assert!(sees(&a, "Arkada çalışıyor: npm run dev"));
    // The line only leads on. What ends a command stands in its window and in the panel.
    a.right = false;
    let mut w = Window::new();
    assert!(!w.texts(&a).iter().any(|t| t == "Durdur"));
    w.settle_on(&mut a, "Göster");
    assert!(a.current().looks_at_chore());
    let ended = |a: &App| a.current().worker.as_ref().unwrap().ended();
    // It has run for a while, so one press is not enough.
    w.settle_on(&mut a, "Durdur");
    assert!(ended(&a).is_empty() && sees(&a, "12 dakikadır çalışıyor. Durdurulsun mu?"));
    w.settle_on(&mut a, "Vazgeç");
    assert!(ended(&a).is_empty() && !sees(&a, "Durdurulsun mu?"));
    w.settle_on(&mut a, "Durdur");
    w.settle_on(&mut a, "Evet, durdur");
    assert_eq!(ended(&a), ["b1"]);
    assert!(sees(&a, "Durduruluyor…"));
    let _ = a.update(Act::Leave.into());
    // Another one: the line leads to the list.
    arrive(
        &mut a,
        1,
        Output::Notice(Left(vec![one, chore("b2", "cargo watch", 0)])),
    );
    assert!(sees(&a, "2 komut arkada çalışıyor"));
    let _ = a.update(Act::Show.into());
    assert!(a.right);
    for words in [
        "Arkada çalışanlar",
        "12 dakikadır",
        "yeni başladı",
        "cargo watch",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    arrive(&mut a, 1, Output::Notice(Left(vec![])));
    assert!(!sees(&a, "Arkada") && a.tab().chores.ending.is_none());
}
#[test]
fn a_young_command_ends_at_once_and_a_workflow_never() {
    let (mut a, _asked) = app();
    let flow = Chore {
        workflow: true,
        ..chore("w1", "iki ajan", 0)
    };
    let rows = vec![chore("b1", "npm test", 0), flow];
    arrive(&mut a, 1, Output::Notice(Left(rows)));
    let ended = |a: &App| a.current().worker.as_ref().unwrap().ended();
    let _ = a.update(Act::End("b1".into()).into());
    assert_eq!(ended(&a), ["b1"]);
    let _ = a.update(Act::End("w1".into()).into());
    assert_eq!(ended(&a), ["b1"]);
    assert_eq!(a.current().chores.asks.as_deref(), Some("w1"));
    // It has ended by itself meanwhile, and the question goes with it.
    arrive(&mut a, 1, Output::Notice(Left(Vec::new())));
    assert!(a.current().chores.asks.is_none());
}
#[test]
fn show_unfolds_the_list_and_scrolls_to_it_also_in_an_open_panel() {
    let (mut a, _asked) = app();
    let _ = a.update(Msg::Size(iced::Size::new(1366., 420.)));
    a.right = true;
    a.prefs.details_folded = vec!["chores".into()];
    let rows = (0..9).map(|n| chore(&format!("b{n}"), &format!("iş {n}"), 0));
    let rows: Vec<_> = rows.collect();
    arrive(&mut a, 1, Output::Notice(Left(rows)));
    let mut w = Window::of(iced::Size::new(1366., 420.));
    let seen = |a: &App, w: &mut Window| {
        let place = w.place(a, "details-chores").unwrap();
        (place.y, place.height)
    };
    let task = a.update(Act::Show.into());
    assert!(!a.detail_folded("chores") && a.right);
    let _ = w.carry(&a, task);
    let (top, _) = seen(&a, &mut w);
    assert!(top < 420., "{top}");
}
/// An answer is being written, and this step of it runs.
fn answering(a: &mut App, kind: &str, input: &str, detail: &str) {
    let t = a.tab();
    t.turn = 2;
    t.busy = true;
    t.begin_attempt("Bir de bu".into(), None);
    let tool = huddlemux_core::stream::Tool {
        id: "x".into(),
        kind: kind.into(),
        input: input.into(),
        detail: detail.into(),
        status: "Çalışıyor".into(),
        ..Default::default()
    };
    t.apply_output(Output::Notice(huddlemux_core::stream::Event::Tool(tool)));
}
#[test]
fn the_command_that_runs_stands_over_the_box_as_it_was_asked() {
    // Codex, Claude Code and Antigravity. The core names only a few commands in `detail`.
    for kind in ["commandExecution", "Bash", "execute"] {
        let (mut a, _asked) = app();
        let input = "TOKEN=$KEY ./deploy.sh --all\nls";
        answering(&mut a, kind, input, "");
        let line = a.busy_line().unwrap();
        assert_eq!(line.label, "Komut çalışıyor…", "{kind}");
        assert_eq!(line.detail, "TOKEN=$KEY ./deploy.sh --all …", "{kind}");
        a.prefs.steps = false;
        assert!(a.busy_line().unwrap().detail.is_empty(), "{kind}");
    }
    let (mut a, _asked) = app();
    answering(&mut a, "Read", "/srv/proje/src/a.rs", "src/a.rs");
    assert_eq!(a.busy_line().unwrap().detail, "src/a.rs");
}
#[test]
fn a_command_in_the_background_is_seen_while_an_answer_is_written() {
    let (mut a, _asked) = app();
    answering(&mut a, "Bash", "ls", "");
    let rows = vec![chore("b1", "npm run dev", 12)];
    arrive(&mut a, 2, Output::Notice(Left(rows)));
    assert!(sees(&a, "Arkada çalışıyor: npm run dev"));
    assert!(sees(&a, "12 dakikadır"));
    arrive(&mut a, 2, Output::Notice(Left(vec![])));
    assert!(!sees(&a, "Arkada"));
    // Nobody knows its words.
    arrive(&mut a, 2, Output::Notice(Left(vec![chore("b1", "", 0)])));
    assert!(sees(&a, "1 komut arkada çalışıyor"));
}
#[test]
fn a_chat_with_a_command_is_not_closed_without_a_yes() {
    let (mut a, _asked) = app();
    let id = a.current().id;
    arrive(
        &mut a,
        1,
        Output::Notice(Left(vec![chore("b1", "npm run dev", 1)])),
    );
    let _ = a.update(Msg::Close(id));
    assert!(a.asks_stop());
    for words in [
        "1 komut arkada çalışıyor",
        "arkada bıraktığı komutlar durur",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    // Without its assistant the command is over as well.
    a.tab().worker = None;
    assert!(a.current().chores().is_empty() && !a.current().works());
}

fn agent(number: u64, status: &str) -> Agent {
    let row = format!(
        r#"{{"number":{number},"role":"Explore","title":"{number}","model":"","status":"{status}","tokens":1,"tools":1,"ms":10,"history":[]}}"#
    );
    Agent::decode(&json::parse(row.as_bytes()).unwrap()).unwrap()
}
#[test]
fn what_the_assistant_says_by_itself_is_a_turn_without_a_message() {
    let (mut a, asked) = app();
    a.tab().chat.connection = Connection::Claude;
    let rows = vec![agent(1, "Tamamlandı"), agent(2, "Çalışıyor")];
    arrive(&mut a, 1, Output::Notice(Agents(rows)));
    a.tab().busy = true;
    arrive(&mut a, 1, Output::Speaks);
    assert!(asked.try_recv().is_err(), "another turn runs");
    a.tab().busy = false;
    arrive(&mut a, 1, Output::Speaks);
    let input = asked.try_recv().unwrap();
    assert!(matches!(input.cmd, Command::Listen) && input.turn == 2);
    let t = a.current();
    assert!(t.busy && t.docs.len() == 3 && t.docs[2].attempt.as_ref().unwrap().own);
    // The sub-agent goes on in the turn that has begun it, a new one belongs to this one.
    let status = |a: &App, doc: usize| {
        let rows = &a.current().docs[doc].attempt.as_ref().unwrap().agents;
        rows.iter().map(|a| a.status).collect::<Vec<_>>()
    };
    assert_eq!(status(&a, 1), [Status::Complete, Status::Running]);
    let rows = vec![
        agent(1, "Tamamlandı"),
        agent(2, "Tamamlandı"),
        agent(3, "Çalışıyor"),
    ];
    arrive(&mut a, 2, Output::Notice(Agents(rows)));
    assert_eq!(status(&a, 1), [Status::Complete, Status::Complete]);
    assert_eq!(status(&a, 2), [Status::Running]);
    arrive(&mut a, 2, Output::Delta("Testler geçti.".into()));
    let chat = a.current().chat.clone();
    arrive(&mut a, 2, Output::Done(Box::new(chat), Ok(())));
    let t = a.current();
    assert!(!t.busy && t.works() && t.docs[2].raw == "Testler geçti.");
    assert!(t.docs[2].attempt.as_ref().unwrap().status == Phase::Complete);
    assert!(sees(&a, OWN));
    // A new message takes along what still works.
    a.tab().turn = 3;
    a.tab().begin_attempt("Devam".into(), None);
    assert_eq!(status(&a, 1), [Status::Complete, Status::Complete]);
    assert!(status(&a, 2).is_empty());
    assert_eq!(status(&a, 4), [Status::Running]);
}
#[test]
fn an_answer_that_nobody_has_asked_for_says_why_it_came() {
    for (connection, why) in [(Connection::Claude, OWN), (Connection::Codex, GOAL)] {
        let (mut a, _asked) = app();
        a.tab().chat.connection = connection;
        a.tab().begin_own();
        assert!(sees(&a, why), "{why}");
    }
}
#[test]
fn a_permission_between_two_answers_leaves_no_empty_answer() {
    let (mut a, asked) = app();
    a.tab().chat.connection = Connection::Claude;
    let rows = |status: &str| Output::Notice(Agents(vec![agent(1, status)]));
    arrive(&mut a, 1, rows("Çalışıyor"));
    arrive(&mut a, 1, Output::Speaks);
    assert_eq!(asked.try_recv().unwrap().turn, 2);
    assert!(!sees(&a, ASKED), "nobody knows that yet");
    let id = a.current().id;
    let ask = huddlemux_core::stream::Ask::new("Bash", r#"{"command":"touch bir.txt"}"#);
    let request = crate::worker::Request::of(id, 2, 1, ask, None);
    arrive(&mut a, 2, Output::Ask(request));
    assert!(sees(&a, ASKED) && !sees(&a, OWN) && a.current().waiting());
    arrive(&mut a, 2, Output::Withdraw(1));
    let chat = a.current().chat.clone();
    let t = a.tab();
    t.fresh = true;
    t.apply_output(Output::Done(Box::new(chat.clone()), Ok(())));
    assert_eq!((t.busy, t.docs.len()), (false, 2));
    assert!(t.followups.ready, "what waits in the queue may go");
    assert!(t.fresh, "the answer before it is still unread");
    assert!(!sees(&a, ASKED));
    // The worker goes on to tell of the sub-agent under the number of that turn.
    arrive(&mut a, 2, rows("Tamamlandı"));
    assert_eq!(crew(&a, 1), [(1, Status::Complete)]);
    // The next one is a turn with words again.
    arrive(&mut a, 2, Output::Speaks);
    assert_eq!(asked.try_recv().unwrap().turn, 3);
    arrive(&mut a, 3, Output::Delta("Bitti.".into()));
    arrive(&mut a, 3, Output::Done(Box::new(chat), Ok(())));
    assert!(a.current().docs.len() == 3 && sees(&a, OWN));
}
#[test]
fn a_permission_that_was_refused_or_stopped_between_two_answers_stays_to_be_read() {
    let (mut a, _asked) = app();
    arrive(&mut a, 1, Output::Speaks);
    let tool = huddlemux_core::stream::Tool {
        id: "x".into(),
        kind: "Bash".into(),
        input: "touch bir.txt".into(),
        status: "Reddedildi".into(),
        reason: "Neden".into(),
        ..Default::default()
    };
    arrive(
        &mut a,
        2,
        Output::Notice(huddlemux_core::stream::Event::Tool(tool)),
    );
    let chat = a.current().chat.clone();
    arrive(&mut a, 2, Output::Done(Box::new(chat.clone()), Ok(())));
    assert!(a.current().docs.len() == 3 && sees(&a, ASKED));
    arrive(&mut a, 2, Output::Speaks);
    a.tab().cancelled = true;
    arrive(
        &mut a,
        3,
        Output::Done(Box::new(chat), Err("İstek durduruldu.".into())),
    );
    assert_eq!(a.current().docs.len(), 4);
}
#[test]
fn an_own_turn_that_ends_before_its_first_word_does_not_claim_that_someone_asked() {
    for (connection, why) in [(Connection::Claude, OWN), (Connection::Codex, GOAL)] {
        for stopped in [true, false] {
            let (mut a, _asked) = app();
            a.tab().chat.connection = connection;
            arrive(&mut a, 1, Output::Speaks);
            a.tab().cancelled = stopped;
            let chat = a.current().chat.clone();
            let end = Err("Kullanım sınırına ulaşıldı.".into());
            arrive(&mut a, 2, Output::Done(Box::new(chat), end));
            assert!(!a.current().busy);
            assert!(!sees(&a, ASKED) && sees(&a, why), "{why} {stopped}");
        }
    }
}
/// How the sub-agents of a turn stand.
fn crew(a: &App, turn: u64) -> Vec<(u64, Status)> {
    let mut turns = a.current().docs.iter().filter_map(|d| d.attempt.as_ref());
    let turn = turns.find(|a| a.id == turn).unwrap();
    turn.agents.iter().map(|a| (a.number, a.status)).collect()
}
#[test]
fn a_new_message_takes_along_what_still_works() {
    use Status::*;
    let (mut a, _asked) = app();
    let rows = |all: &[&str]| {
        let rows = all.iter().enumerate();
        Output::Notice(Agents(rows.map(|(n, s)| agent(n as u64 + 1, s)).collect()))
    };
    arrive(&mut a, 1, rows(&["Tamamlandı", "Çalışıyor", "Çalışıyor"]));
    let _ = a.update(Msg::AgentList(1));
    let next = |a: &mut App| {
        a.tab().turn += 1;
        a.tab().begin_attempt("Devam".into(), None)
    };
    next(&mut a);
    assert_eq!(crew(&a, 1), [(1, Complete)]);
    assert_eq!(crew(&a, 2), [(2, Running), (3, Running)]);
    assert!(a.tab().attempt().unwrap().roster_open);
    // The worker has not heard of the message: what ended before it stays there.
    arrive(&mut a, 1, rows(&["Tamamlandı", "Tamamlandı", "Çalışıyor"]));
    assert_eq!(crew(&a, 1), [(1, Complete), (2, Complete)]);
    assert_eq!(crew(&a, 2), [(3, Running)]);
    let left = vec![agent(3, "Tamamlandı"), agent(4, "Çalışıyor")];
    arrive(&mut a, 2, Output::Notice(Agents(left)));
    assert_eq!(crew(&a, 2), [(3, Complete), (4, Running)]);
    // Without the program that ran it nobody will hear of it.
    a.tab().worker = None;
    next(&mut a);
    assert_eq!(crew(&a, 2), [(3, Complete), (4, Lost)]);
    assert!(crew(&a, 3).is_empty());
}
#[test]
fn an_assistant_of_this_window_is_not_taken_for_a_terminal() {
    let log = log::Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    let mut a = log.open();
    let (worker, _asked) = Handle::idle();
    worker.attend();
    a.tab().worker = Some(worker);
    log.says("tool_use", "Testler bitti, bakıyorum.");
    log::look(&mut a);
    let t = a.current();
    assert!(!t.outgrown && !t.runs_there() && t.docs.len() == 2);
    // Somebody writes there: that one does not know of this window.
    log.asks("Terminalden");
    log::look(&mut a);
    assert!(a.current().outgrown && a.current().runs_there());
}

#[test]
fn a_late_total_stays_with_its_completed_turn() {
    let (mut a, _asked) = app();
    let mut row = agent(1, "Tamamlandı");
    arrive(&mut a, 1, Output::Notice(Agents(vec![row.clone()])));
    row.tokens = Some(981);
    arrive(&mut a, 1, Output::Notice(Agents(vec![row])));
    let turn = a
        .current()
        .docs
        .iter()
        .find_map(|d| d.attempt.as_ref())
        .unwrap();
    assert_eq!(turn.agents[0].tokens, Some(981));
    assert_eq!(turn.agents[0].status, Status::Complete);
    assert!(!a.current().busy);
}
