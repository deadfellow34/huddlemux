//! Keys that the user gave to a command in place of the ones it comes with.
use super::{Do, Shortcut, all, hits, spelled};
use huddlemux_core::json::{Value, quote};
use iced::keyboard::{Key, Modifiers, key::Named};
use std::{cell::RefCell, sync::OnceLock};

/// The keys of these commands. Every other command has its usual ones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Own(Vec<(Do, &'static str)>);

thread_local! {
    /// What tips, menus and hints say. The app sets it before it draws or answers, so
    /// two apps never share it, and neither do two tests.
    static SAID: RefCell<Own> = const { RefCell::new(Own(Vec::new())) };
}
/// From here on this thread names these keys.
pub(crate) fn say(own: &Own) {
    SAID.with_borrow_mut(|said| {
        if said != own {
            said.clone_from(own)
        }
    })
}
pub(super) fn said(what: Do) -> &'static str {
    SAID.with_borrow(|said| said.combo(what))
}

/// F10 opens the menu of a window in Windows.
pub(super) const ROW: [&str; 11] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F11", "F12",
];
/// Every combination that a command may get. There are not many, so a name in the
/// settings is looked up here, and nothing else gets in.
fn offered() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let letters = ('A'..='Z').chain("ÇĞÖŞÜı".chars());
        let letters = letters.flat_map(|one| [format!("Mod {one}"), format!("Mod Shift {one}")]);
        // A sign may need Shift in one layout and not in another, so it never says so.
        let signs = ('!'..='~').filter(|one| one.is_ascii_punctuation() || *one == '0');
        let signs = signs.map(|one| format!("Mod {one}"));
        let held = ["", "Shift ", "Mod ", "Mod Shift "];
        let row = ROW.iter();
        let row = row.flat_map(|name| held.map(|held| format!("{held}{name}")));
        let all = letters.chain(signs).chain(row);
        all.filter(|combo| needed(combo).is_none()).collect()
    })
}
fn known(combo: &str) -> Option<&'static str> {
    let all = offered().iter();
    all.map(String::as_str).find(|one| *one == combo)
}
/// What else these keys are for, wherever something is written.
fn needed(combo: &str) -> Option<&'static str> {
    Some(match combo {
        "Mod A" => "tümünü seçmek",
        "Mod C" => "kopyalamak",
        "Mod V" => "yapıştırmak",
        "Mod X" | "Mod Shift X" => "kesmek",
        "Mod Z" => "geri almak",
        "Mod Y" | "Mod Shift Z" => "yinelemek",
        // shell/summon.rs offers them.
        "Mod Shift F8" => "Huddlemux’u her yerden çağırmak",
        _ => return None,
    })
}
/// Whether this very sign is typed.
pub(super) fn says(combo: &str, typed: &Key) -> bool {
    let name = combo.rsplit(' ').next();
    matches!(typed.as_ref(), Key::Character(typed) if name == Some(typed))
}
fn sign(c: char) -> bool {
    c.is_ascii_graphic() && !c.is_ascii_alphabetic()
}
/// Whether one press can mean both.
fn clash(one: &str, other: &str) -> bool {
    // The two share a key on American keyboards.
    let plain = |combo: &str| combo == "Mod +" || combo == "Mod =";
    one == other || plain(one) && plain(other)
}

impl Own {
    pub fn combo(&self, what: Do) -> &'static str {
        let own = self.0.iter().find(|(one, _)| *one == what);
        own.map_or(what.usual(), |(_, combo)| combo)
    }
    pub fn changed(&self, what: Do) -> bool {
        self.0.iter().any(|(one, _)| *one == what)
    }
    /// The same with these keys for a command, or with its usual ones.
    pub fn with(&self, what: Do, combo: Option<&'static str>) -> Self {
        let rest = self.0.iter().filter(|(one, _)| *one != what).copied();
        let new = combo.filter(|combo| *combo != what.usual());
        Self(rest.chain(new.map(|combo| (what, combo))).collect())
    }
    fn keys(&self, one: &Shortcut) -> &'static str {
        one.what.map_or(one.combo, |what| self.combo(what))
    }
    /// Another shortcut that has keys like that.
    fn other(&self, what: Do, has: impl Fn(&str) -> bool) -> Option<&'static Shortcut> {
        let mut others = all().filter(|one| one.what != Some(what));
        others.find(|one| has(self.keys(one)))
    }
    fn holder(&self, what: Do, combo: &str) -> Option<&'static Shortcut> {
        self.other(what, |keys| clash(keys, combo))
    }
    /// Without what is there twice: a command whose keys another one has gets its
    /// usual ones back, and the one that was changed last goes first.
    fn settled(mut self) -> Self {
        let twice = |own: &Self| {
            let mut all = own.0.iter();
            all.rposition(|(what, combo)| own.holder(*what, combo).is_some())
        };
        while let Some(at) = twice(&self) {
            self.0.remove(at);
        }
        self
    }
    /// What the settings say. What this version does not know is left out.
    pub fn read(v: &Value) -> Self {
        let entry = |v: &Value| {
            let pair = v.items();
            let (name, combo) = (pair.first()?.text(), pair.get(1)?.text());
            Some((named(name)?, known(combo)?))
        };
        let mut own = Self::default();
        for (what, combo) in v.items().iter().filter_map(entry) {
            if !own.changed(what) {
                own = own.with(what, Some(combo))
            }
        }
        own.settled()
    }
    pub fn write(&self) -> String {
        let pair =
            |(what, combo): &(Do, &str)| format!("[{},{}]", quote(&name(*what)), quote(combo));
        let all: Vec<_> = self.0.iter().map(pair).collect();
        format!("[{}]", all.join(","))
    }
    /// The usual keys of a command, or why it cannot have them back.
    pub(super) fn back(&self, what: Do) -> Result<Self, String> {
        let usual = what.usual();
        match self.holder(what, usual) {
            Some(one) => Err(format!(
                "{} artık “{}” için kullanılıyor. Önce onun tuşlarını değiştir.",
                spelled(usual),
                one.title
            )),
            None => Ok(self.with(what, None)),
        }
    }
    /// What this press makes of the keys of a command, or why it cannot be.
    pub(super) fn given(&self, what: Do, press: &Press) -> Result<Self, String> {
        let Press { key, typed, held } = press;
        let held = *held;
        if held.alt() {
            return Err(
                "Alt ve AltGr olmaz: onlarla karakter yazılır, Windows da onları kullanır.".into(),
            );
        }
        if held.logo() && !cfg!(target_os = "macos") {
            return Err("Windows tuşu olmaz, onunla başlayan kısayollar Windows’undur.".into());
        }
        let new = combo(press);
        let takes = |keys: &str| match &new {
            Some(new) if clash(keys, new) => true,
            // One key can have two signs, and each of them can be for something else.
            Some(new) if new.ends_with(sign) => false,
            _ => hits(keys, key, typed, held),
        };
        if takes(what.usual()) {
            return self.back(what);
        }
        let command = spelled("Mod");
        if !held.command() && matches!(key, Key::Character(_) | Key::Named(Named::Space)) {
            return Err(format!(
                "Bu tuş yazı yazmak için gerekli. {command} ile birlikte bas."
            ));
        }
        let has = |keys: &str| takes(keys) || keys == NTH && nth(key, held);
        let shown = new.as_deref().map(spelled);
        if let Some(one) = self.other(what, has) {
            let keys = shown.unwrap_or_else(|| spelled(self.keys(one)));
            return Err(format!("{keys} zaten “{}” için kullanılıyor.", one.title));
        }
        let Some((combo, shown)) = new.zip(shown) else {
            return Err("Bu tuş kısayol olamaz. Bir harf, işaret veya F tuşu seç.".into());
        };
        if let Some(why) = needed(&combo) {
            return Err(format!("{shown} {why} için gerekli."));
        }
        match known(&combo) {
            Some(combo) => Ok(self.with(what, Some(combo))),
            None => Err(format!(
                "{shown} kısayol olamaz. Bir harf, işaret veya F tuşu seç."
            )),
        }
    }
}
/// The chats of the list; the one shortcut that stands for many keys.
const NTH: &str = "Mod 1–9";
fn nth(key: &Key, held: Modifiers) -> bool {
    let digit = |s: &str| matches!(s.parse(), Ok(1..=9_u8));
    held.command() && !held.shift() && matches!(key.as_ref(), Key::Character(s) if digit(s))
}

/// The name of a command in the settings.
fn name(what: Do) -> String {
    format!("{what:?}")
}
fn named(text: &str) -> Option<Do> {
    all()
        .filter_map(|one| one.what)
        .find(|what| name(*what) == text)
}

/// A key press as the keyboard reports it: the key alone, and what it means with Shift.
#[derive(Clone, Debug)]
pub struct Press {
    pub key: Key,
    pub typed: Key,
    pub held: Modifiers,
}
impl Press {
    /// Ctrl, Shift and the like. The key that they are held for is still to come.
    pub(super) fn holds(&self) -> bool {
        use Named::*;
        let holding = |named: &Named| {
            matches!(
                named,
                Alt | AltGraph
                    | CapsLock
                    | Control
                    | Fn
                    | FnLock
                    | NumLock
                    | ScrollLock
                    | Shift
                    | Symbol
                    | SymbolLock
                    | Meta
                    | Hyper
                    | Super
            )
        };
        matches!(&self.key, Key::Named(named) if holding(named))
    }
}
/// The press in the words of the table. None for a key that has no name there.
fn combo(press: &Press) -> Option<String> {
    let one = |key: &Key| match key.as_ref() {
        Key::Character(s) => s.chars().next().filter(|c| s.len() == c.len_utf8()),
        _ => None,
    };
    let held = press.held;
    let (shift, name) = match (&press.key, one(&press.key), one(&press.typed)) {
        (Key::Named(named), ..) => (held.shift(), format!("{named:?}")),
        (_, _, Some(typed)) if sign(typed) => (false, typed.to_string()),
        // With Shift it is a sign that has no name, and without it one of the chats.
        (_, Some(key), _) if sign(key) => return None,
        (_, Some('ı'), _) => (held.shift(), "ı".into()),
        (_, Some(key), _) => (held.shift(), key.to_uppercase().collect()),
        _ => return None,
    };
    let name = match name.as_str() {
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Escape" => "Esc",
        name => name,
    };
    let mut parts = Vec::new();
    if held.command() {
        parts.push("Mod")
    } else if held.control() {
        parts.push("Ctrl")
    }
    if shift {
        parts.push("Shift")
    }
    parts.push(name);
    Some(parts.join(" "))
}

#[cfg(test)]
mod tests;
