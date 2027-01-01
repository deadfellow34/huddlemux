use super::*;
use crate::testing::{Window, answers};
use serde_json::{Value, json};

fn id(n: u32) -> String {
    format!("{n:08x}-1111-4222-8333-444455556666")
}
fn run(a: &mut App, act: Act) {
    let task = a.update(act.into());
    after(a, task)
}
fn after(a: &mut App, task: Task<Msg>) {
    for msg in answers(task) {
        let task = a.update(msg);
        after(a, task)
    }
}
fn state() -> State {
    State {
        days: 30,
        folder: Some((8 * GB, 1240)),
        soon: 15,
        ..State::default()
    }
}
fn value(text: String) -> Value {
    serde_json::from_str(&text).unwrap()
}
fn texts(a: &mut App) -> Vec<String> {
    a.page = crate::app::Page::Settings;
    a.preferences = SettingsTab::Storage;
    a.settings_index = false;
    Window::new().texts(a)
}
fn has(texts: &[String], word: &str) -> bool {
    texts.iter().any(|t| t.contains(word))
}
fn far(a: &mut App) {
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    for link in a.ssh.links.values_mut() {
        link.features.push(storage::FEATURE.into())
    }
}
fn office(a: &App) -> String {
    a.storage_places().pop().unwrap().id
}
/// The connection of the open chat; what it was asked for is in `heard`.
fn said(heard: &Value) -> Vec<&str> {
    let key = |key: &'static str| heard[key].as_str();
    ["op", "action"].into_iter().filter_map(key).collect()
}

#[test]
fn every_connected_computer_has_its_own_settings_on_the_page() {
    let mut a = App::new().0;
    far(&mut a);
    let there = State {
        days: 90,
        source: settings::Source::User,
        folder: Some((3 * GB, 77)),
        archive: true,
        packed: 12,
        room: 80 << 20,
        ..State::default()
    };
    let heard = a.far_tells_back(move |_| value(there.encode()));
    run(&mut a, Act::Told(HERE.into(), Ok(state())));
    let look = a.update(Msg::Preferences(SettingsTab::Storage));
    after(&mut a, look);
    let page = texts(&mut a);
    for words in [
        "Bu bilgisayar",
        "8,0 GB · 1240 sohbet",
        "15 sohbet bu hafta silinecek.",
        "Ofis",
        "3,0 GB · 77 sohbet",
        "Sıkıştırılmış 12 sohbet var",
    ] {
        assert!(has(&page, words), "{words}: {page:?}");
    }
    let heard = heard.lock().unwrap();
    assert_eq!(said(&heard[0]), [storage::FEATURE, "state"]);
}
#[test]
fn a_choice_that_costs_chats_is_asked_about_first() {
    let mut a = App::new().0;
    far(&mut a);
    let plan = Plan {
        chats: 340,
        bytes: 3 * GB,
        over: 0,
    };
    let heard = a.far_tells_back(move |v| match v["action"].as_str() {
        Some("plan") => value(plan.encode()),
        _ => value(
            State {
                limit: 5 * GB,
                ..state()
            }
            .encode(),
        ),
    });
    let place = office(&a);
    run(&mut a, Act::Told(place.clone(), Ok(state())));
    run(&mut a, Act::Pick(place.clone(), limit(5 * GB)));
    assert!(matches!(a.extra.card, Some(extra::Card::Storage(_))));
    let actions = |heard: &Vec<Value>| -> Vec<String> {
        heard
            .iter()
            .map(|v| v["action"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(actions(&heard.lock().unwrap()), ["plan"]);
    let card = Window::new().texts(&a);
    assert!(has(&card, "En eski 340 sohbet (3,0 GB)") && has(&card, "Sıkıştır"));
    // Leaving it changes nothing.
    let _ = a.update(extra::Act::Leave.into());
    assert_eq!(heard.lock().unwrap().len(), 1);
    run(&mut a, Act::Sure(false));
    assert_eq!(heard.lock().unwrap().len(), 1);

    run(&mut a, Act::Pick(place.clone(), limit(5 * GB)));
    run(&mut a, Act::Sure(true));
    let heard = heard.lock().unwrap();
    let set = heard.last().unwrap();
    assert_eq!(set["change"], json!({"limit": 5 * GB, "archive": true}));
    assert_eq!(
        (set["action"].as_str(), set["sure"].as_bool()),
        (Some("set"), Some(true))
    );
    let known = &a.extra.storage.0[&place];
    assert_eq!(known.state.as_ref().unwrap().limit, 5 * GB);
}
#[test]
fn a_choice_that_costs_nothing_counts_at_once() {
    let mut a = App::new().0;
    far(&mut a);
    let heard = a.far_tells_back(|v| match v["action"].as_str() {
        Some("plan") => value(Plan::default().encode()),
        _ => value(state().encode()),
    });
    let place = office(&a);
    run(
        &mut a,
        Act::Pick(place.clone(), days(Some(settings::NEVER))),
    );
    let on = Change {
        archive: Some(true),
        ..Change::default()
    };
    run(&mut a, Act::Pick(place, on));
    assert!(a.extra.card.is_none());
    let heard = heard.lock().unwrap();
    let set: Vec<_> = heard.iter().filter(|v| v["action"] == "set").collect();
    assert_eq!(set[0]["change"], json!({"days": settings::NEVER}));
    assert_eq!(set[1]["change"], json!({"archive": true}));
    assert!(set.iter().all(|v| v["sure"] == false));
}
#[test]
fn open_and_pinned_chats_are_named_with_every_question() {
    let mut a = App::new().0;
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().chat.id = Some(id(1));
    a.prefs.pinned = vec![format!("Claude Code:{}", id(2)), format!("Codex:{}", id(3))];
    let mut here = a.storage_keeps(HERE);
    here.sort();
    assert_eq!(crate::notes::key_of(Connection::Claude, ""), "Claude Code:");
    assert_eq!(here, [id(1), id(2)]);
    far(&mut a);
    let place = office(&a);
    a.tab().chat.id = Some(id(4));
    a.tab().chat.connection = Connection::Claude;
    a.prefs
        .pinned
        .push(format!("{place}/Claude Code:{}", id(5)));
    let mut there = a.storage_keeps(&place);
    there.sort();
    assert_eq!(there, [id(4), id(5)]);
    let heard = a.far_tells_back(|_| value(state().encode()));
    let task = a.storage_remind();
    after(&mut a, task);
    let heard = heard.lock().unwrap();
    assert_eq!(said(&heard[0]), [storage::FEATURE, "sweep"]);
    assert_eq!(heard[0]["keep"].as_array().unwrap().len(), 2);
}
#[test]
fn a_computer_is_reminded_only_now_and_then() {
    let mut a = App::new().0;
    far(&mut a);
    let heard = a.far_tells_back(|_| value(state().encode()));
    for _ in 0..3 {
        let task = a.storage_remind();
        after(&mut a, task);
    }
    assert_eq!(heard.lock().unwrap().len(), 1);
}
#[test]
fn a_chat_that_is_pinned_meanwhile_is_told_soon() {
    let mut a = App::new().0;
    far(&mut a);
    let place = office(&a);
    let heard = a.far_tells_back(|_| value(state().encode()));
    let remind = |a: &mut App| {
        let task = a.storage_remind();
        after(a, task);
        heard.lock().unwrap().len()
    };
    let pin = format!("{place}/Claude Code:{}", id(7));
    assert_eq!(remind(&mut a), 1);
    a.prefs.pinned.push(pin);
    assert_eq!((remind(&mut a), remind(&mut a)), (2, 2));
    // That one more may go is no news that hurries.
    a.prefs.pinned.clear();
    assert_eq!(remind(&mut a), 2);
    assert_eq!(heard.lock().unwrap()[1]["keep"], json!([id(7)]));
}
#[test]
fn turning_the_archive_off_is_asked_about_when_chats_go_for_good() {
    let mut a = App::new().0;
    far(&mut a);
    let plan = Plan {
        chats: 12,
        bytes: GB,
        over: 0,
    };
    let heard = a.far_tells_back(move |v| match v["action"].as_str() {
        Some("plan") => value(plan.encode()),
        _ => value(state().encode()),
    });
    let place = office(&a);
    let on = State {
        archive: true,
        limit: 5 * GB,
        ..state()
    };
    run(&mut a, Act::Told(place.clone(), Ok(on)));
    let off = Change {
        archive: Some(false),
        ..Change::default()
    };
    run(&mut a, Act::Pick(place, off));
    let card = Window::new().texts(&a);
    assert!(has(&card, "Silinen sohbet geri gelmez.") && has(&card, "Sil"));
    run(&mut a, Act::Sure(false));
    let heard = heard.lock().unwrap();
    assert_eq!(heard.last().unwrap()["change"], json!({"archive": false}));
    assert_eq!(heard.last().unwrap()["sure"], true);
}
#[test]
fn the_hint_comes_once_for_each_computer_and_only_while_nothing_is_chosen() {
    let mut a = App::new().0;
    let place = String::from(HERE);
    let chosen = State {
        archive: true,
        ..state()
    };
    run(&mut a, Act::Told(place.clone(), Ok(chosen)));
    assert!(a.toast.is_none());
    run(&mut a, Act::Told(place.clone(), Ok(state())));
    let words = a.toast.take().unwrap().words();
    assert_eq!(
        words,
        "Claude 30 gün dokunulmayan sohbetleri siliyor. 15 sohbet bu hafta silinecek."
    );
    run(&mut a, Act::Told(place, Ok(state())));
    assert!(a.toast.is_none());
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(kept.old_chats, [HERE], "also after a restart");
    far(&mut a);
    let place = office(&a);
    run(&mut a, Act::Told(place, Ok(state())));
    assert!(
        a.toast
            .take()
            .unwrap()
            .words()
            .starts_with("Ofis: Claude 30 gün")
    );
    run(&mut a, Act::Open);
    assert_eq!(a.preferences, SettingsTab::Storage);
}
#[test]
fn an_older_huddlemux_there_is_named_and_asked_nothing() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let heard = a.far_tells_back(|_| value(state().encode()));
    let task = a.storage_remind();
    after(&mut a, task);
    run(&mut a, Act::Look);
    assert!(heard.lock().unwrap().is_empty());
    assert!(has(&texts(&mut a), "Uzak bilgisayardaki Huddlemux"));
}
#[test]
fn a_number_of_ones_own_is_taken_when_claude_takes_it() {
    assert_eq!(typed_days("45"), Some(days(Some(45))));
    assert_eq!(typed_limit("8"), Some(limit(8 * GB)));
    for bad in ["", "0", "3651", "99999"] {
        assert_eq!(typed_days(bad), None, "{bad}");
    }
    assert_eq!((typed_limit(""), typed_limit("0")), (None, None));
    assert_eq!(digits("1a2 GB"), "12");
    let mut a = App::new().0;
    run(&mut a, Act::Told(HERE.into(), Ok(state())));
    run(&mut a, Act::Days(HERE.into(), Some("45x".into())));
    assert_eq!(a.extra.storage.0[HERE].days.as_deref(), Some("45"));
    assert!(has(&texts(&mut a), "Uygula"));
    run(&mut a, Act::Days(HERE.into(), None));
    assert!(!has(&texts(&mut a), "Uygula"));
}

#[test]
fn audit_confirm_compress_pins_choice() {
    let mut a = App::new().0;
    far(&mut a);
    let heard = a.far_tells_back(|v| {
        if v["action"] == "plan" {
            value(
                Plan {
                    chats: 3,
                    bytes: GB,
                    over: 0,
                }
                .encode(),
            )
        } else {
            value(state().encode())
        }
    });
    let p = office(&a);
    run(
        &mut a,
        Act::Told(
            p.clone(),
            Ok(State {
                archive: true,
                ..state()
            }),
        ),
    );
    run(&mut a, Act::Pick(p.clone(), limit(5 * GB)));
    run(&mut a, Act::Told(p, Ok(state())));
    let mut w = Window::new();
    for m in w.clicked(&a, "Sıkıştır") {
        let task = a.update(m);
        after(&mut a, task)
    }
    let calls = heard.lock().unwrap();
    let set = calls.last().unwrap();
    assert_eq!(set["action"], "set");
    assert_eq!(set["sure"], true);
    assert_eq!(set["change"]["archive"], true, "payload {set}");
}
