//! The welcome page: at the very first start the user picks what matters most, one question
//! on each page. Every answer is the setting itself (`Set`), saved at once, so nothing is
//! lost when the window is closed in the middle, and Settings shows the same.
//!
//! It comes by itself only where the window never ran, see `when`. Whoever updates gets one
//! quiet note. Settings → Genel opens it again at any time.
use crate::{
    app::{App, Msg, Page},
    extra::{self, Card},
    kit::{Look, press},
    theme::Ink,
    toast::Toast,
    view::El,
};
use iced::{
    Subscription, Task,
    keyboard::{self, Key, key::Named},
    widget::operation,
};

mod begin;
mod chats;
mod daily;
mod end;
mod frame;
mod helpers;
mod look;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod steps;
#[cfg(test)]
mod tests;
mod when;
use steps::STEPS;
pub(crate) use when::{Mark, Start, look};

/// What brings it, in the note and in the settings.
const OPEN: &str = "Karşılama ekranını aç";

#[derive(Default)]
pub struct Own {
    /// What the settings said before the window opened.
    pub start: Start,
    /// The page that is shown.
    step: Option<usize>,
    /// It was opened from the settings, so it leads nowhere and can be closed.
    again: bool,
    /// Something was picked since it opened, here or before the last start.
    pub touched: bool,
    /// The computer whose old chats are shown, when more than one is connected.
    place: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    /// Goes on where it was left.
    Resume,
    Next,
    Back,
    Go(usize),
    /// Not now. The next start asks once whether to go on.
    Later,
    /// Everything stays as it comes. Nothing is changed.
    Defaults,
    Close,
    /// Full access for new chats: None asks, Some is the answer.
    Full(Option<bool>),
    Place(String),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Welcome(act).into()
    }
}

impl App {
    /// It covers the page. What stands in the chat behind it takes no key then.
    pub(crate) fn welcome_open(&self) -> bool {
        self.extra.welcome.step.is_some()
    }
    /// It is what the user sees: no dialog lies over it.
    pub(crate) fn welcome_front(&self) -> bool {
        self.welcome_open()
            && self.page == Page::Chat
            && self.extra.card.is_none()
            && !self.asks_stop()
            && !self.is_mini()
    }
    pub(crate) fn welcome_shows(&self, key: &str) -> bool {
        let step = self.extra.welcome.step;
        step.is_some_and(|step| STEPS[step].key == key)
    }
    /// The settings are here. `start` is what they were before this window wrote any.
    pub(crate) fn welcome_begins(&mut self) -> Task<Msg> {
        match std::mem::take(&mut self.extra.welcome.start) {
            Start::Quiet => Task::none(),
            Start::First => self.welcome_go(0),
            Start::On(key) => {
                self.extra.welcome.touched = true;
                self.welcome_go(steps::at(&key))
            }
            waits @ (Start::Updated | Start::Rests) => {
                self.extra.welcome.start = waits;
                self.welcome_note()
            }
        }
    }
    /// One note, as soon as somebody looks at the window. It does not come again.
    pub(crate) fn welcome_note(&mut self) -> Task<Msg> {
        if !self.ready || !self.focused {
            return Task::none();
        }
        let (words, name, act) = match std::mem::take(&mut self.extra.welcome.start) {
            Start::Updated => ("Önemli ayarlar artık tek ekranda.", OPEN, Act::Open),
            Start::Rests => ("Karşılama ekranı yarım kaldı.", "Devam et", Act::Resume),
            other => {
                self.extra.welcome.start = other;
                return Task::none();
            }
        };
        let key = self.prefs.welcome.key().to_owned();
        self.prefs.welcome = Mark::Told(key);
        let note = Toast::note(words).action(name, act.into());
        Task::batch([self.save(), self.toast(note)])
    }
    fn welcome_go(&mut self, step: usize) -> Task<Msg> {
        let own = &mut self.extra.welcome;
        own.step = Some(step.min(STEPS.len() - 1));
        let step = &STEPS[step.min(STEPS.len() - 1)];
        let mut tasks = vec![(step.enter)(self)];
        if !self.extra.welcome.again {
            self.prefs.welcome = Mark::At(step.key.into());
            tasks.push(self.save())
        }
        tasks.push(operation::scroll_to(
            frame::BODY,
            iced::widget::scrollable::AbsoluteOffset { x: 0., y: 0. },
        ));
        Task::batch(tasks)
    }
    /// Another chat was asked for from outside, and it would come up behind the page.
    pub(crate) fn welcome_yields(&mut self) -> Task<Msg> {
        let step = self.extra.welcome.step;
        step.map_or_else(Task::none, |step| {
            self.welcome_leaves(Mark::Later(STEPS[step].key.into()))
        })
    }
    fn welcome_leaves(&mut self, mark: Mark) -> Task<Msg> {
        self.extra.welcome.step = None;
        // Whoever opened it again has seen it, however far it got the first time.
        let again = std::mem::take(&mut self.extra.welcome.again);
        self.extra.welcome.touched = false;
        self.prefs.welcome = if again { Mark::Done } else { mark };
        Task::batch([self.save(), crate::app::focus()])
    }
    pub(crate) fn welcome_act(&mut self, act: Act) -> Task<Msg> {
        let now = self.extra.welcome.step;
        match (act, now) {
            (Act::Open, _) => {
                self.page = Page::Chat;
                // From the settings over the page of the first start it only goes back to it.
                self.extra.welcome.again |= now.is_none();
                self.welcome_go(0)
            }
            (Act::Resume, _) => {
                self.extra.welcome.touched = true;
                let step = steps::at(self.prefs.welcome.key());
                self.welcome_go(step)
            }
            (Act::Full(answer), _) => self.welcome_full(answer),
            (_, None) => Task::none(),
            (Act::Next, Some(n)) if n + 1 == STEPS.len() => self.welcome_leaves(Mark::Done),
            (Act::Next, Some(n)) => self.welcome_go(n + 1),
            (Act::Back, Some(0)) if self.extra.welcome.again => self.welcome_act(Act::Close),
            (Act::Back, Some(n)) => self.welcome_go(n.saturating_sub(1)),
            (Act::Go(n), _) => self.welcome_go(n),
            (Act::Later, Some(n)) => {
                let again = self.extra.welcome.again;
                let left = self.welcome_leaves(Mark::Later(STEPS[n].key.into()));
                if again {
                    return left;
                }
                let words = "Seçtiklerin kaydedildi. Karşılama ekranı Ayarlar → Genel’de.";
                Task::batch([left, self.toast(Toast::new(words))])
            }
            (Act::Defaults | Act::Close, _) => self.welcome_leaves(Mark::Done),
            (Act::Place(id), _) => {
                self.extra.welcome.place = Some(id);
                Task::none()
            }
        }
    }
    /// Escape goes one page back. At the first start it never closes anything: all that was
    /// picked is saved, but the user would not know where the rest went.
    /// One that a field on the page took for itself (`mild`) only leaves the field.
    pub(crate) fn welcome_escape(&mut self, mild: bool) -> Task<Msg> {
        if mild {
            return Task::none();
        }
        self.welcome_act(match self.extra.welcome.again {
            true => Act::Close,
            false => Act::Back,
        })
    }
    /// Enter goes on, where nothing on the page took it for itself.
    pub(crate) fn welcome_keys(&self) -> Option<Subscription<Msg>> {
        self.welcome_front()
            .then(|| iced::event::listen_with(|event, status, _| enters(&event, status)))
    }
    /// What would go into the chat behind the page.
    pub(crate) fn welcome_keeps(&self, msg: &Msg) -> bool {
        self.welcome_open() && matches!(msg, Msg::TypeOn(_) | Msg::Dropped(_))
    }
    /// Full access as the mode of every new chat. The question says what that means.
    fn welcome_full(&mut self, answer: Option<bool>) -> Task<Msg> {
        self.extra.card = match answer {
            None => Some(Card::Full),
            Some(_) => None,
        };
        if answer != Some(true) {
            return Task::none();
        }
        let begin = self.prefs.begin.clone();
        self.update(begin.with_mode(huddlemux_core::mode::Mode::Full).into())
    }
    /// The row in Settings → Genel.
    pub(crate) fn welcome_setting(&self, c: Ink) -> El<'_> {
        crate::kit::setting(
            "Karşılama ekranı",
            "Dil, asistanlar, yeni sohbetin modeli ve yetkisi, alt ajanlar ve eski sohbetler sırayla.",
            press("Aç", Look::Outline, Some(Act::Open.into())),
            c,
        )
    }
}
fn enters(event: &iced::Event, status: iced::event::Status) -> Option<Msg> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(Named::Enter),
        modifiers,
        repeat: false,
        ..
    }) = event
    else {
        return None;
    };
    let free = status == iced::event::Status::Ignored && modifiers.is_empty();
    free.then(|| Act::Next.into())
}
