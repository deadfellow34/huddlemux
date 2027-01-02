use crate::{
    app::App,
    elsewhere::tests::{Terminal, look, texts},
};
use huddlemux_core::agents::{
    Agent,
    Status::{self, *},
};

/// The list of the turn that ends the chat, or of the one so many before it.
fn list(a: &App, back: usize) -> Vec<(&str, Status)> {
    let mut docs = a.current().docs.iter().rev().filter(|d| !d.user);
    let turn = docs.nth(back).and_then(|d| d.attempt.as_ref());
    let rows = turn.map(|a| a.agents.iter());
    let rows = rows.into_iter().flatten();
    rows.map(|a| (a.title.as_str(), a.status)).collect()
}

#[test]
fn the_sub_agents_of_a_terminal_stand_in_its_turn_and_go_on_after_it() {
    let log = Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    let mut a = log.open();
    log.asks("Paketleri incele");
    log.says("tool_use", "Bakıyorum.");
    let one = log.sends("a1", "Ödeme paketi");
    // Untimed agents are numbered as they are discovered. Directory
    // enumeration does not guarantee creation order.
    look(&mut a);
    assert_eq!(list(&a, 0), [("Ödeme paketi", Running)]);
    let two = log.sends("a2", "Kargo paketi");
    look(&mut a);
    let both = [("Ödeme paketi", Running), ("Kargo paketi", Running)];
    assert_eq!(list(&a, 0), both);
    let turn = a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .id;
    let _ = a.update(crate::app::Msg::AgentList(turn));

    // The turn is over, and one of them still works. That is nothing new.
    one.says("end_turn", "Tamam");
    log.says("end_turn", "Biri sürüyor.");
    look(&mut a);
    let left = [("Kargo paketi", Running), ("Ödeme paketi", Complete)];
    assert_eq!(list(&a, 0), left);
    let t = a.current();
    assert!(!t.runs_there() && t.crew_works() && !t.works());
    assert!(!t.fresh && !t.unread && t.docs.len() == 4);

    // Its end wakes the chat, without a question: the list goes along.
    two.says("end_turn", "Tamam");
    log.says("end_turn", "İkisi de bitti.");
    look(&mut a);
    let done = [("Ödeme paketi", Complete), ("Kargo paketi", Complete)];
    assert_eq!(list(&a, 0), done);
    assert_eq!(texts(&a).last(), Some(&(false, "İkisi de bitti.")));
    assert!(list(&a, 1).is_empty() && !a.current().crew_works());
    let turn = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
    assert!(turn.roster_open);
}

#[test]
fn a_chat_opened_later_shows_its_sub_agents_under_the_last_answer() {
    let log = Terminal::new();
    log.at(10, true, "Paketleri incele");
    let one = log.sends("a1", "Ödeme paketi");
    let two = log.sends("a2", "Kargo paketi");
    log.at(11, false, "Başladılar.");
    one.at(12, false, "Tamam");
    let mut a = log.open();
    look(&mut a);
    let rows = [("Kargo paketi", Running), ("Ödeme paketi", Complete)];
    assert_eq!(list(&a, 0), rows);
    let told = [
        (true, "Paketleri incele"),
        (false, "Başladılar."),
        (false, ""),
    ];
    assert_eq!(texts(&a), told);

    // After a new question what ended stays, and what works comes along.
    log.at(20, true, "Ne durumda?");
    look(&mut a);
    assert_eq!(list(&a, 0), rows[..1]);
    assert_eq!(list(&a, 1), rows[1..]);
    two.at(21, false, "Tamam");
    log.at(22, false, "Bitti.");
    look(&mut a);
    assert_eq!(list(&a, 0), [("Kargo paketi", Complete)]);
    assert_eq!(a.current().docs.len(), 5);
}

#[test]
fn a_command_leaves_what_has_ended_in_the_turn_before() {
    let log = Terminal::new();
    log.asks("Paketleri incele");
    let mut a = log.open();
    let one = log.sends("a1", "Ödeme paketi");
    let two = log.sends("a2", "Kargo paketi");
    one.says("end_turn", "Tamam");
    log.says("end_turn", "Biri sürüyor.");
    look(&mut a);
    assert_eq!(list(&a, 0).len(), 2);

    log.asks("<command-name>/effort</command-name>");
    look(&mut a);
    two.says("tool_use", "Hâlâ bakıyorum");
    look(&mut a);
    assert_eq!(list(&a, 0), [("Kargo paketi", Running)]);
    assert_eq!(list(&a, 1), [("Ödeme paketi", Complete)]);
    // It is woken again, and then it belongs to the turn in which it works.
    one.asks("Bir de şu");
    look(&mut a);
    one.says("end_turn", "Tamam");
    look(&mut a);
    let both = [("Kargo paketi", Running), ("Ödeme paketi", Complete)];
    assert_eq!(list(&a, 0), both);
}

#[test]
fn a_place_that_nobody_needs_any_more_is_gone() {
    let log = Terminal::new();
    log.asks("İncele");
    log.says("end_turn", "Başladı.");
    let one = log.sends("a1", "Ödeme paketi");
    let mut a = log.open();
    look(&mut a);
    assert_eq!(a.current().docs.len(), 3);
    log.asks("Sürüyor mu?");
    look(&mut a);
    let told = [
        (true, "İncele"),
        (false, "Başladı."),
        (true, "Sürüyor mu?"),
        (false, ""),
    ];
    assert_eq!(texts(&a), told);
    let t = a.tab();
    let height = t.heights.total();
    t.reflow();
    assert_eq!(t.heights.total(), height);
    one.says("tool_use", "Hâlâ bakıyorum");
    look(&mut a);
    assert_eq!(list(&a, 0), [("Ödeme paketi", Running)]);

    // Ortak goes on with the chat itself and does not know how it ends.
    a.tab().leave_terminal();
    assert_eq!(list(&a, 0), [("Ödeme paketi", Lost)]);
    assert!(!a.current().crew_works());
}

#[test]
fn what_a_command_has_started_is_not_lost_when_the_chat_goes_on_here() {
    let log = Terminal::new();
    log.asks("Ajanları başlat");
    log.says("end_turn", "Başlattım.");
    let mut a = log.open();
    let agent = |number, outside| {
        let text = format!(
            r#"{{"number":{number},"title":"a","status":"Çalışıyor","outside":{outside},"ms":0,"history":[]}}"#
        );
        Agent::decode(&huddlemux_core::json::parse(text.as_bytes()).unwrap()).unwrap()
    };
    a.tab().crew(Some(vec![agent(1, true), agent(2, false)]));
    assert_eq!(list(&a, 0).len(), 2);
    a.tab().leave_terminal();
    assert_eq!(list(&a, 0), [("a", Lost)], "only the one of the terminal");
}
