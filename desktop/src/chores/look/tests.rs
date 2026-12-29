//! A look at one piece of background work.
use super::super::tests::{app, arrive, chore, sees};
use super::*;
use crate::{testing::Window, worker::Output};
use huddlemux_core::{
    agents::Roster,
    json,
    stream::Event::{Agents, Chores as Left},
};
use iced::futures::{StreamExt, executor::block_on};

fn runs(a: &mut App, rows: Vec<Chore>) {
    let turn = a.current().turn;
    arrive(a, turn, Output::Notice(Left(rows)))
}
fn server() -> Chore {
    Chore {
        command: "cd web\nPORT=5173 npm run dev".into(),
        ..chore("b1", "Geliştirme sunucusunu başlat", 12)
    }
}
fn serial(a: &App) -> u64 {
    a.current().chores.look.as_ref().unwrap().serial
}
fn prints(a: &mut App, words: &str, cut: bool) {
    let printed = Printed {
        text: words.into(),
        cut,
    };
    let (tab, serial) = (a.current().id, serial(a));
    let _ = a.update(Act::Seen(tab, serial, Arc::new(Seen::Text(printed))).into());
}

#[test]
fn a_press_on_a_row_shows_the_whole_command_and_what_it_prints() {
    let (mut a, _asked) = app();
    runs(&mut a, vec![server(), chore("b2", "cargo watch", 1)]);
    let _ = a.update(Act::Show.into());
    assert!(!sees(&a, "PORT=5173"));
    let mut w = Window::new();
    w.settle_on(&mut a, "Geliştirme sunucusunu başlat");
    for words in ["PORT=5173 npm run dev", "Çıktı", "Durdur", "12 dakikadır"] {
        assert!(sees(&a, words), "{words}")
    }
    assert!(a.sheet(), "nothing behind it is reached");
    prints(&mut a, "hazır: http://localhost:5173", false);
    assert!(sees(&a, "hazır: http://localhost:5173") && !sees(&a, CUT));
    prints(&mut a, "sayfa yenilendi", true);
    assert!(sees(&a, "sayfa yenilendi") && sees(&a, CUT));
    // The words of an earlier window are not for this one.
    let tab = a.current().id;
    let old = Seen::None(UNTOLD);
    let _ = a.update(Act::Seen(tab, serial(&a) + 1, Arc::new(old)).into());
    assert!(sees(&a, "sayfa yenilendi"));
    let _ = a.update(Msg::Escape);
    assert!(!a.current().looks_at_chore());
}
#[test]
fn what_it_has_printed_stays_in_view_after_its_end() {
    let (mut a, _asked) = app();
    runs(&mut a, vec![server()]);
    let mut w = Window::new();
    w.settle_on(&mut a, "Arkada çalışıyor: Geliştirme sunucusunu başlat");
    prints(&mut a, "derlendi", false);
    runs(&mut a, vec![]);
    assert!(sees(&a, "Bitti") && sees(&a, "derlendi") && !sees(&a, "Durdur"));
    let (tab, serial) = (a.current().id, serial(&a));
    let _ = a.update(Act::Seen(tab, serial, Arc::new(Seen::None(UNTOLD))).into());
    assert!(sees(&a, "derlendi"), "its file may be gone");
}
#[test]
fn work_without_an_output_says_so() {
    let (mut a, _asked) = app();
    runs(&mut a, vec![chore("w", "03:15 · yeniden bak", 1)]);
    let _ = a.update(Act::Look("w".into()).into());
    assert!(sees(&a, UNTOLD) && !sees(&a, "Komut"));
    prints(&mut a, "", false);
    assert!(sees(&a, SILENT));
    runs(&mut a, vec![]);
    assert!(sees(&a, NEVER));
}
#[test]
fn the_other_computer_is_asked_once_more_after_the_end_and_again_after_a_lost_answer() {
    let (mut a, _asked) = app();
    runs(&mut a, vec![server()]);
    let _ = a.update(Act::Look("b1".into()).into());
    let tab = a.current().id;
    let rested = |a: &mut App, seconds: u64| {
        let open = a.tab().chores.look.as_mut().unwrap();
        open.asked = Instant::now().checked_sub(Duration::from_secs(seconds));
    };
    let answer = |words: &str| Ok(serde_json::json!({"command":"npm run dev","printed":words}));
    let (serial, name) = a.chore_due(true).unwrap();
    assert_eq!(name, "b1");
    rested(&mut a, 2);
    assert!(a.chore_due(true).is_none(), "its answer is awaited");
    rested(&mut a, 11);
    assert!(a.chore_due(true).is_some(), "that one got lost");
    a.chore_told(tab, serial, answer("bir"));
    assert!(a.chore_due(true).is_none(), "not so soon");
    runs(&mut a, vec![]);
    rested(&mut a, 2);
    assert!(a.chore_due(true).is_some());
    a.chore_told(tab, serial, answer("bir\nhata: kapı dolu"));
    assert!(sees(&a, "hata: kapı dolu") && sees(&a, "Bitti"));
    rested(&mut a, 60);
    assert!(a.chore_due(true).is_none(), "nothing more comes");
    // The list was only empty for a moment.
    runs(&mut a, vec![server()]);
    assert!(!sees(&a, "Bitti") && a.chore_due(true).is_some());
}
#[test]
fn an_output_that_cannot_be_read_is_not_awaited_for_ever() {
    let (mut a, _asked) = app();
    runs(&mut a, vec![server()]);
    let _ = a.update(Act::Look("b1".into()).into());
    let (serial, _) = a.chore_due(true).unwrap();
    let tab = a.current().id;
    a.chore_told(tab, serial, Err("Geçersiz istek".into()));
    assert!(sees(&a, UNREAD) && !sees(&a, READS));
    a.chore_told(tab, serial, Ok(serde_json::json!({"printed":"bir"})));
    assert!(sees(&a, "bir") && !sees(&a, UNREAD));
}
#[test]
fn a_workflow_leads_to_its_agents() {
    let (mut a, _asked) = app();
    let mut roster = Roster::default();
    let line = r#"{"type":"system","subtype":"task_progress","task_id":"w1","workflow_progress":[
        {"type":"workflow_agent","index":1,"label":"Haritalar","phaseTitle":"Bir","state":"done","agentId":"a1","startedAt":1},
        {"type":"workflow_agent","index":2,"label":"Yaratıklar","phaseTitle":"Bir","state":"progress","agentId":"a2","startedAt":1},
        {"type":"workflow_agent","index":3,"label":"Sesler","phaseTitle":"Bir","state":"start"}]}"#;
    roster.claude(&json::parse(line.as_bytes()).unwrap());
    arrive(&mut a, 1, Output::Notice(Agents(roster.rows)));
    let flow = Chore {
        workflow: true,
        ..chore("w1", "Su Nöbeti", 17)
    };
    runs(&mut a, vec![flow, chore("b2", "cargo watch", 1)]);
    let _ = a.update(Act::Show.into());
    assert!(sees(&a, "1/3 ajan bitti, 1 çalışıyor") && sees(&a, "Sırada"));
    let mut w = Window::new();
    w.settle_on(&mut a, "Su Nöbeti");
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!(sheet.row.title, "Yaratıklar", "the one that works");
    assert!(!a.current().looks_at_chore());
    let (turn, row) = (sheet.turn, sheet.row.clone());
    assert!(!a.current().may_stop(turn, &row), "only all of them end");
}
#[test]
fn the_output_is_read_again_while_the_command_runs_and_once_after_it() {
    let file = std::env::temp_dir().join(format!("ortak-look-{}", std::process::id()));
    std::fs::write(&file, "bir\n").unwrap();
    let asked = |over| {
        Arc::new(Asked {
            tab: 1,
            serial: 2,
            log: Log::File(file.clone()),
            over,
        })
    };
    let words = |msg: Option<Msg>| match msg {
        Some(Msg::Chore(Act::Seen(1, 2, seen))) => match &*seen {
            Seen::Text(told) => told.text.clone(),
            other => format!("{other:?}"),
        },
        _ => "bitti".into(),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let mut news = Box::pin(told(&asked(false)));
    assert_eq!(words(block_on(news.next())), "bir");
    std::fs::write(&file, "bir\niki\n").unwrap();
    assert_eq!(words(block_on(news.next())), "bir\niki");
    let mut last = Box::pin(told(&asked(true)));
    assert_eq!(words(block_on(last.next())), "bir\niki");
    assert_eq!(words(block_on(last.next())), "bitti");
    std::fs::remove_file(file).unwrap();
}
