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
fn only_the_selected_agents_detail_can_fill_in_a_missing_task() {
    let (mut a, host) = crew(true);
    Window::new().settle_on(&mut a, "Kargo paketi");
    host.says(json!({"agent":{"number":2},"task":"Different agent",
        "entries":[{"user":true, "text":"Different agent log"}]}));
    later(&mut a);
    assert_eq!(asked(&host)[0]["task"], true);
    assert!(
        !Window::new()
            .texts(&a)
            .join("\n")
            .contains("Different agent")
    );
    host.says(json!({"agent":{"number":1},"task":"Check the shipment","none":true}));
    later(&mut a);
    assert!(
        Window::new()
            .texts(&a)
            .join("\n")
            .contains("Check the shipment")
    );
    asked(&host);
    host.says(json!({"agent":{"number":1},"entries":[{"user":false,"text":"Done"}],"sealed":true}));
    later(&mut a);
    assert_eq!(asked(&host)[0]["task"], false);
    let shown = Window::new().texts(&a).join("\n");
    assert!(shown.contains("Check the shipment"), "{shown}");
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!(sheet.docs.last().unwrap().raw, "Done");
    assert!(!shown.contains("şifreli saklıyor"));
}

#[test]
fn an_early_follow_up_does_not_replace_the_original_assignment() {
    let (mut a, host) = crew(true);
    Window::new().settle_on(&mut a, "Kargo paketi");
    host.says(json!({"agent":{"number":1},"sealed":true,
        "entries":[{"user":true,"text":"Include the tests"}]}));
    later(&mut a);
    let before = Window::new().texts(&a).join("\n");
    assert!(
        before.contains("şifreli saklıyor") && before.contains("Ek talimat"),
        "{before}"
    );
    asked(&host);
    host.says(json!({"agent":{"number":1},"task":"Check the shipment","entries":[],"sealed":true}));
    later(&mut a);
    assert_eq!(asked(&host)[0]["task"], true);
    let after = Window::new().texts(&a).join("\n");
    assert!(!after.contains("şifreli saklıyor"));
    assert_eq!(after.matches("Check the shipment").count(), 1, "{after}");
    assert_eq!(after.matches("Include the tests").count(), 1, "{after}");
    assert!(after.find("Check the shipment") < after.find("Include the tests"));
}

#[test]
fn a_task_that_nobody_can_read_is_shown_in_the_words_of_the_sub_agent() {
    let (mut a, host) = crew(true);
    Window::new().settle_on(&mut a, "Kargo paketi");
    host.says(json!({"agent":{"number":1},"sealed":true,"entries":[
            {"user":false,"kind":"remark","text":"Task: Kargo paketini yalnızca oku."}]}));
    later(&mut a);
    host.says(json!({"agent":{"number":1},"sealed":true,
        "entries":[{"user":false,"text":"Task: temiz"}]}));
    later(&mut a);
    let shown = Window::new().texts(&a).join("\n");
    assert!(!shown.contains("şifreli saklıyor"), "{shown}");
    assert!(shown.contains("kendi sözleriyle") && !shown.contains("Task: Kargo"));
    assert!(shown.contains("Kargo paketini yalnızca oku."), "{shown}");
    let sheet = a.current().aides.open.as_ref().unwrap();
    let last = &sheet.docs.last().unwrap().raw;
    assert_eq!(last, "Task: temiz", "only the first words are the task");
    // After a lost connection all of it is told once more.
    a.tab().aides.open.as_mut().unwrap().anew();
    host.says(json!({"agent":{"number":1},"sealed":true,"entries":[
        {"user":false,"text":"Task: Kargo paketini yalnızca oku.\n\nPaket temiz."}]}));
    later(&mut a);
    let shown = Window::new().texts(&a).join("\n");
    assert_eq!(shown.matches("Kargo paketini yalnızca oku.").count(), 1);
    let sheet = a.current().aides.open.as_ref().unwrap();
    // One that needs no tool answers in the same message.
    assert_eq!(sheet.docs.last().unwrap().raw, "Paket temiz.");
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
    assert!(!texts.contains("şifreli saklıyor"));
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
