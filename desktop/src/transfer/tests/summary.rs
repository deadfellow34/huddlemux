//! A long summary of Claude stands in several quotes. It is still one message, also for the
//! assistants after the next one.
use super::*;

const BEGIN: &str = "This session is being continued from a previous conversation";
fn recap(line: &str) -> String {
    format!("{BEGIN}.\n{}", format!("{line}\n").repeat(1500))
}
fn agy() -> Connection {
    let mut all = Connection::ALL.iter().copied();
    all.find(|c| c.provider().bin() == "agy").unwrap()
}
/// Questions and answers that nobody can mistake for each other.
fn talk(name: &str, len: usize) -> Vec<(bool, String)> {
    let row = |n| (n % 2 == 0, format!("{name} {n:02}."));
    (0..len).map(row).collect()
}
fn adds(a: &mut App, rows: &[(bool, String)]) {
    for (user, text) in rows {
        a.tab().add_doc(Doc::new(*user, text.clone()))
    }
}
/// The next assistant takes over, as if it was there. A message of its own chat has been sent.
fn hands_to(a: &mut App, to: Connection) {
    a.tab().chat.cwd = "/proje".into();
    if let Some(on) = a.tab().continuation.as_mut() {
        for session in &mut on.sessions {
            session.chat.cwd = "/proje".into()
        }
    }
    let _ = a.continue_with(to);
    assert_eq!(a.current().chat.connection, to);
}
/// Both places that say how many messages are missing, against what the quotes hold.
fn says_what_is_missing(a: &App, from: usize) {
    let t = a.current();
    let carry = t.carry.as_ref().unwrap();
    let words = |d: &Doc| {
        let line = d.raw.starts_with(BEGIN) as usize;
        d.raw.lines().nth(line).unwrap().to_owned()
    };
    let there = |d: &&Doc| carry.prefix.contains(&words(d));
    let docs = t.docs[from..].iter();
    let missing = docs.filter(|d| !there(d)).count();
    assert!(missing > 0);
    let note = format!("değil, {missing} mesaj burada yok.]");
    assert!(carry.prefix.contains(&note), "{note} {}", carry.missed);
    let line = format!("{missing} mesaj dışarıda kalıyor");
    let texts = Window::new().texts(a);
    assert!(texts.contains(&line), "{line}");
}

#[test]
fn a_third_assistant_hears_how_many_messages_are_missing_beside_a_long_summary() {
    let third = Connection::LocalAcp(Profile::OpenCode);
    for ways in [
        [Connection::Claude, Connection::Codex, third],
        [Connection::Claude, agy(), Connection::Codex],
        [Connection::Codex, Connection::Claude, agy()],
        [agy(), Connection::Codex, Connection::Claude],
    ] {
        let mut a = app(&[]);
        a.tab().chat.connection = ways[0];
        a.tab().chat.id = Some("original".into());
        adds(&mut a, &talk("Eski", 14));
        adds(&mut a, &[(true, recap("satır"))]);
        adds(&mut a, &talk("Sonra", 18));
        hands_to(&mut a, ways[1]);
        says_what_is_missing(&a, 0);
        let _ = sends(&mut a, "Devam et.");
        ends(&mut a, "second", Ok(()));
        hands_to(&mut a, ways[2]);
        says_what_is_missing(&a, 0);
        // And the one after it.
        let _ = sends(&mut a, "Biraz daha.");
        ends(&mut a, "third", Ok(()));
        let left = [Connection::Claude, Connection::Codex, agy(), third];
        let next = left.into_iter().find(|c| !ways.contains(c)).unwrap();
        hands_to(&mut a, next);
        says_what_is_missing(&a, 0);
    }
}

#[test]
fn an_assistant_that_comes_back_hears_it_too() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    hands_to(&mut a, Connection::Claude);
    let _ = sends(&mut a, "Sıra sende.");
    ends(&mut a, "second", Ok(()));
    adds(&mut a, &talk("Eski", 14));
    adds(&mut a, &[(true, recap("satır"))]);
    adds(&mut a, &talk("Sonra", 18));
    hands_to(&mut a, agy());
    let _ = sends(&mut a, "Devam et.");
    ends(&mut a, "third", Ok(()));
    hands_to(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("original"));
    says_what_is_missing(&a, TALK.len());
}

#[test]
fn a_third_assistant_gets_only_the_last_of_two_summaries() {
    let mut a = app(&[]);
    a.tab().chat.connection = Connection::Claude;
    a.tab().chat.id = Some("original".into());
    adds(&mut a, &talk("Eski", 4));
    adds(&mut a, &[(true, recap("eski satır"))]);
    hands_to(&mut a, Connection::Codex);
    let _ = sends(&mut a, "Devam et.");
    ends(&mut a, "second", Ok(()));
    hands_to(&mut a, Connection::Claude);
    let _ = sends(&mut a, "Sıra sende.");
    ends(&mut a, "original", Ok(()));
    adds(&mut a, &[(true, recap("yeni satır"))]);
    adds(&mut a, &talk("Sonra", 4));
    hands_to(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("second"));
    assert!(sends(&mut a, "Biraz daha.").contains("yeni satır"));
    ends(&mut a, "second", Ok(()));
    hands_to(&mut a, agy());
    let prefix = &a.current().carry.as_ref().unwrap().prefix;
    assert!(prefix.contains("yeni satır") && !prefix.contains("eski satır"));
    says_what_is_missing(&a, 0);
}

#[test]
fn a_reviewed_summary_keeps_only_the_selected_parts_across_unasked_assistants() {
    for asked in [false, true] {
        let mut a = app(&[]);
        a.tab().chat.connection = Connection::Claude;
        a.tab().chat.id = Some("original".into());
        let summary = format!(
            "{BEGIN}.\nOmitted line\n{}\nKept line",
            "More details\n".repeat(1000)
        );
        adds(&mut a, &[(true, summary)]);
        hands_to(&mut a, Connection::Codex);
        act(&mut a, Act::Review);
        let excerpts = &a.current().transfer.as_ref().unwrap().plan.excerpts;
        let part = excerpts
            .iter()
            .position(|e| e.text.contains("Omitted line"))
            .unwrap();
        act(&mut a, Act::Toggle(part));
        act(&mut a, Act::Go(true));
        let check = |words: &str| {
            assert!(!words.contains("Omitted line"), "asked={asked}");
            assert!(words.contains("Kept line"), "asked={asked}");
        };
        check(&a.current().carry.as_ref().unwrap().prefix);
        if asked {
            check(&sends(&mut a, "Devam."));
            ends(&mut a, "second", Ok(()));
        }
        hands_to(&mut a, agy());
        check(&a.current().carry.as_ref().unwrap().prefix);
        hands_to(&mut a, Connection::LocalAcp(Profile::OpenCode));
        check(&sends(&mut a, "Devam."));
    }
}

#[test]
fn returning_without_an_account_chooses_the_latest_matching_session() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("first".into());
    let second = Account::parse("0000000000000002").unwrap();
    let codex = |account| Aim {
        to: Connection::Codex,
        account: Some(account),
    };
    let _ = a.continue_with(codex(second));
    assert_eq!(a.current().chat.account, second);
    let _ = sends(&mut a, "Devam.");
    ends(&mut a, "second", Ok(()));
    hands_to(&mut a, Connection::Claude);
    hands_to(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("second"));
    assert_eq!(a.current().chat.account, second);
    // An explicit choice still wins, even when its session is older.
    let _ = a.continue_with(codex(Account::USUAL));
    assert_eq!(a.current().chat.id.as_deref(), Some("first"));
}
