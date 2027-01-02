//! A key press as the browser wants to hear it.
use crate::shortcuts::waited;
use iced::keyboard::{
    Key as Pressed, Modifiers,
    key::{Code, Named, NativeCode, Physical},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Key {
    pub down: bool,
    pub key: String,
    pub code: String,
    /// The number Windows has for it. Old pages still ask for that.
    pub number: u32,
    pub text: Option<String>,
    pub held: u8,
    pub repeat: bool,
}
const ALT: u8 = 1;
const CTRL: u8 = 2;
const META: u8 = 4;
const SHIFT: u8 = 8;

pub fn held(m: Modifiers) -> u8 {
    let bit = |on: bool, bit: u8| if on { bit } else { 0 };
    bit(m.alt(), ALT) | bit(m.control(), CTRL) | bit(m.logo(), META) | bit(m.shift(), SHIFT)
}
fn number(key: &Pressed) -> u32 {
    use Named::*;
    let named = match key {
        Pressed::Named(named) => named,
        Pressed::Character(c) => {
            let c = c.chars().next().unwrap_or_default().to_ascii_uppercase();
            return if c.is_ascii_alphanumeric() {
                c.into()
            } else {
                0
            };
        }
        Pressed::Unidentified => return 0,
    };
    match named {
        Backspace => 8,
        Tab => 9,
        Enter => 13,
        Shift => 16,
        Control => 17,
        Alt => 18,
        Escape => 27,
        Space => 32,
        PageUp => 33,
        PageDown => 34,
        End => 35,
        Home => 36,
        ArrowLeft => 37,
        ArrowUp => 38,
        ArrowRight => 39,
        ArrowDown => 40,
        Insert => 45,
        Delete => 46,
        F1 => 112,
        F2 => 113,
        F3 => 114,
        F4 => 115,
        F5 => 116,
        F6 => 117,
        F7 => 118,
        F8 => 119,
        F9 => 120,
        F10 => 121,
        F11 => 122,
        F12 => 123,
        _ => 0,
    }
}
fn code(key: Physical) -> String {
    match key {
        // The names are those of the standard for the web.
        Physical::Code(code) if code != Code::Fn => format!("{code:?}"),
        _ => String::new(),
    }
}
/// What a press says to the page. A sign that a dead key has kept back until Enter comes
/// before it, as a press of its own.
pub fn pressed(
    typed: &Pressed,
    physical: Physical,
    text: Option<&str>,
    m: Modifiers,
    repeat: bool,
) -> Vec<Key> {
    let Some(sign) = waited(typed, text, m) else {
        return vec![key(true, typed, physical, text, m, repeat)];
    };
    let m = m & Modifiers::SHIFT;
    let own = key(true, typed, physical, text, m, repeat);
    if *typed == Pressed::Named(Named::Space) {
        return vec![own];
    }
    let letter = Pressed::Character(sign.into());
    let nowhere = Physical::Unidentified(NativeCode::Unidentified);
    vec![key(true, &letter, nowhere, Some(sign), m, false), own]
}
/// `typed`: the key with Shift and AltGr. `text`: what it writes.
pub fn key(
    down: bool,
    typed: &Pressed,
    physical: Physical,
    text: Option<&str>,
    m: Modifiers,
    repeat: bool,
) -> Key {
    let written = match typed {
        Pressed::Named(Named::Enter) => Some("\r"),
        Pressed::Named(Named::Space) => waited(typed, text, m).or(Some(" ")),
        Pressed::Named(_) => None,
        _ => text,
    };
    // Windows says Ctrl and Alt for AltGr, which writes.
    let writes = m.control() == m.alt() && !m.logo();
    let written = written.filter(|words| down && writes && !words.is_empty());
    let held = match (typed, written) {
        (Pressed::Character(_), Some(_)) => held(m) & SHIFT,
        _ => held(m),
    };
    Key {
        down,
        key: match typed {
            Pressed::Named(Named::Space) => " ".into(),
            Pressed::Named(named) => format!("{named:?}"),
            Pressed::Character(c) => c.to_string(),
            Pressed::Unidentified => "Unidentified".into(),
        },
        code: code(physical),
        number: number(typed),
        text: written.map(str::to_owned),
        held,
        repeat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn down(typed: Pressed, code: Code, text: &str, m: Modifiers) -> Key {
        key(true, &typed, Physical::Code(code), Some(text), m, false)
    }

    #[test]
    fn letters_write_and_shortcuts_do_not() {
        let own = down(
            Pressed::Character("ş".into()),
            Code::Semicolon,
            "ş",
            Modifiers::empty(),
        );
        assert_eq!((&*own.key, &*own.code, own.number), ("ş", "Semicolon", 0));
        assert_eq!(own.text.as_deref(), Some("ş"));
        let own = down(
            Pressed::Character("a".into()),
            Code::KeyA,
            "a",
            Modifiers::CTRL,
        );
        assert_eq!((own.number, own.held, own.text), (65, CTRL, None));
        // The Turkish keyboard has "@" on AltGr and Q.
        let altgr = Modifiers::CTRL | Modifiers::ALT;
        let own = down(Pressed::Character("@".into()), Code::KeyQ, "@", altgr);
        assert_eq!((own.held, own.text.as_deref()), (0, Some("@")));
        let own = down(
            Pressed::Character("A".into()),
            Code::KeyA,
            "A",
            Modifiers::SHIFT,
        );
        assert_eq!((own.held, own.text.as_deref()), (SHIFT, Some("A")));
    }

    #[test]
    fn a_sign_that_waited_for_the_next_key_is_written() {
        let altgr = Modifiers::CTRL | Modifiers::ALT;
        let told = |named, code, text, m| {
            let all = pressed(
                &Pressed::Named(named),
                Physical::Code(code),
                Some(text),
                m,
                false,
            );
            let each = all.into_iter().map(|k| (k.key, k.held, k.text.unwrap()));
            each.collect::<Vec<_>>()
        };
        let one = |key: &str, text: &str| (key.to_owned(), 0, text.to_owned());
        for m in [Modifiers::empty(), altgr] {
            for sign in ["~", "^", "`"] {
                let space = told(Named::Space, Code::Space, sign, m);
                assert_eq!(space, [one(" ", sign)]);
            }
            let enter = told(Named::Enter, Code::Enter, "^\r", m);
            assert_eq!(enter, [one("^", "^"), one("Enter", "\r")]);
        }
        let none = Modifiers::empty();
        assert_eq!(told(Named::Space, Code::Space, " ", none), [one(" ", " ")]);
        let enter = told(Named::Enter, Code::Enter, "\r", none);
        assert_eq!(enter, [one("Enter", "\r")]);
    }

    #[test]
    fn named_keys_have_the_names_of_the_web() {
        let none = Modifiers::empty();
        let own = down(Pressed::Named(Named::Enter), Code::Enter, "\r", none);
        assert_eq!(
            (&*own.key, own.number, own.text.as_deref()),
            ("Enter", 13, Some("\r"))
        );
        let own = down(Pressed::Named(Named::ArrowDown), Code::ArrowDown, "", none);
        assert_eq!(
            (&*own.key, &*own.code, own.number),
            ("ArrowDown", "ArrowDown", 40)
        );
        let own = down(Pressed::Named(Named::Space), Code::Space, " ", none);
        assert_eq!((&*own.key, own.text.as_deref()), (" ", Some(" ")));
        let own = key(
            false,
            &Pressed::Named(Named::Tab),
            Physical::Code(Code::Tab),
            None,
            none,
            false,
        );
        assert_eq!((own.down, &*own.key, own.text), (false, "Tab", None));
    }
}
