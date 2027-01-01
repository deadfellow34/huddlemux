use super::*;
use crate::{
    app::ArchiveRow,
    data::{Library, Row},
    elsewhere::Event,
};
use huddlemux_core::{
    archive::follow::End,
    chat::Chat,
    connection::Connection,
    index::{Grown, Pulse},
};
use std::{path::PathBuf, sync::Arc};

fn path(name: &str) -> PathBuf {
    PathBuf::from(format!("/kayit/{name}.jsonl"))
}
/// A list with these chats, the newest first.
fn app(names: &[&str]) -> App {
    let mut a = App::new().0;
    let now = time::now();
    let row = |(i, name): (usize, &&str)| {
        let mut chat = Chat::at(Connection::Claude, "/proje".into(), None).unwrap();
        chat.id = Some((*name).to_owned());
        chat.source = Some(path(name));
        Row {
            title: (*name).to_owned(),
            query: (*name).to_owned(),
            key: notes::key(&chat).unwrap(),
            chat,
            // All of them are of today, also right after midnight.
            last: now - (i as i64 + 1),
        }
    };
    a.library = Arc::new(Library {
        rows: names.iter().enumerate().map(row).collect(),
        ..Default::default()
    });
    a.scanning = false;
    a.arrange();
    a
}
fn log(name: &str, runs: bool, answered: Option<i64>) -> Lively {
    Lively {
        path: path(name),
        last: time::now(),
        end: End { runs, answered },
        crew: Default::default(),
    }
}
fn hear(a: &mut App, logs: Vec<Lively>) {
    let pulse = Pulse {
        grown: Some(Grown::Known),
        lively: Some(logs),
    };
    let _ = a.update(Event::Grew(pulse).into());
}
/// The list as it reads: headings, then the chats with their state.
fn list(a: &App) -> Vec<String> {
    let c = a.ink();
    let read = |row: &ArchiveRow| match row {
        ArchiveRow::Group(name) => format!("# {name}"),
        ArchiveRow::Shelf(n) => format!("# Arşiv {n}"),
        row => {
            let line = a.recent_line(*row, 0., time::now(), c).unwrap();
            let mark = if line.fresh { "* " } else { "" };
            let words = line.state.words;
            let words = words.split(' ').next().unwrap();
            let known = ["Çalışıyor", "Okunmadı"].contains(&words);
            let state = if known { words } else { "" };
            format!("{mark}{} {state}", line.title)
                .trim_end()
                .to_owned()
        }
    };
    a.rows.iter().map(read).collect()
}
fn open(a: &mut App, name: &str) {
    let i = a.library.rows.iter().position(|r| r.title == name);
    let _ = a.update(Msg::Open(i.unwrap()));
}

#[test]
fn a_press_on_a_chat_that_runs_in_a_terminal_moves_nothing() {
    let mut a = app(&["bir", "iki", "üç"]);
    hear(&mut a, vec![log("üç", true, None), log("iki", true, None)]);
    let before = ["# Etkin", "iki Çalışıyor", "üç Çalışıyor", "# Bugün", "bir"];
    assert_eq!(list(&a), before);
    // Also not while its log is still being read, and not when others grow.
    open(&mut a, "üç");
    assert_eq!(list(&a), before);
    hear(&mut a, vec![log("iki", true, None), log("üç", true, None)]);
    assert_eq!(list(&a), before);
    // A quiet one stays where it is as well.
    open(&mut a, "bir");
    assert_eq!(list(&a), before);
}

#[test]
fn an_answer_in_a_terminal_leaves_a_mark_until_the_chat_is_opened() {
    let mut a = app(&["bir", "iki"]);
    // What was answered before Ortak started is no news.
    a.live.since -= 60;
    let start = a.live.since;
    hear(&mut a, vec![log("iki", false, Some(start - 5))]);
    assert_eq!(list(&a), ["# Bugün", "iki", "bir"]);
    hear(&mut a, vec![log("iki", true, None)]);
    assert_eq!(list(&a)[1], "iki Çalışıyor");
    let done = start + 5;
    hear(&mut a, vec![log("iki", false, Some(done))]);
    assert_eq!(list(&a), ["# Bugün", "* iki Okunmadı", "bir"]);
    open(&mut a, "iki");
    assert_eq!(list(&a), ["# Bugün", "iki", "bir"]);
    // The same answer is not told twice, a new one is.
    open(&mut a, "bir");
    hear(&mut a, vec![log("iki", false, Some(done))]);
    assert_eq!(list(&a), ["# Bugün", "iki", "bir"]);
    hear(&mut a, vec![log("iki", false, Some(time::now() + 60))]);
    assert_eq!(list(&a)[1], "* iki Okunmadı");
}

#[test]
fn a_chat_that_is_closed_with_its_sub_agents_rests_at_once() {
    let mut a = app(&["bir", "iki"]);
    let crew = || Lively {
        crew: huddlemux_core::archive::working::Crew {
            agents: 3,
            since: Some(time::now() - 60),
            heard: time::now(),
        },
        ..log("iki", false, None)
    };
    hear(&mut a, vec![crew()]);
    assert!(a.live.works(&a.library.rows[1].key));
    open(&mut a, "iki");
    a.tab().log = None;
    a.tab().worker = Some(crate::worker::Handle::idle().0);
    let at = a.active;
    a.closes_log(at);
    let _ = a.take_out(at);
    let key = a.library.rows[1].key.clone();
    assert!(!a.live.works(&key), "nobody is left who works");
    // Its log still ends in the middle.
    hear(&mut a, vec![crew()]);
    assert!(!a.live.works(&key));
}

#[test]
fn a_chat_rests_also_while_its_commands_go_on() {
    let mut a = app(&["bir", "iki"]);
    open(&mut a, "iki");
    a.tab().log = None;
    a.tab().worker = Some(crate::worker::Handle::idle().0);
    let server = huddlemux_core::chores::Chore::new("b1", "sunucu");
    a.tab().left_running(vec![server]);
    a.arrange();
    let key = a.library.rows[1].key.clone();
    assert!(a.live.over.contains_key(&key) && a.current().at_work());
}

#[test]
fn an_answer_that_was_in_view_leaves_no_mark() {
    let mut a = app(&["bir", "iki"]);
    a.focused = true;
    open(&mut a, "iki");
    a.live.since -= 60;
    let _ = a.update(Msg::Seen);
    let seen = time::now();
    // The user goes on to another chat before the list hears of it.
    open(&mut a, "bir");
    hear(&mut a, vec![log("iki", false, Some(seen))]);
    assert!(list(&a).contains(&"iki".to_owned()), "{:?}", list(&a));
    // Nor does one in the chat that is open.
    hear(&mut a, vec![log("bir", false, Some(time::now() + 60))]);
    assert!(list(&a).contains(&"bir".to_owned()), "{:?}", list(&a));
}

#[test]
fn chats_at_work_keep_their_places() {
    let mut live = Live::default();
    let who = |tab: Option<u64>, key: &str| (tab, Some(key.to_owned()));
    let (a, b, c) = (who(None, "a"), who(Some(7), "b"), who(None, "c"));
    assert_eq!(live.ranks(&[a.clone(), b.clone()]), [0, 1]);
    // One is opened, and a new chat has got its key meanwhile.
    let opened = who(Some(9), "a");
    assert_eq!(live.ranks(&[b, opened.clone(), c.clone()]), [1, 0, 2]);
    assert_eq!(live.ranks(&[(Some(7), None), c, opened]), [1, 2, 0]);
    assert_eq!(live.ranks(&[who(None, "a")]), [0]);
}

#[test]
fn a_first_answer_here_is_not_listed_beside_its_own_chat() {
    let mut a = app(&["bir", "iki"]);
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, "/proje".into(), None).unwrap();
    t.add_doc(crate::app::Doc::new(true, "Soru".into()));
    t.busy = true;
    t.aides.named = Some((t.turn, "iki".into()));
    a.arrange();
    let own = a.rows.iter().filter(|r| matches!(r, ArchiveRow::Open(..)));
    let logs = a
        .rows
        .iter()
        .filter(|r| matches!(r, ArchiveRow::Session(_)));
    assert_eq!((own.count(), logs.count()), (1, 1));
}

#[test]
fn a_log_that_the_list_found_first_joins_its_chat_when_the_chat_gets_its_name() {
    let mut a = app(&["bir", "iki"]);
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, "/proje".into(), None).unwrap();
    t.add_doc(crate::app::Doc::new(true, "Soru".into()));
    t.busy = true;
    let (id, turn) = (t.id, t.turn);
    let rows = |a: &App| {
        let own = a.rows.iter().filter(|r| matches!(r, ArchiveRow::Open(..)));
        let logs = a.rows.iter();
        let logs = logs.filter(|r| matches!(r, ArchiveRow::Session(_)));
        (own.count(), logs.count())
    };
    a.filter();
    assert_eq!(rows(&a), (1, 2));
    let value = crate::worker::Output::Notice(huddlemux_core::stream::Event::Session("iki".into()));
    let wire = crate::worker::Wire {
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
        id,
        turn,
        value,
    };
    let _ = a.update(Msg::Wire(wire));
    assert_eq!(rows(&a), (1, 1));
}
