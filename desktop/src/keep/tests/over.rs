//! A chat goes to a window of its own, with what was written in it, or it stays.
use super::*;
use crate::{
    follow::Action,
    keep::{
        over::find_over_in,
        store::over::{arrived, put, take_back},
    },
    sidebar::act::Which,
};
use huddlemux_core::mode::Mode;

const KEY: &str = "Codex · ChatGPT:kargo";

fn title(a: &App) -> Vec<&str> {
    a.tabs.iter().map(|t| t.title.as_str()).collect()
}
/// Two chats, and the first one has a draft and a message that waits.
fn two(home: &Home) -> App {
    let mut a = start(home);
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "taslak");
    queue(&mut a, &["sıradaki"]);
    a.tab().chat.model = Some("gpt-5".into());
    open(&mut a, Connection::Codex, "rapor");
    a.tabs.remove(0);
    a.active = 0;
    look(&mut a);
    a
}
fn give(a: &mut App) -> over::Parcel {
    let which = Which {
        tab: a.tabs.iter().find(|t| t.title == "kargo").map(|t| t.id),
        row: None,
    };
    a.give_away(which).unwrap().0
}
/// So many chats have words here after a look at what other windows have left.
fn comes(a: &mut App) -> usize {
    let task = a.ask_for_left();
    run(a, task, |msg| matches!(msg, Msg::Keep(_)));
    a.keep.shelf.len()
}
/// The chat goes to a window of its own, and that one is there.
fn moved(a: &mut App, home: &Home) -> App {
    let mut new = None;
    let sent = give(a).send(&home.0, |_| {
        let mut b = window(home, true);
        rest(&mut b);
        new = Some(b);
        Ok(())
    });
    assert_eq!(sent, Ok(()));
    let _ = a.given_away(KEY, true);
    new.unwrap()
}
/// The window that `send` starts, without a process.
fn window(home: &Home, resume: bool) -> App {
    let (mut a, _) = App::new();
    a.prefs.resume = resume;
    a.keep.sized = Some(Size::new(a.width, a.height));
    let _ = a.keep_from(find_over_in(&home.0, KEY).unwrap());
    a
}

#[test]
fn the_new_window_has_the_chat_with_all_that_was_written() {
    let home = Home::new("over");
    let mut a = two(&home);
    let parcel = give(&mut a);
    assert_eq!(title(&a), ["rapor"], "it is out of sight at once");
    let mut new = None;
    let sent = parcel.send(&home.0, |key| {
        assert_eq!(key, KEY);
        let mut b = window(&home, true);
        assert!(!arrived(&home.0, key), "not before it is written down");
        rest(&mut b);
        new = Some(b);
        Ok(())
    });
    assert_eq!(sent, Ok(()));
    let mut b = new.unwrap();
    assert_eq!((title(&b), b.active), (vec!["kargo"], 0));
    assert_eq!(b.current().draft.text(), "taslak");
    assert_eq!(waiting(b.current()), ["sıradaki"]);
    assert_eq!(b.current().chat.model.as_deref(), Some("gpt-5"));
    // Nothing goes out by itself.
    assert!(!b.current().busy && b.current().notice.contains("duraklatıldı"));
    let _ = a.given_away(KEY, true);
    rest(&mut a);
    assert!(!file(&home).contains("taslak"), "it is no longer here");
    // Both of them end, and the next one finds the chat once.
    rest(&mut b);
    drop((a, b));
    assert!(find_over_in(&home.0, KEY).is_none());
    let next = start(&home);
    assert_eq!(texts(&next).iter().filter(|t| *t == "taslak").count(), 1);
}
#[test]
fn what_was_written_there_waits_here_when_that_window_is_closed() {
    let home = Home::new("over-back");
    let mut a = two(&home);
    let mut b = moved(&mut a, &home);
    write_in(&mut b, "oradaki taslak");
    rest(&mut b);
    assert_eq!(comes(&mut a), 0, "that window is there");
    drop(b);
    assert_eq!(comes(&mut a), 1);
    open(&mut a, Connection::Codex, "kargo");
    assert_eq!(a.current().draft.text(), "oradaki taslak");
    assert_eq!(waiting(a.current()), ["sıradaki"]);
    rest(&mut a);
    let files = std::fs::read_dir(&home.0).unwrap().flatten();
    let own = files.filter(|f| f.file_name().to_string_lossy().contains("keep-one"));
    assert_eq!(own.count(), 0, "this window has it all in its own file");
    // The chat goes there again, and finds its place free.
    let sent = give(&mut a).send(&home.0, |_| {
        let mut b = window(&home, true);
        assert_eq!(b.current().draft.text(), "oradaki taslak");
        rest(&mut b);
        Ok(())
    });
    assert_eq!(sent, Ok(()));
}
#[test]
fn a_window_that_does_not_open_leaves_everything_as_it_was() {
    let home = Home::new("over-fails");
    let mut a = two(&home);
    let parcel = give(&mut a);
    // Ortak could end at this moment.
    rest(&mut a);
    assert!(file(&home).contains("taslak") && file(&home).contains("sıradaki"));
    let sent = parcel.send(&home.0, |_| Err("Çıkış kodu 7.".into()));
    assert_eq!(sent, Err("Çıkış kodu 7.".into()));
    assert!(
        find_over_in(&home.0, KEY).is_none(),
        "one that is late opens nothing"
    );
    let _ = a.given_away(KEY, false);
    look(&mut a);
    assert_eq!((title(&a), a.active), (vec!["kargo", "rapor"], 0));
    assert_eq!(a.current().draft.text(), "taslak");
    assert_eq!(waiting(a.current()), ["sıradaki"]);
    rest(&mut a);
    assert_eq!(file(&home).matches("sıradaki").count(), 1);
}
#[test]
fn a_chat_that_was_opened_again_meanwhile_gets_its_words_back() {
    let home = Home::new("over-again");
    let mut a = two(&home);
    let _parcel = give(&mut a);
    open(&mut a, Connection::Codex, "kargo");
    assert_eq!(a.current().draft.text(), "", "they are on their way");
    let _ = a.given_away(KEY, false);
    look(&mut a);
    assert_eq!(title(&a), ["rapor", "kargo"]);
    assert_eq!(a.current().draft.text(), "taslak");
}
#[test]
fn a_chat_that_is_not_open_goes_with_the_words_it_was_closed_with() {
    let home = Home::new("over-closed");
    let mut a = start(&home);
    archive(&mut a, &[("kargo", "Kargo takibi")]);
    a.library = Arc::new(Library {
        rows: vec![Row {
            key: KEY.into(),
            ..a.library.rows[0].clone()
        }],
        ..Library::default()
    });
    let id = open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "yarım cümle");
    let _ = a.update(Msg::Close(id));
    assert_eq!(a.keep.shelf.len(), 1);
    let closed = Which {
        tab: None,
        row: Some(0),
    };
    let (parcel, _) = a.give_away(closed).unwrap();
    let sent = parcel.send(&home.0, |_| {
        let mut b = window(&home, true);
        assert_eq!(title(&b), ["Kargo takibi"]);
        assert_eq!(b.current().draft.text(), "yarım cümle");
        rest(&mut b);
        Ok(())
    });
    assert_eq!(sent, Ok(()));
    let _ = a.given_away(KEY, true);
    assert!(a.keep.shelf.is_empty() && a.keep.leaving.is_empty());
}
#[test]
fn a_user_who_wants_nothing_kept_still_gets_the_words() {
    let home = Home::new("over-nothing");
    let mut a = two(&home);
    let sent = give(&mut a).send(&home.0, |key| {
        let b = window(&home, false);
        assert_eq!(b.current().draft.text(), "taslak");
        assert!(arrived(&home.0, key), "and no file has them");
        Ok(())
    });
    assert_eq!(sent, Ok(()));
}
#[test]
fn only_a_chat_that_was_given_away_opens_a_window() {
    let home = Home::new("over-names");
    let mut a = two(&home);
    let parcel = give(&mut a);
    for odd in [
        "",
        "--ssh",
        "../desktop-keep",
        "/etc/passwd",
        "Codex · ChatGPT:rapor",
    ] {
        assert!(find_over_in(&home.0, odd).is_none(), "{odd}");
    }
    // The file of one chat does not open another one.
    let _ = parcel.send(&home.0, |_| {
        let files = std::fs::read_dir(&home.0).unwrap().flatten();
        let mut names = files.map(|f| f.path());
        let there = names.find(|f| f.to_string_lossy().contains("keep-chat-"));
        let odd = home.0.join(format!(
            "desktop-keep-chat-{}.json",
            crate::shared::mark("x")
        ));
        std::fs::copy(there.unwrap(), odd).unwrap();
        assert!(find_over_in(&home.0, "x").is_none());
        // Whoever has the lock has the chat.
        let held = find_over_in(&home.0, KEY).unwrap();
        assert!(!take_back(&home.0, KEY));
        drop(held);
        Err("Kapandı.".into())
    });
    let long = Entry {
        words: Words {
            text: "a".repeat(file::TEXT + 1),
            ..Words::default()
        },
        ..entry(a.current(), Words::default(), 1, true).unwrap()
    };
    let kept = Kept {
        chats: vec![long],
        ..Kept::default()
    };
    assert!(put(&home.0, "Codex · ChatGPT:rapor", &kept).is_err());
    assert!(
        arrived(&home.0, "Codex · ChatGPT:rapor"),
        "half of it goes nowhere"
    );
}
#[test]
fn a_queue_that_goes_does_not_run_here() {
    let home = Home::new("over-queue");
    let mut a = two(&home);
    let _parcel = give(&mut a);
    let _ = a.update(Msg::Queue(Action::Toggle));
    assert!(a.tabs.iter().all(|t| !t.busy && waiting(t).is_empty()));
}
#[test]
fn a_new_chat_in_that_window_keeps_nothing_back() {
    let home = Home::new("over-new");
    let mut a = two(&home);
    let mut b = moved(&mut a, &home);
    // It has the usual model of the user, and nothing was written in it.
    open(&mut b, Connection::Claude, "");
    b.tab().chat.model = Some("claude-opus-5-6".into());
    rest(&mut b);
    drop(b);
    assert_eq!(comes(&mut a), 1);
    open(&mut a, Connection::Codex, "kargo");
    assert_eq!(a.current().draft.text(), "taslak");
    rest(&mut a);
    // One with words comes along, and is open again after the next start.
    let mut b = moved(&mut a, &home);
    open(&mut b, Connection::Claude, "");
    write_in(&mut b, "hiç gönderilmedi");
    rest(&mut b);
    drop(b);
    assert_eq!(comes(&mut a), 2);
    let next = again(a, &home);
    let texts = texts(&next);
    assert!(texts.iter().any(|t| t == "hiç gönderilmedi"), "{texts:?}");
    assert!(next.keep.shelf.iter().any(|e| e.words.text == "taslak"));
}
#[test]
fn a_window_that_is_just_ending_is_waited_for() {
    let home = Home::new("over-ending");
    let mut a = two(&home);
    let b = std::cell::RefCell::new(Some(moved(&mut a, &home)));
    let task = a.ask_for_left();
    // It is still there at the first look.
    run(&mut a, task, |msg| {
        drop(b.borrow_mut().take());
        matches!(msg, Msg::Keep(_))
    });
    let shelf: Vec<_> = a.keep.shelf.iter().map(|e| &e.words.text).collect();
    assert_eq!(shelf, ["taslak"]);
}
#[test]
fn what_the_assistant_may_do_goes_along() {
    for (mode, there) in [
        (Mode::Ask, Mode::Ask),
        (Mode::Edits, Mode::Edits),
        (Mode::Provider, Mode::Provider),
        // Only the user picks these, in the window where they count.
        (Mode::Auto, Mode::Provider),
        (Mode::Full, Mode::Provider),
    ] {
        let home = Home::new("over-rights");
        let mut a = two(&home);
        let t = a.tabs.iter_mut().find(|t| t.title == "kargo").unwrap();
        (t.rights.mode, t.rights.plan) = (mode, true);
        let mut b = moved(&mut a, &home);
        let t = b.current();
        assert_eq!((t.rights.mode, t.rights.plan), (there, true));
        let told = t.error.contains("izin seçimin");
        assert_eq!(told, mode != there, "{}", t.error);
        // A later run asks for it anew.
        rest(&mut b);
        drop((a, b));
        let next = start(&home);
        let free = |t: &Tab| t.rights.mode != Mode::Provider || t.rights.plan;
        assert!(!next.tabs.iter().any(free));
    }
}
#[test]
fn an_ortak_that_ends_meanwhile_leaves_the_words_to_the_new_window() {
    let home = Home::new("over-ends");
    let mut a = two(&home);
    let parcel = give(&mut a);
    let over = a.hand_overs();
    a.keep_last()();
    assert!(file(&home).contains("taslak"), "nobody else has them yet");
    let mut new = None;
    let sent = parcel.send(&home.0, |_| {
        let mut b = window(&home, true);
        rest(&mut b);
        new = Some(b);
        Ok(())
    });
    assert_eq!((sent, over.len()), (Ok(()), 1));
    // The end has waited for that, and nobody has told this window.
    let heard = over[0].recv_timeout(Duration::ZERO);
    assert_eq!(heard, Err(mpsc::RecvTimeoutError::Disconnected));
    if let Some(last) = a.last_words(&Msg::Closed) {
        run(&mut a, last, |_| false)
    }
    assert!(!file(&home).contains("taslak") && file(&home).contains("rapor"));
    assert_eq!(new.unwrap().current().draft.text(), "taslak");
}
#[test]
fn what_stands_beside_the_box_goes_along_in_any_order() {
    let home = Home::new("over-along");
    let mut a = two(&home);
    let id = a.current().id;
    let _ = a.set_beside(id, &"satır\n".repeat(200));
    let along = std::mem::take(&mut a.tab().along);
    a.tab().along = along.join(crate::along::sample("Neden iki?"));
    let told = a.current().along.told();
    let b = moved(&mut a, &home);
    assert_eq!(told, "1 satır notu ve 1 yapıştırılan metin");
    assert_eq!(b.current().along.told(), told);
}
