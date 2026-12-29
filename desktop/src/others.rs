//! What other windows of Ortak have changed meanwhile: settings, names of chats
//! and the list of computers. It is looked at when the user comes to this window, and
//! from time to time while it is not in use: one beside the clock has the key that brings
//! it and writes notifications, and both follow the settings.
use crate::{
    app::{App, Msg, blocking},
    notes::Notes,
    platform::{keeps, many},
    ssh::{Profile, Ui, devices},
};
use iced::Task;
use serde_json::{Map, Value};
use std::{fmt, path::Path};

/// What the files say. The numbers tell how far this window was when they were read.
#[derive(Clone)]
pub struct News {
    prefs: Option<many::News>,
    notes: Option<(Notes, u64)>,
    computers: Option<(Vec<Profile>, u64)>,
}
impl fmt::Debug for News {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("News")
    }
}
impl News {
    /// Settings and notes in the files of this folder. `asked` is what `Prefs::known` says.
    pub(crate) fn read_in(home: &Path, asked: Map<String, Value>, notes: u64) -> Self {
        Self {
            prefs: many::News::read_in(home, asked).ok(),
            notes: Notes::read_in(home).ok().map(|file| (file, notes)),
            computers: None,
        }
    }
}
impl App {
    pub(crate) fn look_at_others(&self) -> Task<Msg> {
        if !self.ready || !keeps() {
            return Task::none();
        }
        let asked = self.prefs.known();
        let (notes, computers) = (self.notes.turn(), self.ssh.turn());
        let read = move || News {
            prefs: many::News::read(asked).ok(),
            notes: Notes::again().ok().map(|file| (file, notes)),
            computers: devices::read().ok().map(|list| (list, computers)),
        };
        blocking(read, |news| Msg::Others(Box::new(news)))
    }
    /// A minute has passed.
    pub(crate) fn look_from_afar(&self) -> Task<Msg> {
        match self.focused {
            true => Task::none(),
            false => self.look_at_others(),
        }
    }
    pub(crate) fn others_said(&mut self, news: News) -> Task<Msg> {
        let mut tasks = Vec::new();
        let before = self.prefs.clone();
        if news.prefs.is_some_and(|news| self.prefs.follow(news)) {
            self.homes_kept();
            tasks.push(self.adapt(&before));
            tasks.push(self.begin_told(&before));
            self.filter()
        }
        let named = |(file, turn)| self.notes.follow(file, turn);
        if news.notes.is_some_and(named) {
            // The archive knows the titles that the chats have without a name.
            tasks.push(self.scan(false))
        }
        if let Some((list, turn)) = news.computers {
            tasks.push(self.ssh_event(Ui::Profiles(turn, list)))
        }
        Task::batch(tasks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Page, ssh::Access, testing::Window};

    #[test]
    fn a_window_shows_what_another_one_has_changed() {
        let (mut a, _) = App::new();
        a.ssh_saved();
        let mut w = Window::new();
        let list = a.ssh.profiles[1..].to_vec();
        let mut named = Notes::default();
        named.rename("Codex:a", "Kargo takibi");
        let news = |a: &App| News {
            prefs: None,
            notes: Some((named.clone(), a.notes.turn())),
            computers: Some((list.clone(), a.ssh.turn())),
        };
        let old = news(&a);
        let _ = a.others_said(news(&a));
        assert_eq!(a.notes.name("Codex:a"), Some("Kargo takibi"));
        let _ = a.update(crate::ssh::page(Access::Connect));
        assert_eq!(a.page, Page::Remote);
        assert!(!w.texts(&a).iter().any(|t| t == "Ofis"));
        // What was read before a change of this window says nothing any more.
        a.notes.rename("Codex:a", "Kargo");
        let gone = Ui::Forget(a.ssh.profiles[0].clone());
        let _ = a.update(crate::ssh::message(gone));
        let _ = a.others_said(old);
        assert_eq!(a.notes.name("Codex:a"), Some("Kargo"));
        assert_eq!(a.ssh.profiles.len(), 1);
    }
}
