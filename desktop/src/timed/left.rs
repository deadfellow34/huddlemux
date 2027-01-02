//! What can still come back: a form that was left with something in it, a job that was
//! deleted, and the history. What another computer keeps is asked about before it goes.
use super::{
    Act, Form, Window,
    file::{self, Edit, minutes},
    when::How,
};
use crate::{
    app::{App, Msg, focus},
    stored::Both,
    toast::Toast,
};
use huddlemux_core::connection::Connection;
use iced::{
    Task,
    keyboard::{Key, key::Named},
    widget::text_editor::{self, Binding, KeyPress},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// The form as it was opened: words, clock, repetition, days, assistant, and the two switches.
pub(super) type First = (String, String, How, u8, Connection, bool, bool);

/// The button that was pressed once and now asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sure {
    /// A job of the other computer, in this revision.
    Order(u64, u64),
    Past,
}
pub(super) const SURE: &str = "Silinsin mi?";

/// The keys of the box for the words. Alone it does not say that it took Escape.
pub(super) fn binding(press: KeyPress) -> Option<Binding<Msg>> {
    let writes = matches!(press.status, text_editor::Status::Focused { .. });
    match press.key {
        Key::Named(Named::Escape) if writes => Some(Binding::Sequence(vec![Binding::Unfocus])),
        _ => Binding::from_key_press(press),
    }
}
impl Form {
    fn now(&self) -> First {
        (
            self.text.text().trim_end().to_owned(),
            self.at.clone(),
            self.how,
            self.days,
            self.connection,
            self.there,
            self.edits,
        )
    }
    /// Whatever differs from now on was changed by the user.
    pub(super) fn opens(mut self) -> Window {
        self.first = Some(self.now());
        Window::Form(Box::new(self))
    }
    fn changed(&self) -> bool {
        self.first
            .as_ref()
            .is_some_and(|first| *first != self.now())
    }
    /// A job for one time has switched itself off when that was over. With another time it is
    /// meant to run, as the form says. The list cannot tell it from one that the user has
    /// switched off before.
    pub(super) fn runs_again(&self) -> bool {
        self.first.as_ref().is_some_and(|(_, at, how, days, ..)| {
            *how == How::Once
                && (minutes(at), *how, *days) != (minutes(&self.at), self.how, self.days)
        })
    }
}
impl App {
    /// Escape, while the window of the jobs is open. In a field it only takes the caret away
    /// once something was changed.
    pub(crate) fn timed_escape(&mut self) -> Option<Task<Msg>> {
        let open = self.timed.open.as_ref()?;
        if self.mild && matches!(open, Window::Form(f) if f.changed()) {
            return Some(Task::none());
        }
        let left = self.timed_leaves(None);
        Some(Task::batch([left, focus()]))
    }
    /// Shows this instead. What was typed in a form stays behind a message over the page.
    pub(super) fn timed_leaves(&mut self, next: Option<Window>) -> Task<Msg> {
        self.timed.sure = None;
        let old = std::mem::replace(&mut self.timed.open, next);
        let Some(Window::Form(form)) = old.filter(|w| matches!(w, Window::Form(_))) else {
            return Task::none();
        };
        if form.saving.is_some() {
            // It may still be refused.
            self.timed.parting = Some(*form);
            return Task::none();
        }
        match form.changed() {
            true => self.timed_offers(*form, Toast::new("İş kaydedilmedi.")),
            false => Task::none(),
        }
    }
    fn timed_offers(&mut self, form: Form, toast: Toast) -> Task<Msg> {
        // What is written in a field cannot be shared between threads, as a message has to be.
        let form = Arc::new(Mutex::new(form));
        self.toast(toast.action("Geri al", Act::Again(form).into()))
    }
    pub(super) fn timed_again(&mut self, form: &Mutex<Form>) -> Task<Msg> {
        let Ok(mut form) = form.lock().map(|form| form.clone()) else {
            return Task::none();
        };
        form.saving = None;
        let left = self.timed_leaves(Some(Window::Form(Box::new(form))));
        Task::batch([left, iced::widget::operation::focus(super::FIELD)])
    }
    /// The answer to a save. None when the list that came with it is all that counts.
    pub(super) fn timed_saved(&mut self, ticket: u64, wrong: Option<&str>) -> Option<Task<Msg>> {
        let own = |f: &Form| f.saving == Some(ticket);
        if let Some(form) = self.timed.parting.take_if(|f| own(f)) {
            let why = wrong?;
            let toast = Toast::error(format!("İş kaydedilmedi. {why}"));
            return Some(self.timed_offers(form, toast));
        }
        let Some(Window::Form(f)) = self.timed.open.as_mut() else {
            return None;
        };
        if !own(f) {
            return None;
        }
        f.saving = None;
        if let Some(why) = wrong {
            f.wrong = Some(why.to_owned());
            return Some(Task::none());
        }
        self.timed.open = Some(Window::List(None));
        None
    }
    pub(super) fn timed_drop(&mut self, id: u64) -> Task<Msg> {
        let place = self.timed.all.iter().position(|t| t.id == id);
        let Some(place) = place else {
            return Task::none();
        };
        self.timed_edit_then(Edit::Drop(id), move |read| Act::Dropped(place, read))
    }
    pub(super) fn timed_dropped(&mut self, place: usize, all: file::Kept) -> Task<Msg> {
        let (all, mut gone) = all;
        let read = self.timed_act(Act::Read(Ok((all, Vec::new()))));
        let Some(order) = gone.pop() else {
            return read;
        };
        let back = Act::Bring(place, Box::new(order)).into();
        let toast = Toast::new("Zamanlanmış iş silindi.").action("Geri al", back);
        Task::batch([read, self.toast(toast)])
    }
    /// The first press asks where the other computer has a history too: that one is lost.
    pub(super) fn past_clear(&mut self) -> Task<Msg> {
        if self.far_place().is_some() && self.sends_there() && !self.timed_sure(Sure::Past) {
            return Task::none();
        }
        let there = self.there_ask(json!({"action":"clear"}));
        let here = self.past_edit_then(std::mem::take, |read| Act::Cleared(read).into());
        Task::batch([there, here])
    }
    pub(super) fn past_cleared(&mut self, (all, gone): Both) -> Task<Msg> {
        self.timed.past.all = all;
        if gone.is_empty() {
            return Task::none();
        }
        let toast = Toast::new("Geçmiş temizlendi.").action("Geri al", Act::PastBack(gone).into());
        self.toast(toast)
    }
    pub(super) fn past_back(&mut self, mut gone: Vec<Value>) -> Task<Msg> {
        self.past_edit(move |all| {
            gone.retain(|old| all.iter().all(|v| v["id"] != old["id"]));
            all.splice(0..0, gone);
        })
    }
    /// Whether this button was pressed before. If not, it asks now.
    pub(super) fn timed_sure(&mut self, what: Sure) -> bool {
        let sure = self.timed.sure.take() == Some(what);
        self.timed.sure = (!sure).then_some(what);
        sure
    }
}
impl Act {
    /// Everything else that the user presses takes the question back.
    pub(super) fn keeps_question(&self) -> bool {
        use super::there::To;
        matches!(
            self,
            Act::Clear
                | Act::Read(_)
                | Act::PastRead(_)
                | Act::Saved(..)
                | Act::There(To::Drop(..) | To::Told(..) | To::Saved(..))
        )
    }
}
