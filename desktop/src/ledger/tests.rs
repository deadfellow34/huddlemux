use super::*;
use crate::{app::Doc, testing::Window, worker::Snapshot};
use huddlemux_core::{chat::Message, connection::Connection, model::Tokens};

fn stats(output: u64) -> Stats {
    let mut stats = Stats::default();
    let tokens = Tokens {
        input: 10,
        output,
        total: 10 + output,
        ..Tokens::default()
    };
    stats.record("claude-opus-5-6", tokens);
    stats
}
fn turn(at: i64, output: u64) -> Turn {
    Turn {
        at,
        stats: stats(output),
        tools: 1,
    }
}
fn doc(user: bool, at: i64) -> Doc {
    Doc::from_message(Message {
        user,
        text: "metin".into(),
        at: Some(at),
        ..Default::default()
    })
}
fn told(docs: &[Doc]) -> Vec<Option<(u64, u64)>> {
    let spent = docs.iter().map(|doc| doc.spent.as_deref());
    spent
        .map(|s| s.map(|s| (s.stats.tokens.output, s.tools)))
        .collect()
}
const AT: i64 = 1_797_752_400;

#[test]
fn each_answer_gets_its_share_at_its_last_message() {
    let mut docs = [
        doc(true, AT),
        doc(false, AT + 5),
        doc(false, AT + 9),
        doc(true, AT + 100),
        doc(false, AT + 110),
    ];
    // Something was written along while the second answer ran.
    let turns = [
        turn(AT - 500, 1),
        turn(AT, 20),
        turn(AT + 101, 30),
        turn(AT + 105, 5),
    ];
    share(&mut docs, &turns, false, 0);
    assert_eq!(
        told(&docs),
        [None, None, Some((20, 1)), None, Some((35, 2))]
    );
    share(&mut docs, &turns, true, 0);
    assert_eq!(told(&docs), [None, None, Some((20, 1)), None, None]);
}

#[test]
fn a_question_of_this_window_may_be_logged_later_but_no_other_one() {
    let turns = [turn(AT + 30, 20)];
    let mut docs = [doc(true, AT), doc(false, AT + 40)];
    share(&mut docs, &turns, false, 0);
    assert_eq!(told(&docs), [None, None]);
    docs[0].input = Some(3);
    share(&mut docs, &turns, false, 0);
    assert_eq!(told(&docs), [None, Some((20, 1))]);
}

#[test]
fn the_log_is_asked_for_after_an_answer_and_only_once() {
    let (mut a, _) = App::new();
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.id = Some("a1".into());
    t.add_doc(doc(true, AT));
    t.add_doc(doc(false, AT + 5));
    t.turns_page(true);
    assert!(t.book_asked() && !t.book_asked());
    let ledger = Ledger {
        stats: stats(20),
        tools: vec![("Bash".into(), 16)],
        turns: vec![turn(AT, 20)],
        whole: true,
        ..Ledger::default()
    };
    // The answer for a chat that was left is not about this one.
    let act = |chat: &str| Act::Told(1, chat.into(), Some(Box::new(ledger.clone())));
    let _ = a.ledger_act(act("b2"));
    assert!(a.current().book.told.is_none());
    let _ = a.ledger_act(act("a1"));
    assert_eq!(told(&a.current().docs), [None, Some((20, 1))]);
    a.tab().turns_page(true);
    assert!(!a.tab().book_asked() && a.ledger_pulse().is_none());
    // It stands under the answer and beside the chat.
    (a.width, a.right, a.page) = (1366., true, Page::Chat);
    // Nobody needs the tools every day, so they are folded at first.
    assert!(a.detail_folded("tools"));
    let _ = a.update(crate::details::Act::Toggle("tools").into());
    assert!(!a.detail_folded("tools") && !a.detail_folded("spent"));
    let texts = Window::new().texts(&a);
    for words in ["30 token", "Bu sohbette harcanan", "Bash", "×16", "Araçlar"] {
        assert!(
            texts.iter().any(|t| t.contains(words)),
            "{words}: {texts:?}"
        );
    }
    // A new answer is asked about when it has ended.
    let t = a.tab();
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Soru".into(), None);
    t.turns_page(false);
    assert!(t.live().is_some());
    (t.busy, t.book.due) = (false, None);
    t.attempt().unwrap().finish(false, false, false);
    t.turns_page(false);
    assert!(t.book.due.is_some_and(|due| due > Instant::now()));
}

#[test]
fn an_assistant_without_a_log_tells_it_itself() {
    let (mut a, _) = App::new();
    let t = a.tab();
    t.chat.connection = Connection::OpenAI;
    t.state = Snapshot {
        stats: stats(7),
        ..Snapshot::default()
    };
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Soru".into(), None);
    t.turns_page(false);
    t.state.stats.tokens += stats(20).tokens;
    t.busy = false;
    t.attempt().unwrap().finish(false, false, false);
    t.turns_page(false);
    assert_eq!(told(&t.docs), [None, Some((20, 0))]);
    t.turns_page(false);
    assert_eq!(told(&t.docs), [None, Some((20, 0))]);
}

#[test]
fn hotspots_match_the_timestamp_even_when_only_the_last_page_is_loaded() {
    let docs = [doc(true, 960), doc(false, 962), doc(true, 1000)];
    assert!(hotspot_doc(&docs, 10).is_none());
    assert_eq!(hotspot_doc(&docs, 1000).unwrap().key, docs[2].key);
    assert!(hotspot_doc(&[doc(true, 3), doc(true, 3)], 3).is_none());
}

#[test]
#[ignore = "offline usage matching benchmark"]
fn match_usage_for_long_history() {
    let turns: Vec<_> = (0..5000).map(|n| turn(AT + 10 * n, n as u64)).collect();
    let mut docs: Vec<_> = turns[4500..]
        .iter()
        .flat_map(|t| [doc(true, t.at + 1), doc(false, t.at + 5)])
        .collect();
    let mut samples = Vec::new();
    for _ in 0..9 {
        let start = Instant::now();
        share(&mut docs, &turns, false, 0);
        samples.push(start.elapsed().as_micros());
        for (i, pair) in docs.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(pair[1].spent.as_ref().unwrap().stats, turns[4500 + i].stats);
        }
    }
    samples.sort_unstable();
    println!("1000 documents, 5000 turns median_us={}", samples[4]);
}

#[test]
fn usage_lookup_matches_a_linear_scan_even_with_ties_or_clock_changes() {
    for times in [
        &[][..],
        &[0],
        &[3, 3, 7, 7, 13],
        &[8, 4, 1, 1, 6],
        &[i64::MIN, i64::MAX],
    ] {
        let turns: Vec<_> = times.iter().map(|&t| turn(t, 1)).collect();
        let sorted = turns.is_sorted_by_key(|t| t.at);
        for at in (-3..20).chain([i64::MIN, i64::MAX]) {
            let expected = (0..turns.len()).min_by_key(|&i| turns[i].at.abs_diff(at));
            assert_eq!(
                nearest_turn(&turns, sorted, at),
                expected,
                "{times:?} @ {at}"
            );
        }
    }
}
