//! The page of the shortcuts waits for new keys, and what the keyboard means then and
//! at any other time.
use super::{Do, Own, own::Press, pressed, types};
use crate::{
    app::{App, Msg, SettingsTab},
    preferences::Set,
};
use iced::{
    Event, Subscription, Task,
    event::Status,
    keyboard::{self, Key, key::Named},
};

/// The row that the next key press is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub what: Do,
    /// Why it did not get the last ones.
    pub no: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Change {
    /// The next keys are for this command.
    Ask(Do),
    Pressed(Box<Press>),
    /// The usual keys again.
    Back(Do),
}
impl From<Change> for Msg {
    fn from(what: Change) -> Self {
        Msg::Keys(what)
    }
}

/// A key press, and its text when no field took it.
struct Heard {
    press: Press,
    text: Option<String>,
    /// Something in view has taken it for itself already: a field, or marked words.
    taken: bool,
}
fn hear(event: Event, status: Status, _: iced::window::Id) -> Option<Heard> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key: typed,
        modifiers: held,
        text,
        repeat,
        ..
    }) = event
    else {
        return None;
    };
    // The terminal has it, and a program in it means something else by it.
    if status == Status::Captured && crate::console::took() {
        return None;
    }
    // Escape may already have cancelled a keyboard preview in a picker. A field takes it as
    // well, but only to lose its caret: what it stands in still has to close.
    let taken = status == Status::Captured && key == Key::Named(Named::Escape);
    if taken && crate::layer::took_escape() || repeat {
        return None;
    }
    let text = text.filter(|_| status == Status::Ignored).map(Into::into);
    let press = Press { key, typed, held };
    Some(Heard { press, text, taken })
}
/// What a press means. While a row waits it is for that row alone.
fn meant(own: &Own, waits: bool, heard: Heard) -> Option<Msg> {
    let Heard { press, text, taken } = heard;
    if waits {
        return Some(Change::Pressed(Box::new(press)).into());
    }
    match pressed(own, &press.key, &press.typed, press.held) {
        Some(msg) => {
            let msg = Msg::Shortcut(Box::new(msg));
            Some(if taken { Msg::Mild(Box::new(msg)) } else { msg })
        }
        // No field took the letter.
        None if types(press.held) => text.map(Msg::TypeOn),
        None => None,
    }
}

impl App {
    /// The row that waits, while its page is in view.
    pub(crate) fn awaiting(&self) -> Option<&Waiting> {
        let shown = self.settings_open() && self.preferences == SettingsTab::Keys;
        self.rekey.as_ref().filter(|_| shown)
    }
    pub(crate) fn listen_to_keys(&self) -> Subscription<Msg> {
        let now = (self.prefs.keys.clone(), self.awaiting().is_some());
        iced::event::listen_with(hear)
            .with(now)
            .filter_map(|((own, waits), heard)| meant(&own, waits, heard))
    }
    pub(crate) fn rekey(&mut self, change: Change) -> Task<Msg> {
        let (what, new) = match change {
            Change::Ask(what) => {
                self.rekey = Some(Waiting { what, no: None });
                return Task::none();
            }
            Change::Back(what) => (what, self.prefs.keys.back(what)),
            Change::Pressed(press) => match self.awaiting().map(|row| row.what) {
                None => return Task::none(),
                Some(_) if press.holds() => return Task::none(),
                Some(_) if press.key == Key::Named(Named::Escape) => {
                    self.rekey = None;
                    return Task::none();
                }
                Some(what) => (what, self.prefs.keys.given(what, &press)),
            },
        };
        match new {
            Ok(own) => {
                self.rekey = None;
                self.set(Set::Keys(own))
            }
            Err(no) => {
                self.rekey = Some(Waiting { what, no: Some(no) });
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests;
