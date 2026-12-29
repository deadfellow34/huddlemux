//! The language of the window. Everything is written in Turkish where it is used; if English
//! is chosen, a text is translated when it is drawn. So what the core and a computer over
//! SSH say is translated too, whichever version they have.
//!
//! `lang/*.txt` hold one text per line: Turkish, a tab, English. `{…}` stands for what is put
//! in, as in `format!`.
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    sync::LazyLock,
};

mod figures;
mod table;
#[cfg(test)]
mod tests;
pub(crate) mod waiting;

use table::Table;

/// `text::Wrapping` and the like come from iced, the function of that name is the one below.
mod widgets {
    pub use iced::widget::text;
}
pub use widgets::*;

/// Longer ones are no words of the interface.
const LONGEST: usize = 4000;
/// How many answers are remembered. A window shows a few hundred texts at once.
const KEPT: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Turkish,
    English,
}
impl Language {
    pub const ALL: [Self; 2] = [Self::Turkish, Self::English];
    pub fn code(self) -> &'static str {
        match self {
            Self::Turkish => "tr",
            Self::English => "en",
        }
    }
    pub fn read(code: &str) -> Self {
        let own = Self::ALL.into_iter().find(|one| one.code() == code);
        own.unwrap_or_default()
    }
}
/// Every language by its own name, so that it is found by who reads no other.
impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Turkish => "Türkçe",
            Self::English => "English",
        })
    }
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    Table::read(&[
        include_str!("lang/window.txt"),
        include_str!("lang/core.txt"),
    ])
});

thread_local! {
    /// What was asked for already, in the way it was asked for.
    static KNOWN: RefCell<HashMap<String, Option<Box<str>>>> = RefCell::default();
    /// Tests run beside each other, each with a language of its own.
    static CHOSEN: Cell<Option<Language>> = const { Cell::new(None) };
}

/// From now on the window speaks this one.
pub fn choose(language: Language) {
    if CHOSEN.get() == Some(language) {
        return;
    }
    CHOSEN.set(Some(language));
    if !cfg!(test) {
        huddlemux_core::lang::choose(language == Language::English)
    }
}
pub fn english() -> bool {
    match CHOSEN.get() {
        Some(own) => own == Language::English,
        // Another thread than the one of the window.
        None => !cfg!(test) && huddlemux_core::lang::english(),
    }
}

/// A text of the interface in the chosen language.
pub fn say(words: &str) -> Cow<'_, str> {
    if !english() || words.len() > LONGEST || words.is_empty() {
        return Cow::Borrowed(words);
    }
    let told = KNOWN.with_borrow_mut(|known| {
        if let Some(told) = known.get(words) {
            return told.clone();
        }
        let told = TABLE.say(words).map(String::into_boxed_str);
        if known.len() >= KEPT {
            known.clear()
        }
        known.insert(words.to_owned(), told.clone());
        told
    });
    told.map_or(Cow::Borrowed(words), |told| Cow::Owned(told.into()))
}
/// The English text of a whole one that is known, whatever language is chosen.
pub(crate) fn table_of(words: &str) -> Option<&'static str> {
    TABLE.whole(words)
}
/// For a Turkish word that means several things, "Açık": what is meant here is said beside it.
pub fn pick(turkish: &'static str, english: &'static str) -> &'static str {
    if self::english() { english } else { turkish }
}
/// A name that somebody gave, or one of ours such as “Yeni sohbet”: only a whole text that
/// is known changes, nothing inside of it.
pub fn name(words: &str) -> Cow<'_, str> {
    let told = english().then(|| TABLE.whole(words)).flatten();
    Cow::Borrowed(told.unwrap_or(words))
}

/// The text of iced, in the chosen language.
pub fn text<'a>(words: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    let words = words.into_fragment();
    let told = match say(&words) {
        Cow::Owned(told) => Some(told),
        Cow::Borrowed(_) => None,
    };
    iced::widget::text(told.map_or(words, Cow::Owned))
}
/// The same for what is not ours: a chat, a file, what an assistant wrote.
pub fn own<'a>(words: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    iced::widget::text(words)
}

/// One line of a list that opens: it shows itself in the chosen language.
#[derive(Clone, Debug, PartialEq)]
pub struct Said<T>(pub T);
impl<T: ToString> fmt::Display for Said<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&say(&self.0.to_string()))
    }
}
