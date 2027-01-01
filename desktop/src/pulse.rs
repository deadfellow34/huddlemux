//! Whether the window still hears anybody. After a freeze the user ends the program, and what
//! it was doing at that moment would be gone with it. So the thread of the window leaves a mark
//! of what it is at, and another one asks Windows every few seconds whether the window answers.
//! When it does not for a while, the mark goes into the record (crash.rs).
use crate::{
    app::{App, Msg},
    view::El,
};
use iced::Task;
use std::{
    fmt::{self, Debug, Write},
    sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
};

#[cfg(any(all(windows, not(feature = "visual-test")), test))]
pub(crate) mod watch;

/// What the thread of the window is at.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u8)]
enum Stage {
    /// It lays out and draws, or waits for the user.
    Rest,
    Message,
    Page,
}
/// So much of the name of a message is kept.
const LETTERS: usize = 40;

/// Written with every message and every page, so nobody ever waits for it.
struct Mark {
    stage: AtomicU8,
    /// The last message, eight letters each.
    name: [AtomicU64; LETTERS / 8],
}
static MARK: Mark = Mark::new();

impl Mark {
    const fn new() -> Self {
        Self {
            stage: AtomicU8::new(Stage::Rest as u8),
            name: [const { AtomicU64::new(0) }; LETTERS / 8],
        }
    }
    fn at(&self, stage: Stage) {
        self.stage.store(stage as u8, Relaxed)
    }
    fn message(&self, msg: &impl Debug) {
        let name = Name::of(msg);
        for (kept, letters) in self.name.iter().zip(name.letters.as_chunks::<8>().0) {
            kept.store(u64::from_ne_bytes(*letters), Relaxed)
        }
        self.at(Stage::Message)
    }
    /// For the record. The thread of the window stands still by then.
    #[cfg(any(all(windows, not(feature = "visual-test")), test))]
    fn words(&self, card: bool) -> String {
        let letters = self
            .name
            .iter()
            .map(|part| part.load(Relaxed).to_ne_bytes());
        let letters: Vec<u8> = letters.flatten().take_while(|c| *c != 0).collect();
        let name = String::from_utf8_lossy(&letters);
        let stage = self.stage.load(Relaxed);
        if card {
            format!("ekran kartını bekliyor, son iş {name}")
        } else if stage == Stage::Message as u8 {
            format!("{name} işinde kaldı")
        } else if stage == Stage::Page as u8 {
            format!("sayfayı hazırlarken kaldı, son iş {name}")
        } else {
            format!("çizerken ya da sistemi beklerken kaldı, son iş {name}")
        }
    }
}

/// The name of a message without what it carries, which may be the words of the user:
/// `Ssh(Result`.
struct Name {
    letters: [u8; LETTERS],
    len: usize,
    inside: bool,
}
impl Name {
    fn of(msg: &impl Debug) -> Self {
        let mut name = Self {
            letters: [0; LETTERS],
            len: 0,
            inside: false,
        };
        // It ends with an error as soon as the name is over, and nothing else is looked at.
        let _ = write!(name, "{msg:?}");
        name
    }
}
impl Write for Name {
    fn write_str(&mut self, words: &str) -> fmt::Result {
        for c in words.bytes() {
            let over = match c {
                b'(' => std::mem::replace(&mut self.inside, true),
                c => !c.is_ascii_alphabetic(),
            };
            if over || self.len == LETTERS {
                return Err(fmt::Error);
            }
            self.letters[self.len] = c;
            self.len += 1
        }
        Ok(())
    }
}

/// What iced calls for each message.
pub(crate) fn update(app: &mut App, msg: Msg) -> Task<Msg> {
    MARK.message(&msg);
    let task = app.update(msg);
    MARK.at(Stage::Rest);
    task
}
/// What iced calls for each page.
pub(crate) fn view(app: &App) -> El<'_> {
    MARK.at(Stage::Page);
    let page = app.view();
    MARK.at(Stage::Rest);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    enum Inner {
        Result(#[allow(dead_code)] u64, #[allow(dead_code)] String),
        Named {
            #[allow(dead_code)]
            text: String,
        },
        Bare,
    }
    #[derive(Debug)]
    enum Outer {
        Ssh(#[allow(dead_code)] Inner),
        Open(#[allow(dead_code)] String),
        Tick,
    }
    fn name(msg: &impl Debug) -> String {
        let mark = Mark::new();
        mark.message(msg);
        let words = mark.words(false);
        words.strip_suffix(" işinde kaldı").unwrap().to_owned()
    }

    #[test]
    fn a_message_is_named_without_the_words_it_carries() {
        let secret = || "gizli şifre".to_owned();
        assert_eq!(name(&Outer::Ssh(Inner::Result(7, secret()))), "Ssh(Result");
        let named = Inner::Named { text: secret() };
        assert_eq!(name(&Outer::Ssh(named)), "Ssh(Named");
        assert_eq!(name(&Outer::Ssh(Inner::Bare)), "Ssh(Bare");
        assert_eq!(name(&Outer::Open(secret())), "Open(");
        assert_eq!(name(&Outer::Tick), "Tick");
    }
    #[test]
    fn a_long_name_is_cut_and_the_next_one_leaves_nothing_of_it() {
        #[derive(Debug)]
        struct Aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa;
        let mark = Mark::new();
        mark.message(&Aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa);
        let long = mark.words(false);
        assert_eq!(long.split(' ').next().unwrap().len(), LETTERS);
        mark.message(&Outer::Tick);
        assert!(mark.words(false).starts_with("Tick "));
    }
    #[test]
    fn the_record_tells_where_it_stood_still() {
        let mark = Mark::new();
        mark.message(&Outer::Tick);
        assert!(mark.words(false).starts_with("Tick işinde"));
        assert!(mark.words(true).starts_with("ekran kartını bekliyor"));
        mark.at(Stage::Page);
        assert!(mark.words(false).starts_with("sayfayı hazırlarken"));
        mark.at(Stage::Rest);
        let words = mark.words(false);
        assert!(words.starts_with("çizerken") && words.ends_with("son iş Tick"));
    }
    #[test]
    fn the_app_leaves_its_marks() {
        let (mut app, _) = App::new();
        let _ = update(&mut app, Msg::Escape);
        assert!(MARK.words(false).ends_with("Escape"));
        drop(view(&app));
        assert_eq!(MARK.stage.load(Relaxed), Stage::Rest as u8);
    }
}
