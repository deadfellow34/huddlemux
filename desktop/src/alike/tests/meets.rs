//! Changes in both directions, the first time, and who counts when both have changed.
use super::*;

#[test]
fn a_change_on_either_side_reaches_the_other_one() {
    let (m, a, b) = two();
    a.change(&m, |p| (p.theme, p.clock) = (3, false));
    a.round(&m);
    let done = b.round(&m);
    assert_eq!((b.prefs().theme, b.prefs().clock), (3, false));
    let came: Vec<_> = done.came.keys().map(String::as_str).collect();
    assert_eq!(came, ["desktop/clock", "desktop/colors"]);
    // And back.
    b.change(&m, |p| p.theme = 1);
    b.personal(&m, |p| p.name = "Deniz".into());
    b.shelf(&m, prompt("özet", "Bunu özetle."));
    b.round(&m);
    assert_eq!(a.round(&m).came.len(), 3);
    assert_eq!((a.prefs().theme, a.prefs().clock), (1, false));
    assert_eq!(a.person().name, "Deniz");
    assert_eq!(a.prompts(), [("özet".into(), "Bunu özetle.".into())]);
    // A prompt that is dropped goes on both sides.
    a.shelf(&m, Edit::Drop("özet".into()));
    a.round(&m);
    b.round(&m);
    assert!(b.prompts().is_empty());
    // Nothing goes to and fro.
    let rev = m.file()["rev"].clone();
    for pc in [&a, &b, &a, &b] {
        assert!(pc.round(&m).came.is_empty())
    }
    assert_eq!(m.file()["rev"], rev);
}
#[test]
fn what_belongs_to_one_computer_stays_there() {
    let (m, a, b) = two();
    a.change(&m, |p| {
        (p.zoom, p.font, p.bypass_policy, p.theme) = (150, 20, 2, 4);
        (p.dir, p.pinned) = ("/gizli/yer".into(), vec!["Codex:x".into()]);
        p.outside.content = true;
        p.outside.sound = false
    });
    a.round(&m);
    b.round(&m);
    let (p, usual) = (b.prefs(), Prefs::default());
    assert_eq!((p.theme, p.outside.sound), (4, false));
    assert_eq!((p.zoom, p.font), (usual.zoom, usual.font));
    assert_eq!((p.bypass_policy, p.outside.content), (0, false));
    assert!(p.pinned.is_empty() && p.dir.as_os_str().is_empty());
}
#[test]
fn the_first_time_the_user_says_which_side_counts_and_can_go_back() {
    let m = Middle::new();
    let (a, b) = (Pc::new(0), Pc::new(0));
    a.change(&m, |p| (p.theme, p.motion) = (3, false));
    a.shelf(&m, prompt("a", "A der ki"));
    // Nobody was there before, so there is nothing to ask.
    a.round(&m);
    b.change(&m, |p| (p.theme, p.motion) = (5, false));
    b.shelf(&m, prompt("b", "B der ki"));
    let asked = b.try_with(&m, None).unwrap();
    assert_eq!(asked.asks, Some(vec!["Tema ve renkler".into()]));
    assert_eq!((b.prefs().theme, b.state().doc.as_str()), (5, ""));
    assert_eq!(m.says("desktop/colors")["theme"], 3);
    // The other computer counts. What only one of them has is on both afterwards.
    let done = b.try_with(&m, Some(Side::There)).unwrap();
    assert!(done.asks.is_none() && done.came.contains_key("desktop/colors"));
    assert_eq!(b.prefs().theme, 3);
    a.round(&m);
    assert_eq!(a.prompts(), b.prompts());
    assert_eq!(a.prompts().len(), 2);
    let kept = Kept::read(&b.home.0).unwrap();
    assert!(kept.here && kept.items.len() == 1);
    // Back to what stood here before, and back once more.
    m.wait(60);
    let now = m.now.get();
    let came = back(&b.home.0, PLACE, now).unwrap();
    assert_eq!((came.len(), b.prefs().theme), (1, 5));
    b.stamp(&m, "desktop.json");
    b.round(&m);
    a.round(&m);
    assert_eq!(a.prefs().theme, 5);
    back(&b.home.0, PLACE, now).unwrap();
    assert_eq!(b.prefs().theme, 3);
}
#[test]
fn the_settings_of_this_computer_can_count_as_well() {
    let m = Middle::new();
    let (a, b) = (Pc::new(0), Pc::new(-9000));
    a.change(&m, |p| p.theme = 3);
    a.round(&m);
    // Older than those of the other computer, and with a clock that is behind.
    b.change(&m, |p| p.theme = 5);
    m.wait(5000);
    b.try_with(&m, Some(Side::Here)).unwrap();
    a.round(&m);
    assert_eq!((a.prefs().theme, b.prefs().theme), (5, 5));
    let kept = Kept::read(&b.home.0).unwrap();
    assert!(!kept.here);
    assert_eq!(kept.items["desktop/colors"]["theme"], 3);
}
#[test]
fn of_two_changes_the_later_one_counts_whatever_the_clocks_say() {
    // One clock is an hour behind, the other one a day ahead.
    for (first, second) in [(-3600, 86_400), (86_400, -3600)] {
        let (m, a, b) = two_with(first, second);
        // Neither of them has a connection when it happens.
        a.change(&m, |p| p.theme = 3);
        notice(&a.home.0, m.now.get() + a.ahead).unwrap();
        m.wait(600);
        b.change(&m, |p| p.theme = 5);
        notice(&b.home.0, m.now.get() + b.ahead).unwrap();
        m.wait(600);
        // The later change is told first, and the older one does not win for that.
        b.round(&m);
        a.round(&m);
        b.round(&m);
        assert_eq!((a.prefs().theme, b.prefs().theme), (5, 5));
    }
}
#[test]
fn different_settings_that_changed_at_once_are_both_kept() {
    let (m, a, b) = two();
    a.change(&m, |p| p.theme = 3);
    b.change(&m, |p| p.clock = false);
    a.round(&m);
    b.round(&m);
    a.round(&m);
    for pc in [&a, &b] {
        assert_eq!((pc.prefs().theme, pc.prefs().clock), (3, false));
    }
}
#[test]
fn without_a_connection_nothing_is_lost_and_later_it_goes_on() {
    let (m, a, b) = two();
    m.away.set(true);
    a.change(&m, |p| p.theme = 3);
    assert!(a.try_with(&m, None).is_err());
    assert_eq!(a.prefs().theme, 3);
    let state = notice(&a.home.0, m.now.get()).unwrap();
    let since = state.since["desktop/colors"].at;
    assert_eq!(since, m.now.get());
    // The time of the change stays, however often it is looked at.
    m.wait(500);
    let state = notice(&a.home.0, m.now.get()).unwrap();
    assert_eq!(state.since["desktop/colors"].at, since);
    m.away.set(false);
    a.round(&m);
    assert!(a.state().since.is_empty());
    b.round(&m);
    assert_eq!(b.prefs().theme, 3);
}
#[test]
fn nobody_loses_what_is_just_being_changed() {
    let (m, a, mut b) = two();
    a.change(&m, |p| (p.theme, p.clock) = (3, false));
    a.round(&m);
    b.busy.insert("desktop/colors".into());
    b.round(&m);
    assert_eq!((b.prefs().theme, b.prefs().clock), (0, false));
    assert!(b.state().waits.contains_key("desktop/colors"));
    // Once the user is done, it comes, without another change over there.
    b.busy.clear();
    b.round(&m);
    assert_eq!(b.prefs().theme, 3);
    assert!(b.state().waits.is_empty());
}
#[test]
fn a_change_made_while_news_wait_is_the_newer_one() {
    let (m, a, mut b) = two();
    a.change(&m, |p| p.theme = 3);
    a.round(&m);
    b.busy.insert("desktop/colors".into());
    b.round(&m);
    m.wait(30);
    b.change(&m, |p| p.theme = 5);
    b.busy.clear();
    b.round(&m);
    a.round(&m);
    assert_eq!((a.prefs().theme, b.prefs().theme), (5, 5));
}
#[test]
fn chats_of_the_computer_in_the_middle_keep_their_names_and_pins() {
    let (m, a, b) = two();
    let notes = r#"{"chats":[{"key":"mac-1/Claude Code:a1","name":"Kargo"},
        {"key":"Claude Code:b2","name":"Yerel"},{"key":"ofis/Claude Code:c3","name":"Ofis"}]}"#;
    a.write(&m, "desktop-chats.json", notes);
    a.change(&m, |p| {
        p.pinned = vec!["mac-1/Claude Code:a1".into(), "Claude Code:b2".into()]
    });
    a.round(&m);
    assert!(!m.text().contains("Yerel") && !m.text().contains("Ofis"));
    b.round(&m);
    let text = fs::read_to_string(b.home.0.join("desktop-chats.json")).unwrap();
    assert!(text.contains("Kargo"), "{text}");
    assert_eq!(b.prefs().pinned, ["mac-1/Claude Code:a1"]);
    b.change(&m, |p| p.pinned.clear());
    b.round(&m);
    a.round(&m);
    assert_eq!(a.prefs().pinned, ["Claude Code:b2"]);
}
#[test]
fn what_was_switched_off_is_not_written_again_by_a_round() {
    let (m, a, _) = two();
    State::change(&a.home.0, |s| s.on = false).unwrap();
    a.change(&m, |p| p.theme = 3);
    let ask = |v| m.answer(v);
    let round = Round {
        home: &a.home.0,
        place: PLACE,
        side: None,
        busy: &a.busy,
        now: m.now.get(),
        ask: &ask,
    };
    assert!(round.run().unwrap().is_none());
    assert_eq!(m.says("desktop/colors")["theme"], 0);
    // And only one window at a time is at it.
    State::change(&a.home.0, |s| s.on = true).unwrap();
    let held = alone(&a.home.0).unwrap();
    assert!(round.run().unwrap().is_none());
    drop(held);
    assert!(round.run().unwrap().is_some());
}
