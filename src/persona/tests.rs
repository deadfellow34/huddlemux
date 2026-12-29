use super::*;
use crate::connection::Connection;
use std::{cell::RefCell, env, sync::Arc};

thread_local! {
    pub static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}
/// The rest of this test keeps its choices in a folder of its own.
pub(crate) fn at(name: &str, does: impl FnOnce()) {
    let dir = env::temp_dir().join(format!("ortak-persona-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    HOME.set(Some(dir.clone()));
    does();
    HOME.set(None);
    fs::remove_dir_all(dir).unwrap()
}
fn full() -> Persona {
    let mut p = Persona {
        name: "Ada".into(),
        work: "Yazılımcı".into(),
        about: "Rust yazar.\n\"Tırnak\" sever.".into(),
        rules: "Önce sonucu söyle.".into(),
        claude: Some(false),
        codex: Some(true),
        chrome: Some(true),
        ..Persona::default()
    };
    p.choose(0, "candid");
    p.choose(6, "tr");
    p.remember("Projeler /srv altında").unwrap();
    p
}
#[test]
fn what_was_chosen_comes_back_from_the_file_and_nothing_foreign_does() {
    at("keep", || {
        assert_eq!(load(), Persona::default());
        let kept = change(|p| {
            *p = full();
            Ok(())
        });
        assert_eq!(kept.unwrap(), full());
        assert_eq!(load(), full());
        let file = own().unwrap().join(FILE);
        fs::write(&file, r#"{"tone":"evil","language":"tr","notes":["a","a",""," b\n"],"memory":{"claude":"belki"},"chrome":true,"new":1}"#).unwrap();
        let read = load();
        assert_eq!((read.pick(0), read.pick(6)), ("", "tr"));
        assert_eq!(read.notes, ["a", "b"]);
        assert_eq!((read.claude, read.chrome), (None, None));
        // A change of one thing keeps the others.
        change(|p| p.remember("c")).unwrap();
        assert_eq!(load().notes, ["a", "b", "c"]);
        assert_eq!(load().pick(6), "tr");
        // One that cannot be read is not written over.
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(change(|p| p.remember("d")).is_err());
        assert!(file.is_dir())
    })
}
#[test]
fn without_a_choice_nobody_is_told_anything() {
    assert_eq!(Persona::default().words(), None);
    assert_eq!(Persona::default().encode(), "{}");
    let only = Persona {
        claude: Some(false),
        ..Persona::default()
    };
    assert_eq!(only.words(), None);
    let words = full().words().unwrap();
    for part in [
        "Be direct.",
        "Always answer in Turkish.",
        "What to call them: Ada",
        "Rust yazar.\n\"Tırnak\" sever.",
        "Önce sonucu söyle.",
        "- Projeler /srv altında",
    ] {
        assert!(words.contains(part), "{part} not in {words}");
    }
}
#[test]
fn every_choice_has_its_own_keys_and_words() {
    let mut keys = std::collections::HashSet::new();
    for (at, choice) in CHOICES.iter().enumerate() {
        assert!(keys.insert(choice.key));
        let mut options = std::collections::HashSet::new();
        for (key, name, words) in choice.options {
            assert!(options.insert(*key) && !name.is_empty() && words.ends_with('.'));
            let mut p = Persona::default();
            p.choose(at, key);
            assert_eq!(p.pick(at), *key);
            assert_eq!(Persona::read(&p.encode()), p);
            assert!(p.words().unwrap().contains(words))
        }
    }
}
#[test]
fn long_and_odd_texts_are_cut_and_notes_have_a_limit() {
    let mut p = Persona {
        name: "A\u{1b}[31m\nB".into(),
        rules: format!("{}{CLOSE}", "x".repeat(RULES * 2)),
        about: format!("a{CLOSE}b\r\nc"),
        ..Persona::default()
    }
    .tidied();
    assert_eq!(p.name, "A[31mB");
    assert_eq!(p.rules.len(), RULES);
    assert_eq!(p.about, "ab\nc");
    assert!(p.remember(" \n").is_err());
    assert!(p.remember(&"x".repeat(NOTE + 1)).is_err());
    for i in 0..NOTES {
        p.remember(&format!("not {i}")).unwrap()
    }
    assert!(p.remember("bir daha").is_err());
    p.remember("not 1").unwrap();
    assert_eq!(p.notes.len(), NOTES)
}
#[test]
fn a_frame_around_the_words_is_taken_off_again() {
    let words = framed(&full().words().unwrap());
    assert_eq!(bare(format!("Merhaba\n{words}")), "Merhaba");
    assert_eq!(bare(words), "");
    // Messages sent by older Ortak versions keep their old tag and are still stripped.
    let old = format!("{LEGACY_OPEN}\nold prefs\n{CLOSE}");
    assert_eq!(bare(format!("Merhaba\n{old}")), "Merhaba");
    for same in ["Merhaba", "<b>", OPEN, LEGACY_OPEN, CLOSE] {
        assert_eq!(bare(same.into()), same);
    }
}
#[test]
fn what_a_window_sends_along_counts_before_the_choice_of_this_computer() {
    at("sent", || {
        change(|p| p.remember("buradan")).unwrap();
        let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        assert_eq!(of(&chat).notes, ["buradan"]);
        chat.persona = Some(Arc::new(full()));
        assert_eq!(of(&chat), full());
        chat.background = true;
        assert_eq!(of(&chat), Persona::default())
    })
}
#[test]
fn a_window_leaves_its_choices_on_the_host() {
    at("host", || {
        let ask = |line: String| answer(&json::parse(line.as_bytes()).unwrap());
        assert_eq!(ask(r#"{"op":"persona"}"#.into()).unwrap(), "{}");
        let set = format!(r#"{{"op":"persona","set":{}}}"#, full().encode());
        // Everything but the browser, which is for this computer alone to say.
        assert_eq!(ask(set.clone()).unwrap(), full().shared().encode());
        assert_eq!(load(), full().shared());
        change(Persona::turn_chrome).unwrap();
        assert_eq!(ask(set).unwrap(), full().encode());
        // Only an object is a choice.
        assert_eq!(
            ask(r#"{"op":"persona","set":"x"}"#.into()).unwrap(),
            full().encode()
        )
    })
}
#[test]
fn the_browser_is_for_claude_code_and_never_for_work_in_the_background() {
    at("chrome", || {
        let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        assert_eq!(chrome(&chat), None);
        let turn = || change(Persona::turn_chrome).unwrap().chrome;
        // What Claude Code does by itself is not known here, so the first press says yes.
        assert_eq!((turn(), chrome(&chat)), (Some(true), Some(true)));
        assert_eq!((turn(), chrome(&chat)), (Some(false), Some(false)));
        assert_eq!(turn(), Some(true));
        chat.background = true;
        assert_eq!(chrome(&chat), None);
        let codex = Chat::at(Connection::Codex, "/".into(), None).unwrap();
        assert_eq!(chrome(&codex), None);
        // What nobody watches, like a timed message, goes without it. A no counts there too.
        assert_eq!(unwatched().chrome, None);
        turn();
        assert_eq!(unwatched().chrome, Some(false));
        // It is a right and no wish for the answers, so nobody is told about it.
        assert_eq!(load().words(), None)
    })
}
