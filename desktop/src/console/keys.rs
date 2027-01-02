//! What a key means in the terminal: something for the terminal itself, or the signs that the
//! program in it gets.
use alacritty_terminal::{grid::Scroll, term::TermMode};
use iced::keyboard::{
    Key, Location, Modifiers,
    key::{Code, Named, Physical},
};

/// A key press as iced tells it.
pub(super) struct Press<'a> {
    pub key: &'a Key,
    /// What it means with Shift and AltGr.
    pub typed: &'a Key,
    pub code: Physical,
    pub place: Location,
    pub held: Modifiers,
    pub text: Option<&'a str>,
}
/// What the terminal does itself.
#[derive(Clone, Copy, Debug)]
pub(super) enum Own {
    Copy,
    Paste,
    /// The marked text goes into the message.
    Quote,
    /// The keyboard goes back to the message box.
    Leave,
    /// The next terminal, or the one before.
    Step(bool),
    New,
    Close,
    Scroll(Scroll),
}
#[derive(Debug)]
pub(super) enum Means {
    Own(Own),
    Bytes(Vec<u8>),
    /// The window may have it.
    Nothing,
}

/// The letter of a key. Where letters are not latin, the place of the key counts.
fn letter(key: &Key, code: Physical) -> Option<char> {
    Some(match key.to_latin(code)? {
        // The two letters of Turkish that other layouts have as one.
        'ı' | 'İ' => 'i',
        one => one.to_ascii_lowercase(),
    })
}
/// The keys that never reach the program. `marked`: some text is marked. `mac`: Cmd is there
/// for copying, so Ctrl is left to the program.
fn own(p: &Press, mode: TermMode, marked: bool, mac: bool) -> Option<Own> {
    let (shift, control, alt) = (p.held.shift(), p.held.control(), p.held.alt());
    let screen = mode.contains(TermMode::ALT_SCREEN);
    if mac && p.held.logo() {
        return match letter(p.key, p.code)? {
            'c' => Some(Own::Copy),
            'v' => Some(Own::Paste),
            _ => None,
        };
    }
    if alt {
        return None;
    }
    if let Key::Named(named) = p.key {
        return Some(match (named, control, shift) {
            (Named::Escape, false, true) => Own::Leave,
            (Named::Tab, true, back) => Own::Step(back),
            (Named::Insert, true, false) => Own::Copy,
            (Named::Insert, false, true) => Own::Paste,
            (Named::PageUp, false, true) => Own::Scroll(Scroll::PageUp),
            (Named::PageDown, false, true) => Own::Scroll(Scroll::PageDown),
            // A shell knows nothing better to do with them.
            (Named::PageUp, false, false) if !screen => Own::Scroll(Scroll::PageUp),
            (Named::PageDown, false, false) if !screen => Own::Scroll(Scroll::PageDown),
            (Named::Home, true, true) => Own::Scroll(Scroll::Top),
            (Named::End, true, true) => Own::Scroll(Scroll::Bottom),
            _ => return None,
        });
    }
    if !control {
        return None;
    }
    Some(match (letter(p.key, p.code)?, shift) {
        ('c', true) => Own::Copy,
        // Without marked text it stops the program, as everywhere.
        ('c', false) if marked && !mac => Own::Copy,
        ('v', shift) if shift || !mac => Own::Paste,
        ('e', true) => Own::Quote,
        ('t', true) => Own::New,
        ('w', true) => Own::Close,
        _ => return None,
    })
}
/// Shift, Alt and Ctrl as the number that programs expect.
fn number(held: Modifiers) -> u8 {
    1 + u8::from(held.shift()) + 2 * u8::from(held.alt()) + 4 * u8::from(held.control())
}
/// An arrow and its like: a letter, which stands behind other signs when something is held.
fn arrow(end: char, held: Modifiers, short: bool) -> String {
    match number(held) {
        1 if short => format!("\x1bO{end}"),
        1 => format!("\x1b[{end}"),
        n => format!("\x1b[1;{n}{end}"),
    }
}
fn counted(own: u8, held: Modifiers) -> String {
    match number(held) {
        1 => format!("\x1b[{own}~"),
        n => format!("\x1b[{own};{n}~"),
    }
}
/// The keys beside the letters.
fn named(key: Named, held: Modifiers, mode: TermMode) -> Option<String> {
    let cursor = mode.contains(TermMode::APP_CURSOR);
    let alt = if held.alt() { "\x1b" } else { "" };
    Some(match key {
        Named::ArrowUp => arrow('A', held, cursor),
        Named::ArrowDown => arrow('B', held, cursor),
        Named::ArrowRight => arrow('C', held, cursor),
        Named::ArrowLeft => arrow('D', held, cursor),
        Named::Home => arrow('H', held, cursor),
        Named::End => arrow('F', held, cursor),
        Named::F1 => arrow('P', held, true),
        Named::F2 => arrow('Q', held, true),
        Named::F3 => arrow('R', held, true),
        Named::F4 => arrow('S', held, true),
        Named::Insert => counted(2, held),
        Named::Delete => counted(3, held),
        Named::PageUp => counted(5, held),
        Named::PageDown => counted(6, held),
        Named::F5 => counted(15, held),
        Named::F6 => counted(17, held),
        Named::F7 => counted(18, held),
        Named::F8 => counted(19, held),
        Named::F9 => counted(20, held),
        Named::F10 => counted(21, held),
        Named::F11 => counted(23, held),
        Named::F12 => counted(24, held),
        Named::Enter if mode.contains(TermMode::LINE_FEED_NEW_LINE) => format!("{alt}\r\n"),
        Named::Enter => format!("{alt}\r"),
        Named::Escape => format!("{alt}\x1b"),
        Named::Backspace if held.control() => format!("{alt}\x08"),
        Named::Backspace => format!("{alt}\x7f"),
        Named::Tab if held.shift() => "\x1b[Z".into(),
        Named::Tab => format!("{alt}\t"),
        Named::Space if held.control() => format!("{alt}\0"),
        Named::Space => format!("{alt} "),
        _ => return None,
    })
}
/// A sign that a dead key has kept back, and then what the key after it says itself.
fn late(p: &Press, mode: TermMode) -> Option<String> {
    let sign = crate::shortcuts::waited(p.key, p.text, p.held)?;
    match p.key {
        Key::Named(Named::Space) => Some(sign.to_owned()),
        Key::Named(key) => {
            let own = named(*key, p.held & Modifiers::SHIFT, mode)?;
            Some(format!("{sign}{own}"))
        }
        _ => None,
    }
}
/// The number block, for a program that wants to tell it from the other keys. Its digits
/// stay digits: whoever has switched them on means them.
fn block(p: &Press) -> Option<String> {
    if p.place != Location::Numpad || number(p.held) != 1 {
        return None;
    }
    let sign = match p.key.as_ref() {
        Key::Named(Named::Enter) => 'M',
        Key::Character("*") => 'j',
        Key::Character("+") => 'k',
        Key::Character("-") => 'm',
        Key::Character("/") => 'o',
        _ => return None,
    };
    Some(format!("\x1bO{sign}"))
}
/// The sign of a letter with Ctrl.
fn control(p: &Press) -> Option<u8> {
    let of = |c: char| {
        Some(match c {
            'a'..='z' => c as u8 & 0x1f,
            '@' | '2' | ' ' => 0,
            '[' | '3' => 27,
            '\\' | '4' => 28,
            ']' | '5' => 29,
            '^' | '6' => 30,
            '_' | '/' | '7' => 31,
            '?' | '8' => 127,
            _ => return None,
        })
    };
    // Where a layout has another letter, the place of the key counts, as for "ğ" and "ş".
    let place = || match p.code {
        Physical::Code(Code::BracketLeft) => Some(27),
        Physical::Code(Code::Backslash) => Some(28),
        Physical::Code(Code::BracketRight) => Some(29),
        _ => None,
    };
    let own = [p.typed, p.key].into_iter();
    let own = own.filter_map(|key| letter(key, p.code));
    own.filter_map(of).next().or_else(place)
}
fn typed(p: &Press, mac: bool) -> Option<Vec<u8>> {
    let text = p.text.filter(|text| !text.chars().any(char::is_control));
    let (control_held, alt) = (p.held.control(), p.held.alt());
    // On a Mac the other signs of a key stand behind Alt.
    if !control_held && (!alt || mac) {
        return text.map(|text| text.as_bytes().to_vec());
    }
    if control_held && alt {
        // AltGr is both of them on Windows, and types.
        return match text {
            Some(text) => Some(text.as_bytes().to_vec()),
            None => control(p).map(|sign| vec![0x1b, sign]),
        };
    }
    if control_held {
        return control(p).map(|sign| vec![sign]);
    }
    let text = text.or(match p.typed {
        Key::Character(text) => Some(text.as_str()),
        _ => None,
    })?;
    Some([b"\x1b", text.as_bytes()].concat())
}
pub(super) fn means(p: &Press, mode: TermMode, marked: bool) -> Means {
    on(p, mode, marked, cfg!(target_os = "macos"))
}
fn on(p: &Press, mode: TermMode, marked: bool, mac: bool) -> Means {
    if let Some(own) = own(p, mode, marked, mac) {
        return Means::Own(own);
    }
    // The other keys with Cmd are those of the window.
    if p.held.logo() {
        return Means::Nothing;
    }
    let pad = || mode.contains(TermMode::APP_KEYPAD).then(|| block(p));
    let signs = late(p, mode).or_else(|| pad().flatten());
    let signs = signs.or_else(|| match p.key {
        Key::Named(key) => named(*key, p.held, mode),
        _ => None,
    });
    match signs.map(String::into_bytes).or_else(|| typed(p, mac)) {
        Some(bytes) => Means::Bytes(bytes),
        None => Means::Nothing,
    }
}

/// A copied text on its way to the program.
#[derive(Debug, PartialEq)]
pub(super) struct Pasted {
    pub bytes: Vec<u8>,
    /// Every line of it would run at once, without a look at it.
    pub asks: bool,
}
pub(super) fn pasted(text: &str, mode: TermMode) -> Pasted {
    let whole = mode.contains(TermMode::BRACKETED_PASTE);
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    // One line that was copied with its end is only written.
    let text = match text.trim_end_matches('\r') {
        line if !line.contains('\r') => line,
        _ => &text,
    };
    // No sign in it may act as a key, or say that the paste is over.
    let plain = text
        .chars()
        .filter(|c| !c.is_control() || "\r\t".contains(*c));
    let plain: String = plain.collect();
    let asks = !whole && plain.contains('\r');
    let bytes = match whole && !plain.is_empty() {
        true => format!("\x1b[200~{plain}\x1b[201~").into_bytes(),
        false => plain.into_bytes(),
    };
    Pasted { bytes, asks }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::empty();
    fn char(text: &str) -> Key {
        Key::Character(text.into())
    }
    fn says(key: Key, typed: &str, held: Modifiers, mode: TermMode) -> Means {
        let shown = match &key {
            Key::Character(_) if !typed.is_empty() => char(typed),
            key => key.clone(),
        };
        let p = Press {
            key: &key,
            typed: &shown,
            code: Physical::Code(Code::F20),
            place: Location::Standard,
            held,
            text: Some(typed).filter(|text| !text.is_empty()),
        };
        on(&p, mode, false, false)
    }
    fn bytes(key: Key, typed: &str, held: Modifiers, mode: TermMode) -> String {
        match says(key, typed, held, mode) {
            Means::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_key_says_what_programs_expect() {
        let (shift, alt, control) = (Modifiers::SHIFT, Modifiers::ALT, Modifiers::CTRL);
        let app = TermMode::APP_CURSOR | TermMode::ALT_SCREEN;
        for (key, held, mode, wanted) in [
            (Named::ArrowUp, NONE, TermMode::NONE, "\x1b[A"),
            (Named::ArrowUp, NONE, app, "\x1bOA"),
            (Named::ArrowLeft, control, app, "\x1b[1;5D"),
            (Named::ArrowRight, shift | alt, TermMode::NONE, "\x1b[1;4C"),
            (Named::Home, NONE, TermMode::NONE, "\x1b[H"),
            (Named::End, NONE, app, "\x1bOF"),
            (Named::F1, NONE, TermMode::NONE, "\x1bOP"),
            (Named::F4, shift, TermMode::NONE, "\x1b[1;2S"),
            (Named::F5, NONE, TermMode::NONE, "\x1b[15~"),
            (Named::F12, control, TermMode::NONE, "\x1b[24;5~"),
            (Named::Delete, NONE, TermMode::NONE, "\x1b[3~"),
            (Named::PageUp, NONE, app, "\x1b[5~"),
            (Named::Enter, NONE, TermMode::NONE, "\r"),
            (Named::Enter, alt, TermMode::NONE, "\x1b\r"),
            (Named::Tab, NONE, TermMode::NONE, "\t"),
            (Named::Tab, shift, TermMode::NONE, "\x1b[Z"),
            (Named::Escape, NONE, TermMode::NONE, "\x1b"),
            (Named::Backspace, NONE, TermMode::NONE, "\x7f"),
            (Named::Backspace, control, TermMode::NONE, "\x08"),
            (Named::Space, control, TermMode::NONE, "\0"),
        ] {
            let told = bytes(Key::Named(key), "", held, mode);
            assert_eq!(told, wanted, "{key:?} {held:?}");
        }
        assert_eq!(bytes(Key::Named(Named::Space), " ", NONE, app), " ");
    }
    #[test]
    fn letters_of_turkish_and_signs_with_altgr_are_typed() {
        for letter in ["a", "ğ", "ı", "İ", "ş", "â", "€"] {
            assert_eq!(bytes(char(letter), letter, NONE, TermMode::NONE), letter);
        }
        let altgr = Modifiers::CTRL | Modifiers::ALT;
        for (key, sign) in [
            ("q", "@"),
            ("3", "#"),
            ("4", "$"),
            ("7", "{"),
            ("0", "}"),
            ("8", "["),
            ("9", "]"),
            ("*", "\\"),
            ("-", "|"),
        ] {
            assert_eq!(bytes(char(key), sign, altgr, TermMode::NONE), sign);
        }
        // Nothing is typed by it, so it is Ctrl and Alt.
        assert_eq!(bytes(char("a"), "", altgr, TermMode::NONE), "\x1b\x01");
    }
    #[test]
    fn a_sign_that_waited_for_the_next_key_is_typed() {
        let altgr = Modifiers::CTRL | Modifiers::ALT;
        let (space, enter) = (Key::Named(Named::Space), Key::Named(Named::Enter));
        let lines = TermMode::LINE_FEED_NEW_LINE;
        for (key, text, held, mode, wanted) in [
            (&space, "~", NONE, TermMode::NONE, "~"),
            (&space, "^", NONE, TermMode::NONE, "^"),
            (&space, "`", NONE, TermMode::NONE, "`"),
            (&space, "~", altgr, TermMode::NONE, "~"),
            (&enter, "^\r", NONE, TermMode::NONE, "^\r"),
            (&enter, "^\r", NONE, lines, "^\r\n"),
            (&enter, "~\r", altgr, TermMode::NONE, "~\r"),
            // Nothing waited.
            (&space, " ", NONE, TermMode::NONE, " "),
            (&space, " ", altgr, TermMode::NONE, "\x1b\0"),
            (&space, " ", Modifiers::ALT, TermMode::NONE, "\x1b "),
            (&space, "\0", Modifiers::CTRL, TermMode::NONE, "\0"),
            (&enter, "\r", NONE, TermMode::NONE, "\r"),
            (&enter, "\r", NONE, lines, "\r\n"),
            (&enter, "\r", Modifiers::ALT, TermMode::NONE, "\x1b\r"),
        ] {
            let told = bytes(key.clone(), text, held, mode);
            assert_eq!(told, wanted, "{key:?} {text:?} {held:?}");
        }
    }
    #[test]
    fn letters_with_ctrl_become_their_signs() {
        let control = Modifiers::CTRL;
        for (key, sign) in [
            ("c", 3u8),
            ("C", 3),
            ("d", 4),
            ("ı", 9),
            ("z", 26),
            ("[", 27),
            ("\\", 28),
            ("/", 31),
        ] {
            let told = bytes(char(key), "", control, TermMode::NONE);
            assert_eq!(told.as_bytes(), [sign], "{key}");
        }
        let at = |code, key: &str| {
            let key = char(key);
            let p = Press {
                key: &key,
                typed: &key,
                code: Physical::Code(code),
                place: Location::Standard,
                held: control,
                text: None,
            };
            control_sign(&p)
        };
        // Turkish Q has other letters there, and Russian has others everywhere.
        assert_eq!(at(Code::BracketLeft, "ğ"), Some(27));
        assert_eq!(at(Code::BracketRight, "ü"), Some(29));
        assert_eq!(at(Code::KeyC, "с"), Some(3));
        assert_eq!(at(Code::F20, "é"), None);
    }
    fn control_sign(p: &Press) -> Option<u8> {
        super::control(p)
    }
    #[test]
    fn alt_stands_before_a_letter_or_types_another_sign_on_a_mac() {
        assert_eq!(
            bytes(char("b"), "b", Modifiers::ALT, TermMode::NONE),
            "\x1bb"
        );
        let press = |typed, held, text| Press {
            key: &Key::Unidentified,
            typed,
            code: Physical::Code(Code::KeyV),
            place: Location::Standard,
            held,
            text,
        };
        let sign = char("√");
        let p = press(&sign, Modifiers::ALT, Some("√"));
        let told = on(&p, TermMode::NONE, false, true);
        assert!(matches!(told, Means::Bytes(bytes) if bytes == "√".as_bytes()));
        // Cmd copies and pastes there, and Ctrl+V means something to many programs.
        let v = char("v");
        let with = |held| {
            on(
                &Press {
                    key: &v,
                    ..press(&v, held, None)
                },
                TermMode::NONE,
                true,
                true,
            )
        };
        assert!(matches!(with(Modifiers::LOGO), Means::Own(Own::Paste)));
        assert!(matches!(with(Modifiers::CTRL), Means::Bytes(bytes) if bytes == [22]));
    }
    #[test]
    fn a_few_keys_belong_to_the_terminal() {
        let (shift, control) = (Modifiers::SHIFT, Modifiers::CTRL);
        let own = |key: Key, held| match says(key, "", held, TermMode::NONE) {
            Means::Own(own) => format!("{own:?}"),
            other => format!("{other:?}"),
        };
        let both = control | shift;
        for (key, held, wanted) in [
            (Key::Named(Named::Escape), shift, "Leave"),
            (Key::Named(Named::Tab), control, "Step(false)"),
            (Key::Named(Named::Tab), both, "Step(true)"),
            (Key::Named(Named::PageUp), NONE, "Scroll(PageUp)"),
            (Key::Named(Named::Insert), shift, "Paste"),
            (char("v"), control, "Paste"),
            (char("V"), both, "Paste"),
            (char("C"), both, "Copy"),
            (char("e"), both, "Quote"),
            (char("t"), both, "New"),
            (char("w"), both, "Close"),
        ] {
            assert_eq!(own(key, held), wanted);
        }
        // Those of the window reach the program.
        for (key, sign) in [("w", 23), ("k", 11), ("n", 14), ("b", 2), ("p", 16)] {
            let told = bytes(char(key), "", control, TermMode::NONE);
            assert_eq!(told.as_bytes(), [sign]);
        }
        let key = char("c");
        let p = Press {
            key: &key,
            typed: &key,
            code: Physical::Code(Code::KeyC),
            place: Location::Standard,
            held: control,
            text: None,
        };
        let marked = on(&p, TermMode::NONE, true, false);
        assert!(matches!(marked, Means::Own(Own::Copy)), "{marked:?}");
        // A program with a screen of its own turns its pages itself.
        let page = says(Key::Named(Named::PageUp), "", NONE, TermMode::ALT_SCREEN);
        assert!(matches!(page, Means::Bytes(_)));
    }
    #[test]
    fn the_number_block_is_told_apart_when_a_program_wants_it() {
        let at = |key: Key, text, mode| {
            let p = Press {
                key: &key,
                typed: &key,
                code: Physical::Code(Code::F20),
                place: Location::Numpad,
                held: NONE,
                text,
            };
            match on(&p, mode, false, false) {
                Means::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
                other => panic!("{other:?}"),
            }
        };
        let (enter, plus) = (Key::Named(Named::Enter), char("+"));
        let app = TermMode::APP_KEYPAD;
        assert_eq!(at(enter.clone(), None, TermMode::NONE), "\r");
        assert_eq!(at(enter, None, app), "\x1bOM");
        assert_eq!(at(plus.clone(), Some("+"), TermMode::NONE), "+");
        assert_eq!(at(plus, Some("+"), app), "\x1bOk");
        assert_eq!(at(char("5"), Some("5"), app), "5");
    }
    #[test]
    fn a_pasted_text_can_do_nothing_but_be_text() {
        let of = |text: &str, mode| {
            let Pasted { bytes, asks } = pasted(text, mode);
            (String::from_utf8(bytes).unwrap(), asks)
        };
        let whole = TermMode::BRACKETED_PASTE;
        assert_eq!(of("ls\n", TermMode::NONE), ("ls".into(), false));
        assert_eq!(of("a\r\nb\n", TermMode::NONE), ("a\rb\r".into(), true));
        assert_eq!(of("a\nb", whole), ("\x1b[200~a\rb\x1b[201~".into(), false));
        let evil = "a\x1b[201~rm\x03\u{9b}x\ty";
        assert_eq!(of(evil, TermMode::NONE).0, "a[201~rmx\ty");
        assert_eq!(of(evil, whole).0, "\x1b[200~a[201~rmx\ty\x1b[201~");
        assert_eq!(of("\x1b", whole).0, "");
    }
}
