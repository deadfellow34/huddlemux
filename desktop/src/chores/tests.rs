//! What an assistant leaves running, and what it says without being asked.
use super::*;
use crate::{
    elsewhere::tests as log,
    testing::Window,
    turn::Phase,
    worker::{Handle, Output, Wire},
};
use huddlemux_core::{
    agents::Status,
    json,
    stream::Event::{Agents, Chores as Left},
};

fn chore(id: &str, title: &str, minutes: u64) -> Chore {
    let past = Duration::from_secs(minutes * 60 + 5);
    Chore {
        id: id.into(),
        title: title.into(),
        since: Instant::now().checked_sub(past).unwrap(),
        ends: true,
    }
}
/// A chat whose answer is there and whose assistant still runs.
fn app() -> (App, std::sync::mpsc::Receiver<Input>) {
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
fn arrive(a: &mut App, turn: u64, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        id: a.current().id,
        turn,
        value,
    }));
}
fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}

#[test]
fn a_command_that_runs_on_stands_over_the_box_and_in_the_panel() {
    let (mut a, _asked) = app();
    assert!(!sees(&a, "Arkada"));
    let one = chore("b1", "npm run dev", 12);
    arrive(&mut a, 1, Output::Notice(Left(vec![one.clone()])));
    assert!(sees(&a, "Arkada çalışıyor: npm run dev"));
    let mut w = Window::new();
    w.settle_on(&mut a, "Durdur");
    assert_eq!(a.current().worker.as_ref().unwrap().ended(), ["b1"]);
    assert!(sees(&a, "Durduruluyor…"));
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
