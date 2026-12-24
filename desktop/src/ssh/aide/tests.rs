use super::{
    super::follow::tests::{Host, agent, app, pulse, settle, told},
    *,
};
use crate::{aide::Act, testing::Window};
use huddlemux_core::time;

/// A second goes by for the sheet, and the terminal is not asked about.
fn later(a: &mut App) {
    if let Some(sheet) = &mut a.tab().aides.open {
        sheet.far.at = None
    }
    let ask = a.aide_due();
    let ask = ask.map(|(id, op, req)| a.ssh_request(id, op, req));
    let task = ask.unwrap_or_else(Task::none);
    settle(a, task)
}
/// A terminal there works with a sub-agent.
fn crew(knows: bool) -> (App, Host) {
    let (mut a, host) = app(true);
    if knows {
        let link = a.ssh.links.values_mut().next().unwrap();
        link.features.push(FEATURE.into())
    }
    let mut news = told("runs", &[(true, "Paketlere bak")]);
    news["agents"] = agent("Çalışıyor");
    host.says(news);
    pulse(&mut a);
    a.left = false;
    a.tab().attempt().unwrap().roster_open = true;
    host.asked();
    (a, host)
}
fn asked(host: &Host) -> Vec<Value> {
    let all = host.asked().into_iter();
    all.filter(|v| v["op"] == FEATURE).collect()
}

#[test]
fn a_sub_agent_of_another_computer_is_read_there() {
    let (mut a, host) = crew(true);
    Window::new().settle_on(&mut a, "Kargo paketi");
    let step = json!({"id":"t1","kind":"Bash","detail":"ls","status":"Çalışıyor","duration":null});
    let now = time::now() + 3600;
    host.says(
        json!({"agent":{},"more":false,"cut":false,"sealed":false,"now":now,"entries":[
            {"user":true,"at":now - 9,"text":"Kargoya bak"},
            {"user":false,"at":now - 8,"step":step},
            {"user":false,"at":now - 8,"kind":"yeni"}
        ]}),
    );
    later(&mut a);
    let first = asked(&host);
    assert_eq!(first.len(), 1);
    assert_eq!(
        (&first[0]["agent"], &first[0]["first"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(first[0]["there"], true);
    let texts = Window::new().texts(&a).join("\n");
    assert!(texts.contains("Kargoya bak"), "{texts}");
    assert!(!texts.contains("Durdur\n"), "only the terminal can stop it");
    host.says(json!({"entries":[{"user":false,"text":"Kargo temiz"}],"now":now}));
    later(&mut a);
    assert_eq!(asked(&host)[0]["first"], false);
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!(
        (sheet.docs.len(), sheet.docs[1].raw.as_str()),
        (2, "Kargo temiz")
    );
    let _ = a.update(Act::Leave.into());
    later(&mut a);
    assert!(asked(&host).is_empty(), "nobody looks at it");
}
#[test]
fn the_sheet_goes_along_when_somebody_asks_again_in_the_terminal() {
    let (mut a, host) = crew(true);
    Window::new().settle_on(&mut a, "Kargo paketi");
    host.says(json!({"entries":[{"user":true,"text":"Kargoya bak"}]}));
    later(&mut a);
    host.asked();
    let mut news = told("runs", &[(false, "Bakıyorum."), (true, "Ne durumda?")]);
    news["agents"] = agent("Çalışıyor");
    host.says(news);
    pulse(&mut a);
    let t = a.current();
    let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
    assert_eq!(last.agents.len(), 1);
    assert_eq!(t.aides.open.as_ref().unwrap().turn, last.id);
    host.asked();
    host.says(json!({"entries":[{"user":false,"text":"Kargo temiz"}]}));
    later(&mut a);
    let next = asked(&host);
    assert_eq!((next.len(), &next[0]["first"]), (1, &json!(false)));
    host.says(json!({"agents":agent("Tamamlandı")}));
    pulse(&mut a);
    let _ = a.update(Msg::Minute);
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert!(!sheet.row.status.live() && sheet.docs[1].raw == "Kargo temiz");
}
#[test]
fn an_older_ortak_there_leaves_the_row_as_it_was() {
    let (mut a, host) = crew(false);
    Window::new().settle_on(&mut a, "Kargo paketi");
    assert!(a.current().aides.open.is_none());
    let t = a.current();
    let turn = t.docs.last().unwrap().attempt.as_ref().unwrap();
    assert_eq!(turn.selected, Some(1));
    later(&mut a);
    assert!(asked(&host).is_empty());
}
#[test]
fn one_of_an_earlier_message_is_not_looked_for() {
    let (mut a, host) = crew(true);
    let t = a.tab();
    let turn = t.docs.last().unwrap().attempt.as_ref().unwrap().id;
    t.leave_terminal();
    t.turn += 1;
    let _ = a.update(Act::Open(turn, 1).into());
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!(sheet.source, Source::None(EARLIER));
    later(&mut a);
    assert!(asked(&host).is_empty());
}
