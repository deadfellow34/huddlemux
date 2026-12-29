use super::*;
use crate::{
    app::{Doc, Page},
    data::Row,
    testing::Window,
};
use huddlemux_core::{model::Tokens, time};

/// The chats as the notes call them.
fn claude(id: &str) -> String {
    crate::notes::key_of(Connection::Claude, id)
}
fn codex() -> String {
    crate::notes::key_of(Connection::Codex, "b2")
}

fn turn(at: i64, total: u64) -> Turn {
    let mut turn = Turn {
        at,
        tools: 1,
        ..Default::default()
    };
    turn.stats.tokens = Tokens {
        input: total,
        total,
        ..Default::default()
    };
    turn
}
fn ledger(usd: f64, turns: &[Turn]) -> Ledger {
    let mut told = Ledger {
        tools: vec![("Bash".into(), 2)],
        agents: 1,
        seconds: 60,
        turns: turns.to_vec(),
        whole: true,
        ..Default::default()
    };
    for turn in turns {
        join(&mut told.stats, &turn.stats)
    }
    told.stats.usd = usd;
    told
}
fn chat(conn: Connection, id: &str) -> Chat {
    let mut chat = Chat::at(conn, std::env::temp_dir(), None).unwrap();
    chat.id = Some(id.into());
    chat
}
/// A chat with Codex that went on from one with Claude.
fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    (a.width, a.height, a.page, a.right) = (1366., 2400., Page::Chat, true);
    let rows = [(Connection::Claude, "a1"), (Connection::Codex, "b2")].map(|(conn, id)| Row {
        title: id.into(),
        query: id.into(),
        key: format!("{conn}:{id}"),
        chat: chat(conn, id),
        last: 1,
    });
    Arc::make_mut(&mut a.library).rows = rows.into();
    a.notes.link(&codex(), &claude("a1"));
    a.tab().chat = chat(Connection::Codex, "b2");
    a.tab().add_doc(Doc::new(true, "Sürdür".into()));
    a
}
fn told(a: &mut App, key: &str, told: &Ledger) {
    let id = a.current().id;
    let _ = a.past_told(id, key, (Some(Box::new(told.clone())), told.whole));
}
fn totals(a: &App) -> Vec<(Connection, u64, bool)> {
    let all = a.current().spending();
    let row = |s: &Share| (s.conn, s.sum.stats.tokens.total, s.now);
    all.iter().map(row).collect()
}

#[test]
fn one_chat_counts_what_all_of_its_assistants_have_used() {
    let mut a = app();
    let _ = a.ledger_follows();
    assert!(a.current().book.before[0].asked.is_some(), "it is read");
    let now = time::now();
    a.tab().book.told = Some(Box::new(ledger(0.5, &[turn(now, 40)])));
    told(
        &mut a,
        &claude("a1"),
        &ledger(18., &[turn(now - 900, 100), turn(now - 600, 900)]),
    );
    let all = [
        (Connection::Claude, 1000, false),
        (Connection::Codex, 40, true),
    ];
    assert_eq!(totals(&a), all);
    let sum = Tab::spent_by(&a.current().spending(), None);
    assert_eq!(
        (sum.stats.tokens.total, sum.agents, sum.seconds),
        (1040, 2, 120)
    );
    assert!((sum.stats.usd - 18.5).abs() < 1e-9);
    assert_eq!(a.current().tools_used(), [("Bash".into(), 4)]);
    let (count, top) = a.current().heaviest();
    let top: Vec<_> = top
        .iter()
        .map(|h| (h.conn, h.turn.stats.tokens.total))
        .collect();
    assert_eq!(count, 3);
    assert_eq!(top[0], (Connection::Claude, 900));
    assert_eq!(top[2], (Connection::Codex, 40));

    let mut w = Window::of(iced::Size::new(1366., 2400.));
    let texts = w.texts(&a);
    for words in ["1K token", "Claude", "Codex", "şimdi"] {
        assert!(texts.iter().any(|t| t == words), "{words}: {texts:?}");
    }
    // A press on one of them shows its numbers alone, and the next one all again.
    let _ = a.ledger_act(Act::Pick(Connection::Codex));
    let sum = Tab::spent_by(&a.current().spending(), a.current().spender());
    assert_eq!(sum.stats.tokens.total, 40);
    let _ = a.ledger_act(Act::Pick(Connection::Codex));
    assert_eq!(a.current().spender(), None);
}
#[test]
fn a_chat_that_went_to_and_fro_counts_each_log_once() {
    let mut a = app();
    // Back to Claude: its session goes on, and Codex is what came before.
    a.notes.link(&claude("a1"), &codex());
    a.tab().chat = chat(Connection::Claude, "a1");
    a.chain_again();
    let keys = |a: &App| -> Vec<String> {
        let before = a.current().book.before.iter();
        before.map(|b| b.key.clone()).collect()
    };
    assert_eq!(keys(&a), [codex()]);
    // A second session of Claude after that. Its rows are added up in one.
    a.notes.link(&claude("c3"), &claude("a1"));
    a.tab().chat = chat(Connection::Claude, "c3");
    a.chain_again();
    assert_eq!(keys(&a), [claude("a1"), codex()]);
    let now = time::now();
    a.tab().book.told = Some(Box::new(ledger(1., &[turn(now, 5)])));
    told(&mut a, &claude("a1"), &ledger(1., &[turn(now - 90, 30)]));
    told(&mut a, &codex(), &ledger(1., &[turn(now - 60, 7)]));
    let all = [
        (Connection::Codex, 7, false),
        (Connection::Claude, 35, true),
    ];
    assert_eq!(totals(&a), all);
    // Notes that name each other end somewhere.
    a.notes.link(&codex(), &claude("c3"));
    assert!(a.chain(a.current(), Some(&claude("c3"))).len() <= 2);
}
#[test]
fn a_log_that_is_gone_keeps_its_last_numbers_or_says_so() {
    let mut a = app();
    a.scanning = false;
    Arc::make_mut(&mut a.library).rows.remove(0);
    let _ = a.ledger_follows();
    assert!(a.current().book.before[0].gone());
    let shares = a.current().spending();
    assert!(shares[0].gone && shares[0].conn == Connection::Claude);
    a.tab().book.told = Some(Box::new(ledger(0.5, &[turn(time::now(), 40)])));
    let texts = Window::of(iced::Size::new(1366., 2400.)).texts(&a);
    assert!(texts.iter().any(|t| t == "kayıt yok"), "{texts:?}");
    // What was known before the log was gone stays.
    let mut a = app();
    a.scanning = false;
    Arc::make_mut(&mut a.library).rows.remove(0);
    let _ = a
        .past
        .put(&claude("a1"), Arc::new(ledger(18., &[turn(5, 900)])));
    let _ = a.ledger_follows();
    let shares = a.current().spending();
    assert!(!shares[0].gone && shares[0].sum.stats.tokens.total == 900);
    // A reader that knows less than that has not read all yet.
    let less = Ledger {
        whole: false,
        ..ledger(1., &[turn(5, 10)])
    };
    told(&mut a, &claude("a1"), &less);
    assert_eq!(a.current().spending()[0].sum.stats.tokens.total, 900);
}
#[test]
fn a_missing_log_is_told_also_when_its_assistant_is_here_again() {
    let mut a = app();
    a.scanning = false;
    a.notes.link(&claude("c3"), &codex());
    a.tab().chat = chat(Connection::Claude, "c3");
    a.chain_again();
    a.tab().book.told = Some(Box::new(ledger(1., &[turn(time::now(), 5)])));
    for b in &mut a.tab().book.before {
        (b.told, b.due, b.asked) = (None, None, None)
    }
    let all = a.current().spending();
    let own = all.last().unwrap();
    assert!(own.now && own.conn == Connection::Claude && own.sum.partial);
}
#[test]
fn an_answer_whose_assistant_has_no_log_keeps_its_own_number() {
    let mut a = app();
    let now = time::now();
    let t = a.tab();
    t.docs.clear();
    for (user, at) in [
        (true, now - 60),
        (false, now - 50),
        (true, now - 5),
        (false, now),
    ] {
        let mut doc = Doc::new(user, "a".into());
        doc.at = Some(at);
        t.add_doc(doc)
    }
    let mut spent = crate::ledger::Spent::default();
    spent.stats.tokens.total = 11;
    t.docs[3].spent = Some(Box::new(spent));
    let from = Connection::Claude;
    t.continuation = Some(crate::transfer::Continuation::blank(from, &claude("a1"), 2));
    a.chain_again();
    told(&mut a, &claude("a1"), &ledger(1., &[turn(now - 60, 70)]));
    let used = |i: usize| {
        a.current().docs[i]
            .spent
            .as_ref()
            .map(|s| s.stats.tokens.total)
    };
    assert_eq!((used(1), used(3)), (Some(70), Some(11)));
}
#[test]
fn the_limit_knows_the_earlier_assistants_of_a_chat_that_nobody_has_opened() {
    let mut a = app();
    Arc::make_mut(&mut a.library).spent = [(claude("a1"), 8.), (codex(), 3.)].into();
    a.prefs.cap.chat = 10;
    a.prefs.cap.stop = true;
    assert!(a.current().book.chain.is_none() && a.spent_out(a.current().id));
    // Once it is in view its logs tell it.
    a.chain_again();
    assert!(!a.spent_out(a.current().id));
}
#[test]
fn a_press_on_a_heavy_message_waits_for_the_page_that_holds_it() {
    let mut a = app();
    a.tab().chat.id = None;
    a.tab().book.seek = Some((5, 0));
    a.tab().turns_page(true);
    assert_eq!(a.current().book.seek, Some((5, 0)));
}
#[test]
fn a_computer_at_another_address_is_no_second_log() {
    let source = "ali@eski:22/Claude Code:a1";
    let mut change = crate::transfer::Continuation::blank(Connection::Claude, source, 0);
    change.relocate("ali@eski:2", "x");
    change.relocate("ali@eski:22", "ali@yeni:22");
    assert_eq!(change.source.as_deref(), Some("ali@yeni:22/Claude Code:a1"));
}
#[test]
fn a_reader_that_never_tells_is_given_up_and_a_missing_line_is_not() {
    let mut a = app();
    a.chain_again();
    let one = &mut a.tab().book.before[0];
    for _ in 0..TRIES {
        assert!(!one.gone());
        one.again()
    }
    assert!(one.gone());
    let mut a = app();
    Arc::make_mut(&mut a.library).rows.clear();
    for _ in 0..200 {
        a.chain_again();
        a.tab().book.before[0].due = Some(Instant::now());
        let _ = a.past_follows();
    }
    assert!(
        a.current().book.before[0].waits(),
        "the list is not there yet"
    );
    assert_eq!(a.current().book.looks_back(), Some(SLOW));
}
#[test]
fn a_switch_keeps_the_numbers_the_agents_and_the_limit() {
    let mut a = App::new().0;
    a.prefs = Default::default();
    a.prefs.cap.chat = 5;
    let now = time::now();
    let row = r#"{"number":1,"role":"","title":"/root/environment","model":"","status":"Tamamlandı","tokens":7,"tools":1,"ms":9000,"history":[]}"#;
    let row = huddlemux_core::json::parse(row.as_bytes()).unwrap();
    let agent = huddlemux_core::agents::Agent::decode(&row).unwrap();
    let t = a.tab();
    t.chat = chat(Connection::Codex, "b2");
    t.title = "Kargo".into();
    t.turn = 1;
    t.begin_attempt("Soru".into(), None);
    t.docs[0].at = Some(now - 60);
    t.docs[1].raw = "Yanıt".into();
    let attempt = t.docs[1].attempt.as_mut().unwrap();
    attempt.agents = vec![agent];
    attempt.finish(true, false, false);
    a.tab().book.told = Some(Box::new(ledger(6., &[turn(now - 60, 70)])));
    a.tab().busy = true;
    let _ = a.watch_cap();
    assert!(a.toast.take().is_some(), "it is over its limit");
    a.tab().busy = false;

    let _ = a.continue_with(Connection::Claude);
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(a.current().error.is_empty(), "{}", a.current().error);
    let _ = a.ledger_follows();
    let all = [
        (Connection::Codex, 70, false),
        (Connection::Claude, 0, true),
    ];
    assert_eq!(totals(&a), all, "at once, without reading anything");
    assert_eq!(a.current().earlier_agents(), [(Connection::Codex, 1)]);
    assert_eq!(a.current().former[0].agents[0].name(), "environment");
    // The answer that stands there keeps its share, also when the new one has a log.
    a.tab().chat.id = Some("a1".into());
    let mut next = Doc::new(true, "Sürdür".into());
    next.at = Some(now);
    a.tab().add_doc(next);
    a.tab().turns_page(true);
    a.tab()
        .book_told(Some(Box::new(ledger(0.1, &[turn(now, 3)]))), true);
    let spent = a.current().docs.iter().find_map(|d| d.spent.as_ref());
    assert_eq!(spent.unwrap().stats.tokens.total, 70);
    // The limit is for the whole chat, counts nothing twice and is not said again.
    assert!((a.current().book.earlier_usd() - 6.).abs() < 1e-9);
    a.tab().busy = true;
    let _ = a.watch_cap();
    assert!(a.toast.is_none());
    // The sub-agents of the one before stand in the panel, folded.
    a.tab().busy = false;
    (a.width, a.height, a.page, a.right) = (1366., 2400., Page::Chat, true);
    let mut w = Window::of(iced::Size::new(1366., 2400.));
    let line = "Codex · 1 alt ajan";
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == line), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "environment"));
    w.settle_on(&mut a, line);
    assert!(w.texts(&a).iter().any(|t| t == "environment"));
}
