use super::*;
use huddlemux_core::stream::Choice;

fn question(title: &str, options: &[&str]) -> Question {
    Question {
        free: true,
        options: options.iter().map(|o| Choice::new(o, "")).collect(),
        ..Question::new(title, title, "Hangisi?")
    }
}
fn asks(questions: Vec<Question>) -> Ask {
    let ask = Ask::with_questions("Soru", questions);
    assert!(ask.fits());
    ask
}
fn all(card: &mut Card<'_>, keys: &[Key]) -> Option<Said> {
    let (last, before) = keys.split_last().unwrap();
    for key in before {
        assert_eq!(card.press(key.clone(), true), None, "{key:?}");
    }
    card.press(last.clone(), true)
}
fn typed(text: &str) -> Key {
    Key::Text(text.into())
}
fn rows(rows: &[&[&str]]) -> Option<Said> {
    let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
    Some(Said {
        answer: Answer::Choices(rows.iter().map(row).collect()),
        beside: None,
    })
}

#[test]
fn a_choice_is_taken_by_its_number_or_with_the_arrows() {
    let ask = asks(vec![question("Dil", &["Rust", "Go"])]);
    let sent = all(&mut Card::new(&ask), &[typed("2"), Key::Enter]);
    assert_eq!(sent, rows(&[&["Go"]]));
    let sent = all(&mut Card::new(&ask), &[Key::Down, Key::Enter]);
    assert_eq!(sent, rows(&[&["Rust"]]));
    // Nothing is chosen before the user does it, and an early Enter was no answer.
    let mut card = Card::new(&ask);
    assert_eq!(card.press(Key::Enter, true), None);
    card.press(Key::Down, true);
    assert_eq!(card.press(Key::Enter, false), None);
}

#[test]
fn the_last_row_takes_own_words() {
    let ask = asks(vec![question("Dil", &["Rust", "Go"])]);
    // By its number, with the arrows, or by just typing.
    for way in [vec![typed("3")], vec![Key::Up], vec![]] {
        let mut card = Card::new(&ask);
        let words = "Zig 2\nve C".chars().map(|c| typed(&c.to_string()));
        let keys: Vec<_> = way.into_iter().chain(words).chain([Key::Enter]).collect();
        assert_eq!(all(&mut card, &keys), rows(&[&["Zig 2\nve C"]]));
    }
    // A choice that was made after that counts instead.
    let keys = [typed("Zig"), Key::Up, Key::Enter];
    let sent = all(&mut Card::new(&ask), &keys);
    assert_eq!(sent, rows(&[&["Go"]]));
    let ask = asks(vec![question("Ad", &[])]);
    let keys = [typed("Zigg"), Key::Erase, Key::Left, Key::Enter];
    assert_eq!(all(&mut Card::new(&ask), &keys), rows(&[&["Zig"]]));
}

#[test]
fn several_choices_go_with_own_words() {
    let many = Question {
        many: true,
        ..question("Hedef", &["Windows", "Linux", "macOS"])
    };
    let ask = asks(vec![many]);
    let keys = [
        typed("3"),
        typed("1"),
        typed("3"),
        Key::Up,
        typed(" "),
        typed("BSD"),
        Key::Enter,
    ];
    let sent = all(&mut Card::new(&ask), &keys);
    assert_eq!(sent, rows(&[&["Windows", "Linux", "BSD"]]));
    // Enter on a row that is not ticked means that row.
    let sent = all(&mut Card::new(&ask), &[Key::Down, Key::Down, Key::Enter]);
    assert_eq!(sent, rows(&[&["Linux"]]));
}

#[test]
fn enter_goes_through_the_questions_and_then_sends_them() {
    let ask = asks(
        ["Dil", "Hedef", "Ad"]
            .map(|q| question(q, &["A", "B"]))
            .into(),
    );
    let mut card = Card::new(&ask);
    let keys = [typed("1"), Key::Enter, typed("Kendi"), Key::Enter];
    assert_eq!(all(&mut card, &keys), None);
    assert_eq!(card.page, 2);
    // The last one can stay open.
    assert_eq!(
        card.press(Key::Enter, true),
        rows(&[&["A"], &["Kendi"], &[]])
    );
}

#[test]
fn escape_does_not_throw_words_away() {
    let ask = asks(vec![question("Dil", &["Rust"])]);
    let none = Some(Said::default());
    assert_eq!(Card::new(&ask).press(Key::Escape, true), none);
    let mut card = Card::new(&ask);
    assert_eq!(all(&mut card, &[typed("Zig"), Key::Escape]), None);
    assert_eq!(card.press(Key::Leave, true), none);
}

#[test]
fn words_that_a_form_does_not_take_become_a_message() {
    let only = Question {
        free: false,
        ..question("Dil", &["Rust", "Go"])
    };
    let ask = asks(vec![only]);
    let sent = all(&mut Card::new(&ask), &[typed("Zig"), Key::Enter]).unwrap();
    assert_eq!(sent.answer, Answer::Deny);
    assert_eq!(sent.beside.as_deref(), Some("Hangisi?\nZig"));
    let sent = all(&mut Card::new(&ask), &[typed("2"), Key::Enter]);
    assert_eq!(sent, rows(&[&["Go"]]));
}

#[test]
fn keys_and_a_paste_are_read() {
    let mut paste = None;
    let mut read = |bytes: &[u8]| {
        let mut input = bytes;
        let mut keys = Vec::new();
        while !input.is_empty() {
            keys.extend(key(&mut input, &mut paste).unwrap())
        }
        keys
    };
    assert_eq!(read(b"\x1b[A"), [Key::Up]);
    assert_eq!(read("ş".as_bytes()), [typed("ş")]);
    assert_eq!(read(b"\r"), [Key::Enter]);
    assert_eq!(read(b"\x1b[13;2u"), [typed("\n")]);
    // A line break within a paste sends nothing.
    let pasted = read("\x1b[200~bir\riki\x1b[201~".as_bytes());
    assert_eq!(pasted, [typed("bir\riki")]);
    let ask = asks(vec![question("Ad", &[])]);
    let sent = all(&mut Card::new(&ask), &[pasted[0].clone(), Key::Enter]);
    assert_eq!(sent, rows(&[&["bir\niki"]]));
}

#[test]
fn the_card_fits_its_window_and_shows_no_secret() {
    let long = "Uzun bir açıklama ".repeat(12);
    let mut q = question("Dil", &[]);
    q.options = (0..9)
        .map(|n| Choice::new(&format!("S{n}"), &long))
        .collect();
    let ask = asks(vec![q]);
    let mut card = Card::new(&ask);
    for size in [(25, 8), (60, 14), (120, 40)] {
        for at in 0..=9 {
            card.rows[0].at = Some(at);
            card.rows[0].own = "Kendi sözüm".chars().collect();
            let view = card.view(size);
            assert!(view.lines.len() < size.1, "{size:?}");
            assert!(view.lines.iter().all(|l| width(l) < size.0), "{size:?}");
            let row = if at == 9 {
                OWN.into()
            } else {
                format!("S{at}")
            };
            assert!(
                view.lines.iter().any(|l| l.contains(&row)),
                "{size:?} {row}"
            );
            assert_eq!(view.cursor.is_some(), at == 9);
        }
    }
    let secret = Question {
        secret: true,
        ..question("Anahtar", &[])
    };
    let ask = asks(vec![secret]);
    let mut card = Card::new(&ask);
    card.press(typed("s3cr3t"), true);
    let shown = card.view((80, 24)).lines.join("\n");
    assert!(shown.contains("••••••") && !shown.contains("s3cr3t"));
    let said = card.press(Key::Enter, true).unwrap();
    assert!(!record(&ask, &said).join("\n").contains("s3cr3t"));
}
