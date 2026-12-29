//! Broken files, other versions, and values that no window would write.
use super::*;

/// A look with answers of its own.
fn round(pc: &Pc, m: &Middle, ask: Ask<'_>) -> Result<Option<Done>, String> {
    let round = Round {
        home: &pc.home.0,
        place: PLACE,
        side: None,
        busy: &pc.busy,
        now: m.now.get(),
        ask,
    };
    round.run()
}

#[test]
fn values_that_are_none_change_nothing_and_are_not_written_over() {
    let (m, a, _) = two();
    let before = a.map();
    let bad = [
        ("desktop/colors", json!({"theme":999,"night":1,"day":2})),
        ("desktop/face", json!({"face":7})),
        ("desktop/code-face", json!({"code_face":"a\u{1b}[31m"})),
        ("desktop/width", json!({"chat_width":-4})),
        ("desktop/clock", json!("evet")),
        ("desktop/cap", json!({"cap":"x".repeat(5000)})),
        ("desktop/language", json!({"language":"klingon"})),
        (
            "desktop/usual",
            json!({"usual":{"partner":"/sub claude --yolo","rows":[]}}),
        ),
        ("persona/tone", json!("evil")),
        ("persona/rules", json!("x".repeat(9000))),
        ("persona/notes", json!({"a":1})),
        ("prompt/diff", json!({"name":"diff","text":"x"})),
        ("prompt/ad", json!({"name":"başka","text":"x"})),
        (
            "prompt/kod",
            json!({"name":"kod","text":"a\u{1b}]0;x\u{7}"}),
        ),
        ("prompt/yol", json!({"name":"../yol","text":"x"})),
    ];
    for (key, value) in &bad {
        m.put(key, value.clone())
    }
    let came = a.round(&m).came;
    assert!(came.is_empty(), "{came:?}");
    assert_eq!(a.map(), before);
    assert!(a.prompts().is_empty() && a.person() == Persona::default());
    a.round(&m);
    for (key, value) in &bad {
        assert_eq!(m.says(key), *value, "{key}");
    }
    // Once it is changed here, it is a setting again.
    a.change(&m, |p| p.theme = 3);
    a.round(&m);
    assert_eq!(m.says("desktop/colors")["theme"], 3);
}
#[test]
fn what_only_a_later_version_knows_stays_with_its_setting() {
    let (m, a, b) = two();
    let mut depth = m.says("desktop/depth");
    depth["summary"] = json!(false);
    depth["later"] = json!({"a":[1,2]});
    m.put("desktop/depth", depth);
    m.put("desktop/later", json!({"later":1}));
    m.put("later/thing", json!("x"));
    a.round(&m);
    b.round(&m);
    assert!(!a.prefs().summary);
    a.change(&m, |p| p.summary = true);
    a.round(&m);
    let depth = m.says("desktop/depth");
    assert_eq!(
        (&depth["summary"], &depth["later"]),
        (&json!(true), &json!({"a":[1,2]}))
    );
    b.round(&m);
    assert!(b.prefs().summary);
    assert_eq!(m.says("desktop/later"), json!({"later":1}));
    assert_eq!(m.says("later/thing"), "x");
    // Neither is it told again and again.
    let rev = m.file()["rev"].clone();
    a.round(&m);
    b.round(&m);
    assert_eq!(m.file()["rev"], rev);
}
#[test]
fn an_older_version_does_not_take_away_what_it_does_not_have() {
    let (m, a, _) = two();
    // Its file has nothing of the newer entries, and one that nobody knows.
    a.write(&m, "desktop.json", r#"{"theme":3,"yarın":{"a":1}}"#);
    a.round(&m);
    assert_eq!(m.says("desktop/colors")["theme"], 3);
    m.put("desktop/clock", json!({"clock":false}));
    a.round(&m);
    assert_eq!(
        (&a.map()["yarın"], &a.map()["clock"]),
        (&json!({"a":1}), &json!(false))
    );
}
#[test]
fn a_broken_file_here_says_nothing_to_the_other_computer() {
    let (m, a, b) = two();
    a.shelf(&m, prompt("özet", "Bunu özetle."));
    a.round(&m);
    b.round(&m);
    for name in ["desktop.json", "persona.json", "desktop-shelf.json"] {
        let old = fs::read(a.home.0.join(name)).ok();
        a.write(&m, name, "{\"theme\":");
        let why = a.try_with(&m, None).unwrap_err();
        assert!(why.contains(name), "{why}");
        match old {
            Some(old) => fs::write(a.home.0.join(name), old).unwrap(),
            None => fs::remove_file(a.home.0.join(name)).unwrap(),
        }
    }
    // A file that is gone is no wish to lose everything on both sides.
    fs::remove_file(a.home.0.join("desktop-shelf.json")).unwrap();
    b.shelf(&m, prompt("yeni", "Yeni."));
    b.round(&m);
    for pc in [&a, &b, &a, &b] {
        pc.round(&m);
    }
    assert_eq!((a.prompts().len(), b.prompts().len()), (2, 2));
}
#[test]
fn settings_that_all_go_back_at_once_are_not_taken_for_a_wish() {
    let (m, a, b) = two();
    a.change(&m, |p| {
        (p.theme, p.clock, p.motion) = (3, false, false);
        p.pinned = (0..6)
            .map(|n| format!("{PLACE}/Claude Code:c{n}"))
            .collect()
    });
    a.personal(&m, |p| p.name = "Deniz".into());
    a.round(&m);
    b.round(&m);
    // The file was broken, and the window has written its own over it.
    let mut all = Prefs::default().map();
    all.insert("zoom".into(), json!(110));
    a.write(&m, "desktop.json", &Value::Object(all).to_string());
    let asked = a.try_with(&m, None).unwrap().asks.unwrap();
    assert_eq!(asked, ["Saatleri göster", "Tema ve renkler", "Geçişler"]);
    b.round(&m);
    assert_eq!((b.prefs().theme, b.prefs().pinned.len()), (3, 6));
    a.try_with(&m, Some(Side::There)).unwrap();
    let p = a.prefs();
    assert_eq!((p.theme, p.pinned.len(), p.zoom), (3, 6, 110));
    // Or it was meant so.
    a.change(&m, |p| (p.theme, p.clock, p.motion) = (0, true, true));
    a.try_with(&m, Some(Side::Here)).unwrap();
    b.round(&m);
    assert_eq!((b.prefs().theme, b.prefs().clock), (0, true));
    assert!(a.round(&m).asks.is_none());
}
#[test]
fn a_change_made_in_the_same_moment_is_not_lost() {
    let (m, a, b) = two();
    a.change(&m, |p| p.theme = 3);
    a.shelf(&m, prompt("özet", "A"));
    a.personal(&m, |p| p.rules = "A".into());
    a.round(&m);
    // B asks, and before the answer is written somebody changes the same settings here.
    let ask = |v| {
        let told = m.answer(v);
        b.change(&m, |p| p.theme = 5);
        b.shelf(&m, prompt("özet", "B"));
        b.personal(&m, |p| p.rules = "B".into());
        told
    };
    round(&b, &m, &ask).unwrap();
    assert_eq!((b.prefs().theme, b.person().rules.as_str()), (5, "B"));
    assert_eq!(b.prompts(), [("özet".into(), "B".into())]);
    b.round(&m);
    a.round(&m);
    assert_eq!((a.prefs().theme, a.person().rules.as_str()), (5, "B"));
    assert_eq!(a.prompts(), b.prompts());
}
#[test]
fn an_endless_or_huge_answer_comes_to_an_end() {
    let (m, a, _) = two();
    let before = (a.map(), a.state());
    let count = Cell::new(0);
    let item = |n: usize| json!({"key":format!("chat/Claude Code:{n}"),"n":n + 1,"v":null});
    let endless = |_| {
        count.set(count.get() + 1);
        let n = count.get();
        Ok(json!({"id":format!("x{n}"),"rev":9,"more":true,"items":[item(n % 5)]}))
    };
    assert!(round(&a, &m, &endless).is_err());
    assert!(count.get() < 100);
    let huge = |_| {
        let items: Vec<_> = (0..9000).map(item).collect();
        Ok(json!({"id":before.1.doc,"rev":9999,"more":true,"items":items}))
    };
    assert!(round(&a, &m, &huge).is_err());
    assert_eq!((a.map(), a.state()), before);
}
#[test]
fn more_chats_than_there_is_room_for_harm_nobody() {
    let (m, a, b) = two();
    let own = r#"{"chats":[{"key":"Codex:x","name":"Yerel"}]}"#;
    a.write(&m, "desktop-chats.json", own);
    let mark = |n: usize| json!({"name":format!("Ad {n}"),"folder":"","tint":0,"pin":true});
    let mut file = m.file();
    let rev = file["rev"].as_u64().unwrap() as usize;
    for n in 0..3000 {
        let item = json!({"n":rev + n + 1,"at":1,"v":mark(n)});
        file["items"][format!("chat/Claude Code:{n:05}")] = item
    }
    file["rev"] = json!(rev + 3000);
    fs::write(m.path(), file.to_string()).unwrap();
    a.round(&m);
    b.round(&m);
    let notes = fs::read_to_string(a.home.0.join("desktop-chats.json")).unwrap();
    assert!(notes.contains("Yerel"));
    assert_eq!(a.prefs().pinned.len(), 2000);
    // Those that did not fit stay over there.
    a.round(&m);
    b.round(&m);
    assert_eq!(m.says("chat/Claude Code:02999"), mark(2999));
    assert_eq!(b.prefs().pinned.len(), 2000);
}
#[test]
fn a_file_that_is_broken_or_new_over_there_is_filled_again() {
    let (m, a, b) = two();
    a.change(&m, |p| p.theme = 3);
    a.round(&m);
    b.round(&m);
    fs::write(m.path(), "{\"v\":1,\"items\":").unwrap();
    a.round(&m);
    assert_eq!(m.says("desktop/colors")["theme"], 3);
    let old = a.state();
    assert!(!old.doc.is_empty() && old.doc == m.file()["id"]);
    b.round(&m);
    assert_eq!(b.state().doc, old.doc);
    // Somebody took it away, and both have changed something meanwhile.
    fs::remove_file(m.path()).unwrap();
    m.wait(60);
    a.change(&m, |p| p.clock = false);
    b.change(&m, |p| p.motion = false);
    for pc in [&a, &b, &a] {
        pc.round(&m);
    }
    for pc in [&a, &b] {
        let p = pc.prefs();
        assert_eq!((p.theme, p.clock, p.motion), (3, false, false));
    }
}
#[test]
fn what_this_computer_remembers_may_be_broken_too() {
    let (m, a, _) = two();
    fs::write(a.home.0.join("desktop-sync.json"), "[").unwrap();
    assert!(!a.state().on, "nothing is shared without being asked for");
    assert!(round(&a, &m, &|v| m.answer(v)).unwrap().is_none());
}
#[test]
fn an_answer_that_makes_no_sense_is_an_error() {
    let (m, a, _) = two();
    let before = (a.map(), a.state());
    let answers = [
        json!(null),
        json!({}),
        json!({"id":"x".repeat(100),"rev":1,"more":false,"items":[]}),
        json!({"id":"x","rev":1,"more":false,"items":[{"key":"desktop/clock"}]}),
        json!({"id":"x","rev":1,"more":false,"items":[{"key":"a/b","n":9,"v":1}]}),
        json!({"id":before.1.doc,"rev":9,"more":true,"items":[]}),
    ];
    for answer in answers {
        assert!(round(&a, &m, &|_| Ok(answer.clone())).is_err(), "{answer}");
    }
    assert_eq!((a.map(), a.state()), before);
}
#[test]
fn more_prompts_than_there_is_room_for_do_not_push_the_others_out() {
    let (m, a, b) = two();
    for n in 0..60 {
        a.shelf(&m, prompt(&format!("a{n}"), &"uzun ".repeat(4000)));
        b.shelf(&m, prompt(&format!("b{n}"), "B"));
    }
    // More than one request and one answer.
    a.round(&m);
    let done = b.round(&m);
    assert_eq!(b.prompts().len(), 100);
    assert_eq!(done.here.left.len(), 20);
    a.round(&m);
    a.round(&m);
    assert_eq!(a.prompts().len(), 100);
    // Those without room are not taken away on the other side.
    b.round(&m);
    a.round(&m);
    let own = |pc: &Pc, front: char| {
        let all = pc.prompts();
        all.iter()
            .filter(|(name, _)| name.starts_with(front))
            .count()
    };
    assert_eq!((own(&a, 'a'), own(&b, 'b')), (60, 60));
}
#[test]
fn a_prompt_that_is_too_long_stays_and_is_named() {
    let (m, a, _) = two();
    a.shelf(&m, prompt("uzun", &"ğ".repeat(alike::LARGE)));
    let done = a.round(&m);
    assert_eq!(done.here.left.len(), 1);
    assert_eq!(m.says("prompt/uzun"), Value::Null);
}
