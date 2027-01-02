use super::*;
use crate::{
    app::Page,
    shortcuts::Do,
    testing::Window,
    worker::{Handle, PATIENCE},
};
use huddlemux_core::{connection::Connection, stream::Choice};
use iced::widget::text_editor::{Action, Edit};
use std::{
    sync::{Arc, mpsc::Receiver},
    thread::sleep,
};

type Given = Receiver<(u64, u64, Answer)>;

fn command() -> Ask {
    Ask {
        session: Some("Bu sohbet kapanana kadar aynı komut için izin istenmez.".into()),
        ..Ask::new("Komut", r#"{"command":"ls -la"}"#)
    }
}
fn question(title: &str, options: &[&str]) -> Question {
    Question {
        free: true,
        options: options.iter().map(|o| Choice::new(o, "")).collect(),
        ..Question::new(title, title, &format!("{title} ne olsun?"))
    }
}
fn asking(questions: Vec<Question>) -> Ask {
    let ask = Ask::with_questions("Soru", questions);
    assert!(ask.fits());
    ask
}
/// A running turn in which these are asked, one after the other.
fn app(asks: Vec<Ask>) -> (App, Given) {
    let (mut a, _) = App::new();
    let (worker, given) = Handle::asking(8);
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.worker = Some(worker);
    (t.busy, t.turn) = (true, 1);
    let each = asks.into_iter().zip(4..);
    t.pending = each
        .map(|(ask, key)| Request::of(1, 1, key, ask, None))
        .collect();
    let _ = a.update(Msg::Window(true));
    (a, given)
}
fn act(a: &mut App, key: u64, act: Act) {
    let _ = a.update(Msg::Permit((1, 1, key), act));
}
fn write(a: &mut App, text: &str) {
    for letter in text.chars() {
        let edit = match letter {
            '\u{8}' => Edit::Backspace,
            letter => Edit::Insert(letter),
        };
        let _ = a.update(Msg::Edit(Action::Edit(edit)));
    }
}
fn rows(rows: &[&[&str]]) -> Answer {
    let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
    Answer::Choices(rows.iter().map(row).collect())
}

#[test]
fn a_card_takes_no_answer_in_its_first_moment() {
    for answer in [Answer::Allow, Answer::Session, Answer::Deny] {
        let (mut a, given) = app(vec![command()]);
        act(&mut a, 4, Act::Give(answer.clone()));
        assert!(given.try_recv().is_err());
        assert_eq!(a.current().pending.len(), 1);
        sleep(GUARD);
        act(&mut a, 4, Act::Give(answer.clone()));
        assert_eq!(given.try_recv(), Ok((1, 4, answer)));
    }
    // Keys that were on their way when it came.
    for msg in [Msg::Escape, Msg::Do(Do::Allow)] {
        let (mut a, given) = app(vec![command()]);
        let _ = a.update(msg.clone());
        assert!(given.try_recv().is_err());
        a.tab().reply.rest();
        let _ = a.update(msg);
        assert!(given.try_recv().is_ok());
    }
}

#[test]
fn an_answer_only_counts_for_the_card_that_was_in_view() {
    let (mut a, given) = app(vec![command(), Ask::new("Bash", "rm -rf x")]);
    a.tab().reply.rest();
    act(&mut a, 5, Act::Give(Answer::Allow));
    let _ = a.update(Msg::Permit((1, 2, 4), Act::Give(Answer::Allow)));
    let _ = a.update(Msg::Permit((2, 1, 4), Act::Give(Answer::Allow)));
    assert!(given.try_recv().is_err());
    // The second click of a double click meets the next card.
    act(&mut a, 4, Act::Give(Answer::Allow));
    act(&mut a, 4, Act::Give(Answer::Allow));
    act(&mut a, 5, Act::Give(Answer::Allow));
    assert_eq!(given.try_recv(), Ok((1, 4, Answer::Allow)));
    assert!(given.try_recv().is_err());
    // Behind another page nobody sees it.
    a.tab().reply.rest();
    let _ = a.update(Msg::Page(Page::Git));
    act(&mut a, 5, Act::Give(Answer::Allow));
    let _ = a.update(Msg::Page(Page::Chat));
    act(&mut a, 5, Act::Give(Answer::Allow));
    assert!(given.try_recv().is_err());
    a.tab().reply.rest();
    act(&mut a, 5, Act::Give(Answer::Allow));
    assert_eq!(given.try_recv(), Ok((1, 5, Answer::Allow)));
}

#[test]
fn one_choice_replaces_the_other_and_several_add_up() {
    let one = question("Dil", &["Rust", "Go"]);
    let many = Question {
        many: true,
        ..question("Hedef", &["Windows", "Linux", "macOS"])
    };
    let (mut a, given) = app(vec![asking(vec![one, many])]);
    a.tab().reply.rest();
    for i in [0, 1, 7] {
        act(&mut a, 4, Act::Pick(i));
    }
    assert_eq!(a.current().reply.rows[0].picked, [1]);
    act(&mut a, 4, Act::Go);
    assert_eq!(a.current().reply.at, 1);
    // In the order of the card, whatever came first; twice is not at all.
    for i in [2, 0, 1, 1] {
        act(&mut a, 4, Act::Pick(i));
    }
    act(&mut a, 4, Act::Go);
    assert_eq!(
        given.try_recv(),
        Ok((1, 4, rows(&[&["Go"], &["Windows", "macOS"]])))
    );
    assert!(!a.current().waiting());
}

#[test]
fn digits_and_enter_answer_from_an_empty_box() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().reply.rest();
    let mut w = Window::new();
    w.focus(&a);
    let enter = |w: &mut Window, a: &mut App| {
        for msg in w.key(a, iced::keyboard::key::Named::Enter, Default::default()) {
            let _ = a.update(msg);
        }
    };
    // Nothing is chosen yet.
    enter(&mut w, &mut a);
    assert_eq!(a.current().pending.len(), 1);
    for msg in w.press(&a, "2", Default::default()) {
        let _ = a.update(msg);
    }
    assert!(a.current().draft.is_empty());
    assert_eq!(a.current().reply.rows[0].picked, [1]);
    // The digit after the last choice is for the own answer, and its field takes the keyboard.
    let tasks: Vec<_> = w.press(&a, "3", Default::default());
    for msg in tasks {
        let task = a.update(msg);
        w.carry(&a, task);
    }
    assert!(a.current().reply.rows[0].picked.is_empty());
    assert!(!w.focused(&a), "the message box has let go of the keyboard");
    for letter in ["3", "2"] {
        for msg in w.press(&a, letter, Default::default()) {
            let _ = a.update(msg);
        }
    }
    let shift = iced::keyboard::Modifiers::SHIFT;
    for msg in w.key(&a, iced::keyboard::key::Named::Enter, shift) {
        let _ = a.update(msg);
    }
    assert!(given.try_recv().is_err(), "a new line");
    for msg in w.press(&a, "!", Default::default()) {
        let _ = a.update(msg);
    }
    enter(&mut w, &mut a);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["32\n!"]]))));
    assert!(a.current().draft.is_empty());
    assert!(a.current().followups.queue.rows().is_empty());
    // The same digit without the keyboard in the box.
    let (mut a, _) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    let _ = a.update(Msg::TypeOn("1".into()));
    assert_eq!(a.current().reply.rows[0].picked, [0]);
    assert!(a.current().draft.is_empty());
}

/// What stands in the field for the own answer to the question in view.
fn own(a: &App) -> String {
    let reply = &a.current().reply;
    reply.fields[reply.at].text()
}
#[test]
fn the_last_thing_done_counts_and_no_words_are_lost() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().reply.rest();
    act(&mut a, 4, Act::Pick(0));
    write(&mut a, "Zig");
    assert!(a.current().reply.rows[0].picked.is_empty());
    act(&mut a, 4, Act::Pick(1));
    assert_eq!(own(&a), "Zig");
    act(&mut a, 4, Act::Own);
    assert!(a.current().reply.rows[0].picked.is_empty() && a.settled());
    act(&mut a, 4, Act::Pick(1));
    let _ = a.update(Msg::Send);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Go"]]))));
}

#[test]
fn the_arrows_walk_over_the_choices_into_the_field() {
    let (mut a, _) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    let picked = |a: &App| a.current().reply.rows[0].picked.clone();
    for (down, at) in [(true, vec![0]), (true, vec![1]), (true, vec![])] {
        act(&mut a, 4, Act::Step(down));
        assert_eq!(picked(&a), at);
    }
    assert!(a.current().reply.rows[0].mine);
    act(&mut a, 4, Act::Step(false));
    assert_eq!(picked(&a), [1]);
    // Of several the arrows only show one, and the space bar takes it.
    let many = Question {
        many: true,
        ..question("Hedef", &["Windows", "Linux"])
    };
    let (mut a, given) = app(vec![asking(vec![many])]);
    a.tab().reply.rest();
    for one in [Act::Step(true), Act::Step(true), Act::Mark, Act::Step(true)] {
        act(&mut a, 4, one);
    }
    assert_eq!(picked(&a), [1]);
    // The own words go along with what was picked.
    write(&mut a, "ve BSD");
    act(&mut a, 4, Act::Go);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Linux", "ve BSD"]]))));
}

#[test]
fn a_message_that_was_begun_before_the_question_is_not_its_answer() {
    let (mut a, given) = app(vec![]);
    write(&mut a, "Testleri de");
    let ask = asking(vec![question("Dil", &["Rust", "Go"])]);
    a.tab().pending = vec![Request::of(1, 1, 4, ask, None)];
    let _ = a.update(Msg::Window(true));
    a.tab().reply.rest();
    write(&mut a, " çalıştır");
    assert!(!a.current().reply.begun() && a.boxed().is_none());
    a.tab().response = Some(0);
    let _ = a.update(Msg::Send);
    assert!(given.try_recv().is_err());
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    // The box is free now, so what is typed is the answer. The queue waits behind it.
    write(&mut a, "Zig");
    let _ = a.update(Msg::Send);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Zig"]]))));
    let queue = &a.current().followups.queue;
    assert_eq!(queue.rows().len(), 1);
    assert_eq!(queue.rows()[0].text, "Testleri de çalıştır");

    // Or the user says that the message is the answer.
    let (mut a, given) = app(vec![]);
    write(&mut a, "Zig");
    let ask = asking(vec![question("Dil", &["Rust", "Go"])]);
    a.tab().pending = vec![Request::of(1, 1, 4, ask, None)];
    let _ = a.update(Msg::Window(true));
    a.tab().reply.rest();
    let mut w = Window::new();
    w.click(&mut a, "Kutudaki metni yanıt say");
    assert_eq!((&*a.current().draft.text(), &*own(&a)), ("", "Zig"));
    act(&mut a, 4, Act::Go);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Zig"]]))));
}

#[test]
fn enter_in_the_box_answers_before_anything_that_waits() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().followups.admit("Sonra özetle".into(), 1).unwrap();
    a.tab().reply.rest();
    // A name of a file begins in the box, where the list of files is.
    write(&mut a, "@Cargo.toml ne diyorsa");
    assert!(a.boxed().is_some());
    let _ = a.update(Msg::Send);
    let answer = rows(&[&["@Cargo.toml ne diyorsa"]]);
    assert_eq!(given.try_recv(), Ok((1, 4, answer)));
    assert!(a.current().draft.is_empty());
    assert_eq!(a.current().followups.queue.rows().len(), 1);
}

#[test]
fn every_question_keeps_its_own_words() {
    let list = ["Dil", "Hedef", "Ad"].map(|q| question(q, &["Bir", "İki"]));
    let (mut a, given) = app(vec![asking(list.to_vec())]);
    a.tab().reply.rest();
    write(&mut a, "Zig");
    act(&mut a, 4, Act::Go);
    write(&mut a, "BSD");
    act(&mut a, 4, Act::Turn(0));
    assert_eq!(own(&a), "Zig");
    write(&mut a, "!");
    act(&mut a, 4, Act::Turn(2));
    act(&mut a, 4, Act::Turn(1));
    assert_eq!(own(&a), "BSD");
    act(&mut a, 4, Act::Turn(2));
    assert_eq!(a.current().reply.answered(&a.current().pending[0].ask), 2);
    // The last one stays open.
    act(&mut a, 4, Act::Go);
    assert_eq!(
        given.try_recv(),
        Ok((1, 4, rows(&[&["Zig!"], &["BSD"], &[]])))
    );
    assert!(a.current().draft.is_empty());
}

#[test]
fn a_command_in_the_box_is_not_an_answer() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().reply.rest();
    act(&mut a, 4, Act::Pick(0));
    write(&mut a, "/git");
    let row = &a.current().reply.rows[0];
    assert_eq!((&*row.picked, &*row.own), (&[0][..], ""));
    // A second "/" says that it is meant as text.
    write(&mut a, "\u{8}\u{8}\u{8}/dev/null");
    let _ = a.update(Msg::Send);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["/dev/null"]]))));
}

#[test]
fn escape_that_only_took_a_selection_away_denies_nothing() {
    let (mut a, given) = app(vec![command()]);
    a.tab().reply.rest();
    let escape = Msg::Shortcut(Box::new(Msg::Escape));
    let _ = a.update(Msg::Mild(Box::new(escape.clone())));
    assert!(given.try_recv().is_err());
    let _ = a.update(escape);
    assert_eq!(given.try_recv(), Ok((1, 4, Answer::Deny)));
}
#[test]
fn escape_only_skips_a_question_that_nobody_began_to_answer() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().reply.rest();
    act(&mut a, 4, Act::Pick(0));
    let _ = a.update(Msg::Escape);
    act(&mut a, 4, Act::Pick(0));
    write(&mut a, "Zig");
    let _ = a.update(Msg::Escape);
    assert!(given.try_recv().is_err());
    write(&mut a, "\u{8}\u{8}\u{8}");
    let _ = a.update(Msg::Escape);
    assert_eq!(given.try_recv(), Ok((1, 4, Answer::Deny)));
}

#[test]
fn a_yes_by_keyboard_never_reaches_a_question() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    a.tab().reply.rest();
    let _ = a.update(Msg::Do(Do::Allow));
    act(&mut a, 4, Act::Go);
    assert!(given.try_recv().is_err() && a.current().waiting());
}

#[test]
fn words_beside_a_no_are_sent_with_it() {
    let (mut a, given) = app(vec![command()]);
    a.tab().reply.rest();
    act(&mut a, 4, Act::Note(Some(String::new())));
    act(&mut a, 4, Act::Note(Some("Önce sor".into())));
    // Escape gives the line up, not the request.
    let _ = a.update(Msg::Escape);
    assert!(given.try_recv().is_err() && a.current().reply.note.is_none());
    act(&mut a, 4, Act::Note(Some("Önce sor".into())));
    act(&mut a, 4, Act::Give(Answer::DenyWith("Önce sor".into())));
    let note = Answer::DenyWith("Önce sor".into());
    assert_eq!(given.try_recv(), Ok((1, 4, note)));
    assert!(a.current().reply.note.is_none());
}

#[test]
fn a_secret_answer_never_enters_the_message_box() {
    let secret = Question {
        secret: true,
        ..question("Anahtar", &[])
    };
    let (mut a, given) = app(vec![asking(vec![secret, question("Dil", &[])])]);
    a.tab().reply.rest();
    write(&mut a, "Bir mesaj");
    assert!(a.boxed().is_none() && !a.settled());
    act(&mut a, 4, Act::Secret("s3cr3t".into()));
    act(&mut a, 4, Act::Secret("x".repeat(Ask::WORDS + 1)));
    act(&mut a, 4, Act::Go);
    // The message is still there, so the next answer is not written over it.
    assert_eq!(a.current().draft.text(), "Bir mesaj");
    assert!(a.boxed().is_none());
    act(&mut a, 4, Act::Go);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["s3cr3t"], &[]]))));
    assert_eq!(a.current().draft.text(), "Bir mesaj");
}

#[test]
fn an_answer_that_is_too_long_stays_where_it_is() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust"])])]);
    a.tab().reply.rest();
    let text = Arc::new("ğ".repeat(Ask::WORDS / 2 + 1));
    let _ = a.update(Msg::Edit(Action::Edit(Edit::Paste(text.clone()))));
    let _ = a.update(Msg::Send);
    assert!(given.try_recv().is_err());
    // The user reads why, not only that it did not go.
    let said = format!("{:?}", a.toast);
    assert!(said.contains("4 KiB"), "{said}");
    assert_eq!(own(&a), *text);
}

#[test]
fn a_question_taken_back_leaves_the_words_in_the_box() {
    let (mut a, _) = app(vec![asking(vec![question("Dil", &["Rust"])])]);
    write(&mut a, "Zig");
    a.tab().pending.clear();
    let _ = a.update(Msg::Window(true));
    assert_eq!(a.current().draft.text(), "Zig");
    assert!(a.asked().is_none() && !a.current().reply.begun());
}

#[test]
fn a_question_taken_back_keeps_its_answer_beside_a_begun_message() {
    let (mut a, _) = app(vec![asking(vec![question("Dil", &["Rust"])])]);
    write(&mut a, "Zig");
    a.tab().draft = Content::with_text("Yarım mesaj");
    a.tab().pending.clear();
    let _ = a.update(Msg::Window(true));
    assert_eq!(a.current().draft.text().trim(), "Zig\n\nYarım mesaj");
}

#[test]
fn the_words_for_one_question_are_no_answer_to_the_next_one() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust"])])]);
    write(&mut a, "Zig");
    let next = asking(vec![question("Hedef", &["Linux"])]);
    a.tab().pending = vec![Request::of(1, 1, 5, next, None)];
    let _ = a.update(Msg::Window(true));
    a.tab().reply.rest();
    assert_eq!(a.current().draft.text().trim(), "Zig");
    assert!(a.boxed().is_none() && !a.current().answering());
    a.tab().response = Some(0);
    let _ = a.update(Msg::Send);
    assert!(given.try_recv().is_err());
}

#[test]
fn a_card_offers_exactly_what_its_request_allows() {
    let shows = |a: &App, words: &str| {
        let mut w = Window::new();
        w.texts(a).iter().any(|t| t.contains(words))
    };
    let (mut a, _) = app(vec![command(), Ask::new("Bash", "ls")]);
    a.tab().reply.rest();
    for words in [
        "Claude bir komut çalıştırmak istiyor",
        "Bu sohbet kapanana kadar aynı komut için izin istenmez.",
        "Bu sohbette izin ver",
        "Bir kez izin ver",
        "Nedeniyle reddet",
        "1 istek daha bekliyor",
    ] {
        assert!(shows(&a, words), "{words}");
    }
    // Codex has no place for words beside a no.
    a.tab().chat.connection = Connection::Codex;
    assert!(!shows(&a, "Nedeniyle reddet"));
    a.tab().pending.remove(0);
    let _ = a.update(Msg::Window(true));
    assert!(!shows(&a, "Bu sohbette izin ver"));

    let mut list = vec![question("Dil", &["Rust", "Go"])];
    let (a, _) = app(vec![asking(list.clone())]);
    for words in [
        "Claude sana soruyor",
        "Dil ne olsun?",
        "Rust",
        "Kendi yanıtın",
        "Yanıtla",
    ] {
        assert!(shows(&a, words), "{words}");
    }
    assert!(!shows(&a, "izin ver") && !shows(&a, "Birden fazlasını"));
    list[0].free = false;
    list[0].many = true;
    let (a, _) = app(vec![asking(list)]);
    assert!(shows(&a, "Kendi yanıtın") && shows(&a, "Birden fazlasını"));
    assert!(shows(&a, "Kendi yanıtın mesaj olarak gider."));
}

#[test]
fn a_form_that_takes_only_its_choices_is_closed_and_the_words_go_out() {
    let only = Question {
        free: false,
        ..question("Dil", &["Rust", "Go"])
    };
    let (mut a, given) = app(vec![asking(vec![only.clone()])]);
    a.tab().begin_attempt("Kur".into(), None);
    a.tab().followups.can_steer = true;
    a.tab().reply.rest();
    act(&mut a, 4, Act::Pick(0));
    write(&mut a, "Hiçbiri, önce sor");
    act(&mut a, 4, Act::Go);
    assert_eq!(given.try_recv(), Ok((1, 4, Answer::Deny)));
    let direction = a.current().followups.direction.as_deref();
    // This worker takes no direction, so the words are where they can be sent again.
    let kept = a.current().draft.text();
    let words = "Dil ne olsun?\nHiçbiri, önce sor";
    assert!(
        direction == Some(words) || kept.trim_end() == words,
        "{kept}"
    );
    // One of its choices is an ordinary answer.
    let (mut a, given) = app(vec![asking(vec![only])]);
    a.tab().reply.rest();
    act(&mut a, 4, Act::Pick(1));
    act(&mut a, 4, Act::Go);
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Go"]]))));
}

#[test]
fn a_click_on_a_choice_takes_it_and_only_a_ready_button_answers() {
    let (mut a, given) = app(vec![asking(vec![question("Dil", &["Rust", "Go"])])]);
    let mut w = Window::new();
    w.settle_on(&mut a, "Go");
    assert_eq!(a.current().reply.rows[0].picked, [1]);
    // Chosen, but the card has only just come.
    assert!(
        w.clicked(&a, "Yanıtla")
            .iter()
            .all(|m| !matches!(m, Msg::Permit(..)))
    );
    a.tab().reply.rest();
    w.click(&mut a, "Yanıtla");
    assert_eq!(given.try_recv(), Ok((1, 4, rows(&[&["Go"]]))));
}

#[test]
fn a_request_of_another_computer_is_counted_down_at_the_end() {
    let (mut a, _) = app(vec![command()]);
    a.tab().pending[0].limit = Some(PATIENCE);
    assert_eq!(a.current().pending[0].short(), None);
    a.tab().pending[0].at -= Duration::from_secs(100);
    assert!(matches!(a.current().pending[0].short(), Some(1..=20)));
    let mut w = Window::new();
    assert!(
        w.texts(&a)
            .iter()
            .any(|t| t.contains("yanıtlamazsan reddedilir"))
    );
}

fn shows(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}

#[test]
fn a_yes_that_outlives_the_chat_does_not_call_itself_one_for_the_chat() {
    let always = Ask {
        lasting: true,
        ..command()
    };
    let (a, _) = app(vec![always]);
    assert!(shows(&a, "Her zaman izin ver") && !shows(&a, "Bu sohbette izin ver"));
}

#[test]
fn a_title_names_what_is_asked_for() {
    let change = |files: &[(&str, &str)]| {
        let file = |(path, kind): &(&str, &str)| {
            let diff = if *kind == "update" {
                "@@ -1 +1 @@\\n-a\\n+b\\n"
            } else {
                "a\\n"
            };
            format!(r#"{{"path":"{path}","kind":{{"type":"{kind}"}},"diff":"{diff}"}}"#)
        };
        let files: Vec<_> = files.iter().map(file).collect();
        Ask::new("Dosya değişikliği", &format!("[{}]", files.join(",")))
    };
    let tool = |name: &str| {
        let detail = format!(
            r#"{{"Sunucu":"github","Araç":"create_issue","Girdi":{{"labels":["hata"],"n":{{"a":null}}}},"Mesaj":"Allow github to run tool create_issue?","Aracın adı":"{name}"}}"#
        );
        Ask::new("MCP aracı", &detail)
    };
    let host = r#"{"networkApprovalContext":{"host":"pypi.org","protocol":"https"}}"#;
    for (ask, title) in [
        (
            change(&[("src/takip.py", "update")]),
            "Codex takip.py dosyasını değiştirmek istiyor",
        ),
        (
            change(&[("a.py", "add")]),
            "Codex a.py dosyasını oluşturmak istiyor",
        ),
        (
            change(&[("a.py", "delete"), ("b.py", "delete")]),
            "Codex 2 dosyayı silmek istiyor",
        ),
        (
            change(&[("a.py", "add"), ("b.py", "update")]),
            "Codex 2 dosyayı değiştirmek istiyor",
        ),
        (
            tool("Create issue"),
            "Codex, github sunucusunun create_issue aracını kullanmak istiyor",
        ),
        (
            Ask::new("mcp__claude-in-chrome__navigate", "{}"),
            "Codex Chrome’u kullanmak istiyor: navigate",
        ),
        (
            Ask::new("Ağ erişimi", host),
            "Codex pypi.org adresine bağlanmak istiyor",
        ),
        (
            Ask::new("Ek izinler", "{}"),
            "Codex bu tur için ek izin istiyor",
        ),
        (Ask::new("Yeni", "{}"), "Codex izin istiyor: Yeni"),
    ] {
        let (mut a, _) = app(vec![ask]);
        a.tab().chat.connection = Connection::Codex;
        assert!(shows(&a, title), "{title}: {:?}", Window::new().texts(&a));
    }
    // What only says the title again is left out, anything else is not.
    let (a, _) = app(vec![tool("Create issue")]);
    assert!(!shows(&a, "Allow github") && !shows(&a, "Create issue"));
    let input = "{\n  \"labels\": [\"hata\"],\n  \"n\": {\"a\": null}\n}";
    assert!(shows(&a, input), "{:?}", Window::new().texts(&a));
    let (a, _) = app(vec![tool("Delete everything")]);
    assert!(shows(&a, "Delete everything"));
}

#[test]
fn a_folder_outside_of_the_project_stands_out() {
    let run = |dir: &str| Ask::new("Bash", &format!(r#"{{"command":"ls","cwd":"{dir}"}}"#));
    for (dir, words) in [
        ("/kargo", "/kargo"),
        ("/kargo/src", "/kargo/src"),
        ("/kargo-eski", "/kargo-eski, bu projenin dışında"),
        ("/kargo/../etc", "/kargo/../etc, bu projenin dışında"),
    ] {
        let (mut a, _) = app(vec![run(dir)]);
        a.tab().chat.cwd = "/kargo".into();
        let all = Window::new().texts(&a);
        // It stands under the title, and only there.
        let told: Vec<_> = all.iter().filter(|t| t.starts_with("/kargo")).collect();
        assert_eq!(told, [words]);
    }
    let windows = |dir| super::super::inside(r"C:\Kargo", dir);
    assert!(windows(r"c:\kargo\src") && windows("C:/Kargo") && windows("src"));
    assert!(!windows(r"C:\Kargo2") && !windows(r"D:\Kargo") && !windows(r"..\x"));
}

#[test]
fn a_long_request_leaves_its_buttons_and_the_message_box_in_the_window() {
    let line = "x".repeat(60);
    let long = vec![line.as_str(); 80].join("\\n");
    let long = Ask::new("Bash", &format!(r#"{{"command":"{long}"}}"#));
    let (mut a, _) = app(vec![Ask {
        session: command().session,
        ..long
    }]);
    a.tab().error = "Bir şey ters gitti.".into();
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    let low = crate::testing::WINDOW.height;
    let message = a.current().composer_bounds;
    assert!(message.height > 60. && message.y + message.height < low);
    for words in ["Bir kez izin ver", "Reddet"] {
        let at = w.spot(&a, words).unwrap_or_else(|| panic!("{words}"));
        assert!(at.y + at.height < low, "{words}: {at:?}");
    }
    // It says that there is more, until the end has been seen.
    assert!(w.spot(&a, "Devamı var").is_some());
    for _ in 0..20 {
        let task = a.update(Msg::Further(super::super::BODY));
        w.carry(&a, task);
    }
    assert!(w.spot(&a, "Devamı var").is_none());
    let short = app(vec![command()]).0;
    assert!(!shows(&short, "Devamı var"));
}

#[test]
fn a_secret_question_has_the_keyboard_and_the_message_box_keeps_out() {
    let secret = Question {
        secret: true,
        ..question("Anahtar", &[])
    };
    let (mut a, _) = app(vec![command()]);
    let mut w = Window::new();
    w.texts(&a);
    w.focus(&a);
    a.tab().pending[0].ask = asking(vec![secret, question("Dil", &[])]);
    a.tab().pending[0].key = 9;
    let task = a.update(Msg::Window(true));
    w.carry(&a, task);
    assert!(!w.focused(&a), "the message box has let go of the keyboard");
    let key = (1, 1, 9);
    let typed = |w: &mut Window, a: &App, letter| w.press(a, letter, Default::default());
    let [Msg::Permit(at, Act::Secret(text))] = &typed(&mut w, &a, "k")[..] else {
        panic!("a letter of the answer")
    };
    assert_eq!((*at, text.as_str()), (key, "k"));
    // Letters that nothing takes go there as well.
    let _ = a.update(Msg::TypeOn("4".into()));
    assert_eq!(a.current().reply.rows[0].own, "4");
    assert!(a.current().draft.is_empty() && a.hidden_answer().is_some());
    w.focus(&a);
    assert!(
        typed(&mut w, &a, "x").is_empty(),
        "the message box takes none"
    );
    // The next question can be read while it is answered, in a field on the card as well.
    let task = a.update(Msg::Permit(key, Act::Go));
    w.carry(&a, task);
    assert!(a.hidden_answer().is_none() && !w.focused(&a));
    let typed = typed(&mut w, &a, "R");
    assert!(matches!(typed[..], [Msg::Permit(at, Act::Write(_))] if at == key));
}
#[test]
fn a_request_behind_a_window_is_answered_by_nobody() {
    let covers: [fn(&mut App); 3] = [
        |a| a.tab().listing = true,
        |a| a.popup = Some(crate::app::Popup::Palette),
        |a| a.projects = true,
    ];
    for cover in covers {
        let (mut a, given) = app(vec![command()]);
        cover(&mut a);
        let _ = a.update(Msg::Release);
        sleep(GUARD);
        let _ = a.update(Msg::Release);
        act(&mut a, 4, Act::Give(Answer::Allow));
        a.tab().listing = false;
        (a.popup, a.projects) = (None, false);
        // It has just come into view, so the next key may still mean the window.
        let _ = a.update(Msg::Escape);
        assert!(given.try_recv().is_err() && a.current().pending.len() == 1);
        sleep(GUARD);
        let _ = a.update(Msg::Escape);
        assert_eq!(given.try_recv(), Ok((1, 4, Answer::Deny)));
    }
}

#[test]
fn small_window_keeps_command_and_decisions_visible_with_a_queue() {
    let (mut a, _given) = app(vec![command()]);
    let size = iced::Size::new(608., 416.);
    let _ = a.update(Msg::Size(size));
    let mut w = Window::of(size);
    for words in ["first", "second"] {
        let t = a.tab();
        t.draft = iced::widget::text_editor::Content::with_text(words);
        let msg = t.written();
        t.followups.admit(msg, 1).unwrap();
    }
    let command = w.spot(&a, "ls -la").unwrap();
    assert!(command.height > 0. && command.y >= 0.);
    for label in ["Reddet", "Bir kez izin ver"] {
        let r = w.spot(&a, label).unwrap();
        assert!(
            r.y >= command.y + command.height && r.height > 0. && r.y + r.height <= size.height
        );
    }
    assert_eq!(a.current().followups.queue.rows().len(), 2);
    assert_eq!(a.current().draft.text(), "second");
}

/// The words of a button stand in the window in their full width.
fn whole(w: &mut Window, a: &App, words: &str) {
    let told = crate::lang::say(words).into_owned();
    let font = crate::theme::weight(iced::font::Weight::Medium);
    let full = crate::fit::measure(words, 13., font);
    let at = w.spot(a, &told).unwrap_or_else(|| panic!("{told}"));
    assert!(at.width >= full - 1., "{told}: {at:?}, not {full}");
    assert!(at.x + at.width <= a.pane_width(), "{told}: {at:?}");
    assert!(at.y + at.height < a.height, "{told}: {at:?}");
}
#[test]
fn a_card_beside_a_panel_keeps_every_button_whole() {
    use crate::{lang::Language, panel};
    for language in [Language::Turkish, Language::English] {
        for height in [600., 416.] {
            let (mut a, given) = app(vec![command()]);
            let size = iced::Size::new(900., height);
            let _ = a.update(Msg::Size(size));
            a.prefs.language = language;
            crate::lang::choose(language);
            a.left = false;
            a.tab().chat.cwd = "/projeler/notlar".into();
            a.prefs.tab = panel::Tab::Changes;
            a.right = true;
            assert!(a.right_width() > 0. && a.pane_width() < 500., "docked");
            a.tab().reply.rest();
            let mut w = Window::of(size);
            w.texts(&a);
            w.settle(&mut a);
            for words in [
                "Reddet",
                "Nedeniyle reddet",
                "Bu sohbette izin ver",
                "Bir kez izin ver",
            ] {
                whole(&mut w, &a, words)
            }
            let allow = crate::lang::say("Bir kez izin ver").into_owned();
            w.click(&mut a, &allow);
            assert_eq!(given.try_recv(), Ok((1, 4, Answer::Allow)));
            let two = vec![question("Dil", &["Rust"]), question("Hedef", &["Linux"])];
            a.tab().pending = vec![Request::of(1, 1, 5, asking(two), None)];
            let _ = a.update(Msg::Window(true));
            a.tab().reply.rest();
            act(&mut a, 5, Act::Pick(0));
            act(&mut a, 5, Act::Go);
            w.texts(&a);
            w.settle(&mut a);
            for words in ["Yanıtlamadan geç", "Geri", "Yanıtla"] {
                whole(&mut w, &a, words)
            }
        }
    }
    crate::lang::choose(Language::Turkish);
}

#[test]
fn a_whole_new_file_stands_on_its_card_with_the_buttons_below() {
    let file = "let sayı = 1; // bir satır\\n".repeat(1500);
    let write = |file: &str| {
        let detail = format!(r#"{{"file_path":"/x/uzun.rs","content":"{file}"}}"#);
        app(vec![Ask::new("Write", &detail)]).0
    };
    let mut a = write(&file);
    assert!(a.current().pending[0].ask.fits());
    assert_eq!(a.current().pending[0].wish.files[0].lines(), 1500);
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    for words in ["Bir kez izin ver", "Reddet"] {
        let at = w.spot(&a, words).unwrap_or_else(|| panic!("{words}"));
        assert!(at.y + at.height < crate::testing::WINDOW.height);
    }
}
