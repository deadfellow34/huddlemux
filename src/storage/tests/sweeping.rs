//! What goes when it is cleared up, and all that may not.
use super::super::{place, settings};
use super::*;
use std::collections::HashSet;

/// The folder may hold so many bytes less than it does.
fn less(home: &Home, bytes: u64) -> u64 {
    place::look(&home.places.projects()).bytes - bytes
}
fn one(home: &Home) -> u64 {
    place::look(&home.places.projects()).chats[0].bytes
}
fn days(home: &Home, days: u32) {
    let file = home.places.claude.join("settings.json");
    fs::write(file, format!("{{\"cleanupPeriodDays\": {days}}}")).unwrap()
}

#[test]
fn nothing_happens_as_long_as_nobody_has_asked_for_it() {
    let home = Home::new("neutral");
    for nth in 1..5 {
        home.chat("-is", nth, 100);
    }
    let before = all(&home.dir.join("claude"));
    assert!(!due(&home.places));
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.packed, done.failed), (0, 0, 0));
    assert_eq!(all(&home.dir.join("claude")), before);
    assert!(home.places.vault().list().is_empty());
}
#[test]
fn the_oldest_go_until_it_is_small_enough() {
    let home = Home::new("limit");
    let ids: Vec<_> = (1..=5)
        .map(|n| home.chat("-is", n, 100 - u64::from(n)))
        .collect();
    put(&home.project("-is").join("memory/MEMORY.md"), "not", 500);
    let limit = less(&home, one(&home) + 1);
    home.policy(|p| p.limit = limit);
    let look = place::look(&home.places.projects());
    let plan = Plan::limit(&home.places, &look, limit, &HashSet::new()).unwrap();
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.packed, done.over), (2, 0, false));
    assert_eq!((plan.chats, plan.bytes), (2, done.freed));
    let left = |n: usize| home.log("-is", &ids[n]).is_file();
    assert_eq!(
        [left(0), left(1), left(2), left(3), left(4)],
        [false, false, true, true, true]
    );
    assert!(home.project("-is").join("memory/MEMORY.md").is_file());
    assert!(!home.project("-is").join(&ids[0]).exists());
    // The second time there is nothing left to do.
    assert_eq!(home.sweep(&[]).unwrap().deleted, 0);
}
#[test]
fn with_the_archive_each_chat_that_goes_is_in_it() {
    let home = Home::new("archive");
    let ids: Vec<_> = (1..=4)
        .map(|n| home.chat("-is", n, 100 - u64::from(n)))
        .collect();
    let before = all(&home.places.projects());
    let limit = less(&home, 1);
    home.policy(|p| (p.limit, p.archive) = (limit, true));
    settings::write(&home.places.claude, &[], Some(settings::NEVER)).unwrap();
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.packed, done.failed), (1, 1, 0));
    assert!(!home.log("-is", &ids[0]).exists());
    super::back(Account::default(), &ids[0]).unwrap();
    assert_eq!(all(&home.places.projects()), before);
}
#[test]
fn open_running_pinned_and_fresh_chats_stay() {
    let home = Home::new("safe");
    let ids: Vec<_> = (1..=8)
        .map(|n| home.chat("-is", n, 100 - u64::from(n)))
        .collect();
    let fresh = home.chat("-is", 9, 6);
    let agent = home
        .project("-is")
        .join(format!("{}/subagents/agent-son.jsonl", ids[7]));
    put(&agent, "x", 1);
    let _marks = crate::marks::tests::Home::here("storage-safe");
    crate::marks::set(
        crate::connection::Connection::Claude,
        &ids[1],
        crate::marks::Change::Pin(true),
    )
    .unwrap();
    let running = home.places.claude.join("sessions/123.json");
    put(
        &running,
        &format!("{{\"pid\":123,\"sessionId\":\"{}\"}}", ids[2]),
        0,
    );
    let _lock = system::session_lock_in(
        &home.places.own,
        crate::connection::Connection::Claude,
        &ids[3],
    )
    .unwrap();
    put(&home.places.own.join(SEEN).join(&ids[4]), "", 3);
    put(&home.places.own.join(SEEN).join(&ids[5]), "", 9);
    home.policy(|p| p.limit = 1);
    let done = home.sweep(&[&ids[0]]).unwrap();
    let left: Vec<_> = ids.iter().map(|id| home.log("-is", id).is_file()).collect();
    assert_eq!(left, [true, true, true, true, true, false, false, true]);
    assert!(home.log("-is", &fresh).is_file());
    assert!(done.over && done.deleted == 2);
}
#[test]
fn a_chat_that_cannot_be_packed_is_not_deleted() {
    let home = Home::new("unpacked");
    let (bad, good) = (home.chat("-is", 1, 90), home.chat("-is", 2, 80));
    // The archive has a longer one of it from before.
    let log = home.log("-is", &bad);
    let text = fs::read_to_string(&log).unwrap();
    put(&log, &text.repeat(3), 95);
    let spot = place::Spot::new(&home.places.projects(), "-is", &bad).unwrap();
    home.places.vault().pack(&spot, "-is", &bad, true).unwrap();
    put(&log, &text, 90);
    home.policy(|p| (p.limit, p.archive) = (1, true));
    let done = home.sweep(&[]).unwrap();
    assert!(log.is_file() && !home.log("-is", &good).exists());
    assert!(done.failed >= 1 && done.deleted == 1 && done.over);
    assert_eq!(fs::read_to_string(&log).unwrap(), text);
}
#[test]
#[cfg(unix)]
fn a_full_or_locked_archive_ends_it_before_anything_is_lost() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new("locked");
    for nth in 1..=6 {
        home.chat("-is", nth, 90);
    }
    let packs = home.places.own.join("old-chats/packs");
    fs::create_dir_all(&packs).unwrap();
    fs::set_permissions(&packs, fs::Permissions::from_mode(0o500)).unwrap();
    // The superuser may write everywhere.
    let free = fs::write(packs.join("x"), "").is_ok();
    let before = all(&home.places.projects());
    home.policy(|p| (p.limit, p.archive) = (1, true));
    let done = home.sweep(&[]).unwrap();
    fs::set_permissions(&packs, fs::Permissions::from_mode(0o700)).unwrap();
    if !free {
        assert_eq!((done.deleted, all(&home.places.projects())), (0, before));
        assert!(done.failed <= 4, "it does not go on for hours");
    }
}
#[test]
fn chats_are_packed_some_days_before_claude_deletes_them() {
    let home = Home::new("early");
    let ages = [(1, 25), (2, 21), (3, 18), (4, 3)];
    let ids = ages.map(|(nth, age)| home.chat("-is", nth, age));
    let before = all(&home.places.projects());
    home.policy(|p| p.archive = true);
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.packed, done.deleted), (2, 0));
    assert_eq!(
        all(&home.places.projects()),
        before,
        "deleting is up to Claude Code"
    );
    let vault = home.places.vault();
    assert_eq!(
        ids.each_ref().map(|id| vault.card(id).is_some()),
        [true, true, false, false]
    );
    // It goes on, so the pack is old. The live one has everything.
    let log = home.log("-is", &ids[0]);
    let text = fs::read_to_string(&log).unwrap();
    put(&log, &text.repeat(2), 0);
    assert_eq!(home.sweep(&[]).unwrap().packed, 0);
    assert!(vault.card(&ids[0]).is_none() && vault.card(&ids[1]).is_some());
}
#[test]
fn a_shorter_time_is_told_to_claude_only_when_all_is_packed() {
    let home = Home::new("wish");
    let old = home.chat("-is", 1, 70);
    days(&home, 90);
    home.policy(|p| (p.archive, p.wish) = (true, Some(30)));
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.packed, home.places.period().days), (1, 30));
    assert_eq!(Policy::read(&home.places).wish, None);
    assert!(home.places.vault().card(&old).is_some());
    // The next one cannot be packed: it was longer once.
    let log = home.log("-is", &old);
    let text = fs::read_to_string(&log).unwrap();
    put(&log, &text[..30], 60);
    home.policy(|p| p.wish = Some(10));
    let told = home.sweep(&[]).unwrap_err();
    assert!(told.contains("sıkıştırılamadı"), "{told}");
    assert_eq!(home.places.period().days, 30);
    assert_eq!(Policy::read(&home.places).wish, Some(10));
}
#[test]
fn never_needs_no_archive_and_is_told_at_once() {
    let home = Home::new("never");
    home.chat("-is", 1, 25);
    let change = Change {
        days: Some(Some(settings::NEVER)),
        ..Change::default()
    };
    apply(&home.places, change, HashSet::new()).unwrap();
    assert!(home.places.period().never());
    let state = State::new(&home.places, Some(&place::look(&home.places.projects())));
    assert_eq!((state.soon, state.ends()), (0, None));
    let change = Change {
        days: Some(None),
        ..Change::default()
    };
    apply(&home.places, change, HashSet::new()).unwrap();
    assert_eq!(
        home.places.period(),
        settings::read(&home.places.claude, &[])
    );
    assert_eq!(home.places.period().days, settings::USUAL);
}
#[test]
fn a_limit_below_one_gigabyte_is_refused() {
    let home = Home::new("small");
    for limit in [1, GB - 1, u64::MAX] {
        let change = Change {
            limit: Some(limit),
            ..Change::default()
        };
        assert!(
            apply(&home.places, change, HashSet::new()).is_err(),
            "{limit}"
        );
    }
    assert_eq!(Policy::read(&home.places), Policy::default());
}
#[test]
fn turned_off_in_between_it_stops() {
    let home = Home::new("stop");
    for nth in 1..=4 {
        home.chat("-is", nth, 90);
    }
    home.policy(|p| p.limit = 1);
    let own = home.places.clone();
    let done = sweep(&home.places, &HashSet::new(), &mut |_, _| {
        Policy::change(&own, |p| p.limit = 0).unwrap();
    });
    assert_eq!(done.unwrap().deleted, 1);
}
#[test]
fn the_state_tells_what_goes_soon_and_goes_over_the_wire() {
    let home = Home::new("state");
    for (nth, age) in [(1, 29), (2, 24), (3, 20), (4, 1)] {
        home.chat("-is", nth, age);
    }
    home.policy(|p| (p.limit, p.archive) = (5 * GB, true));
    home.sweep(&[]).unwrap();
    let look = place::look(&home.places.projects());
    let mut state = State::new(&home.places, Some(&look));
    assert_eq!(
        (state.soon, state.days, state.folder),
        (2, 30, Some((look.bytes, 4)))
    );
    // They are packed, but still in their place.
    assert_eq!((state.packed, state.early), (0, 3));
    assert!(state.room > 0 && state.room < state.raw && state.last.is_some());
    state.busy = Some(Busy { done: 2, all: 9 });
    state.wish = Some(0);
    state.failure = "Olmadı.".into();
    let text = state.encode();
    let v = crate::json::parse(text.as_bytes()).unwrap();
    assert_eq!(State::parse(&v), Some(state));
    let none = State::new(&home.places, None);
    let text = none.encode();
    assert_eq!(
        State::parse(&crate::json::parse(text.as_bytes()).unwrap()),
        Some(none)
    );
}
#[test]
fn a_damaged_file_of_ours_deletes_nothing() {
    let home = Home::new("policy");
    home.chat("-is", 1, 90);
    fs::write(home.places.own.join("storage.json"), "{\"limit\":1,").unwrap();
    assert_eq!(Policy::read(&home.places), Policy::default());
    home.policy(|p| p.archive = true);
    let kept = fs::read_dir(&home.places.own).unwrap().flatten();
    assert!(
        kept.into_iter()
            .any(|f| f.file_name().to_string_lossy().contains("damaged"))
    );
}
#[test]
fn what_one_window_keeps_another_one_does_not_delete() {
    let home = Home::new("windows");
    let (pinned, other) = (home.chat("-is", 1, 90), home.chat("-is", 2, 80));
    home.sweep(&[&pinned]).unwrap();
    home.policy(|p| p.limit = 1);
    assert_eq!(home.sweep(&[]).unwrap().deleted, 1);
    assert!(home.log("-is", &pinned).is_file() && !home.log("-is", &other).exists());
    // Not for ever: that window was not here for a long time.
    put(&home.places.own.join(KEPT).join(&pinned), "", 40);
    assert_eq!(home.sweep(&[]).unwrap().deleted, 1);
}
#[test]
fn a_window_asks_for_what_it_wants_and_agrees_to_what_it_costs() {
    let home = Home::new("ask");
    let old = home.chat("-is", 1, 25);
    let ask = |ask: Ask| {
        let text = format!("{{{}}}", ask.encode(std::slice::from_ref(&old)));
        ask::answer_in(&home.places, &crate::json::parse(text.as_bytes()).unwrap())
    };
    let state = |text: &str| State::parse(&crate::json::parse(text.as_bytes()).unwrap()).unwrap();
    assert_eq!(state(&ask(Ask::State).unwrap()).soon, 1);
    let days = |n: u32| Change {
        days: Some(Some(n)),
        ..Change::default()
    };
    let plan = ask(Ask::Plan(days(10))).unwrap();
    let plan = Plan::parse(&crate::json::parse(plan.as_bytes()).unwrap()).unwrap();
    assert_eq!(plan.chats, 1);
    // Longer costs nothing, so nobody has to agree.
    let set = |change, sure| ask(Ask::Set { change, sure });
    assert_eq!(state(&set(days(60), false).unwrap()).days, 60);
    assert!(set(days(10), false).is_err());
    assert_eq!(home.places.period().days, 60);
    assert_eq!(state(&set(days(10), true).unwrap()).days, 10);
    for bad in [
        "{\"action\":\"delete\"}",
        "{\"action\":\"set\",\"change\":{\"days\":-1}}",
        "{\"action\":\"sweep\",\"keep\":[\"../x\"]}",
    ] {
        let v = crate::json::parse(bad.as_bytes()).unwrap();
        let odd = ask::answer_in(&home.places, &v);
        assert!(odd.is_err() || !due(&home.places), "{bad}");
    }
}
#[test]
fn a_chat_that_a_window_names_in_its_own_files_stays() {
    let home = Home::new("named");
    let ids: Vec<_> = (1..=4).map(|n| home.chat("-is", n, 90)).collect();
    let own = |name: &str, text: String| fs::write(home.places.own.join(name), text).unwrap();
    // Whoever sets the limit in a terminal has told nothing of the window.
    own(
        "desktop.json",
        format!(r#"{{"pinned":["claude:{}"]}}"#, ids[0]),
    );
    own(
        "desktop-keep-2.json",
        format!(r#"{{"chats":[{{"id":"{}"}}"#, ids[1]),
    );
    own("notes.json", format!(r#"["{}"]"#, ids[2]));
    home.policy(|p| p.limit = 1);
    assert_eq!(home.sweep(&[]).unwrap().deleted, 2);
    let left: Vec<_> = ids.iter().map(|id| home.log("-is", id).is_file()).collect();
    assert_eq!(left, [true, true, false, false]);
}
#[test]
fn nothing_goes_while_nobody_can_tell_what_is_in_use() {
    let home = Home::new("blind");
    home.chat("-is", 1, 90);
    let before = all(&home.places.projects());
    home.policy(|p| p.limit = 1);
    // Claude Code writes the note of a session at this moment.
    let note = home.places.claude.join("sessions/7.json");
    put(&note, "{\"pid\":7,", 0);
    let told = home.sweep(&[]).unwrap_err();
    assert!(told.contains("hiçbiri silinmedi"), "{told}");
    // Nobody is told that a limit costs nothing.
    let change = Change {
        limit: Some(GB),
        archive: Some(false),
        ..Change::default()
    };
    let ask = || ask::plan(&home.places, change, &HashSet::new());
    home.policy(|p| (p.limit, p.archive) = (2 * GB, true));
    assert!(ask().unwrap_err().contains("okunamadı"));
    home.policy(|p| (p.limit, p.archive) = (1, false));
    fs::remove_file(&note).unwrap();
    // The list of what is pinned is damaged.
    let marks = crate::marks::tests::Home::here("storage-blind");
    fs::create_dir_all(&marks.0).unwrap();
    fs::write(marks.0.join("chat-marks.json"), "{\"chats\":").unwrap();
    assert!(home.sweep(&[]).is_err());
    fs::remove_file(marks.0.join("chat-marks.json")).unwrap();
    // A folder where a file of a window should be.
    let odd = home.places.own.join("desktop.json");
    fs::create_dir(&odd).unwrap();
    assert!(home.sweep(&[]).is_err());
    assert_eq!(all(&home.places.projects()), before);
    fs::remove_dir(&odd).unwrap();
    // What a crash has left long ago does not count for ever.
    put(&note, "{\"pid\":7,", 30);
    assert_eq!(home.sweep(&[]).unwrap().deleted, 1);
}
#[test]
fn a_chat_that_is_opened_while_others_go_stays() {
    let home = Home::new("meanwhile");
    let ids: Vec<_> = (1..=3)
        .map(|n| home.chat("-is", n, 100 - u64::from(n)))
        .collect();
    home.policy(|p| p.limit = 1);
    let note = home.places.claude.join("sessions/9.json");
    let done = sweep(&home.places, &HashSet::new(), &mut |_, _| {
        put(&note, &format!("{{\"sessionId\":\"{}\"}}", ids[1]), 0)
    });
    assert_eq!(done.unwrap().deleted, 2);
    assert!(home.log("-is", &ids[1]).is_file());
}
#[test]
fn chats_in_use_do_not_end_it_and_a_window_is_remembered_before_there_is_a_limit() {
    let home = Home::new("busy");
    let ids: Vec<_> = (1..=6)
        .map(|n| home.chat("-is", n, 100 - u64::from(n)))
        .collect();
    let lock = |id: &String| {
        let claude = crate::connection::Connection::Claude;
        system::session_lock_in(&home.places.own, claude, id).unwrap()
    };
    let _locks: Vec<_> = ids[..4].iter().map(lock).collect();
    let ask = format!("{{{}}}", Ask::Sweep.encode(&ids[4..5]));
    ask::answer_in(&home.places, &crate::json::parse(ask.as_bytes()).unwrap()).unwrap();
    home.policy(|p| p.limit = 1);
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.failed), (1, 4));
    assert!(home.log("-is", &ids[4]).is_file() && !home.log("-is", &ids[5]).exists());
}
#[test]
fn turning_the_archive_off_says_what_goes_for_good() {
    let home = Home::new("off");
    home.chat("-is", 1, 60);
    let plan = |places: &Places, change| ask::plan(places, change, &HashSet::new()).unwrap();
    let off = Change {
        archive: Some(false),
        ..Change::default()
    };
    home.policy(|p| (p.limit, p.archive) = (1, true));
    assert_eq!(plan(&home.places, off).chats, 1);
    let on = Change {
        archive: Some(true),
        ..off
    };
    assert_eq!(plan(&home.places, on).chats, 0);
    // The days that wait for the archive would not wait any more.
    settings::write(&home.places.claude, &[], Some(90)).unwrap();
    home.policy(|p| (p.limit, p.wish) = (0, Some(0)));
    assert_eq!(plan(&home.places, off).chats, 1);
    home.policy(|p| (p.archive, p.wish) = (false, None));
    assert_eq!(plan(&home.places, off).chats, 0);
}
#[test]
fn numbers_that_nobody_can_mean_are_refused() {
    let huge = u64::MAX.to_string();
    let good = State::default()
        .encode()
        .replace("\"days\":0", "\"days\":30");
    let read = |text: &str| State::parse(&crate::json::parse(text.as_bytes()).unwrap());
    assert!(read(&good).is_some());
    for key in ["limit", "room", "raw", "packed"] {
        let bad = good.replace(&format!("\"{key}\":0"), &format!("\"{key}\":{huge}"));
        assert!(bad != good && read(&bad).is_none(), "{key}");
    }
    let plan = format!("{{\"chats\":1,\"bytes\":{huge},\"over\":0}}");
    assert!(Plan::parse(&crate::json::parse(plan.as_bytes()).unwrap()).is_none());
}
#[test]
fn a_chat_is_packed_before_the_shortest_time_is_over() {
    // The next sweep can be a day away, and Claude Code deletes from the last day on.
    for (n, (keeps, age)) in [(1, 10), (2, 20), (3, 44)].into_iter().enumerate() {
        let home = Home::new(&format!("short-{n}"));
        days(&home, keeps);
        let id = home.chat("-is", 1, 1);
        let at = std::time::SystemTime::now() - Duration::from_secs(age * 3600);
        let mut log = fs::File::options();
        let log = log.append(true).open(home.log("-is", &id)).unwrap();
        log.set_modified(at).unwrap();
        home.policy(|p| p.archive = true);
        assert_eq!(home.sweep(&[]).unwrap().packed, 1, "{keeps} days");
        assert!(home.log("-is", &id).is_file());
        // It is looked at more often as well.
        home.policy(|p| p.swept = crate::time::now() - 6 * 3600);
        assert_eq!(due(&home.places), keeps < 3);
    }
}
#[test]
fn a_note_without_the_name_of_a_chat_stops_everything() {
    let home = Home::new("unnamed");
    home.chat("-is", 1, 90);
    let note = home.places.claude.join("sessions/9.json");
    put(&note, r#"{"pid":9,"chat":"yeni ad"}"#, 0);
    home.policy(|p| p.limit = 1);
    assert_eq!(home.sweep(&[]).unwrap_err(), sweep::BLIND);
    // One that was left over long ago says nothing about now.
    put(&note, r#"{"pid":9,"chat":"yeni ad"}"#, 90);
    assert_eq!(home.sweep(&[]).unwrap().deleted, 1);
}
