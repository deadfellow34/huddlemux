//! The way to the next chat that has something for the user, in the order of
//! the list.
use super::act::Which;
use crate::{
    app::{App, ArchiveRow, Msg, Tab},
    ssh::Ui,
    toast::Toast,
};
use iced::Task;

/// How much a chat is in need of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    /// An answer or a failure that was not seen yet.
    News,
    /// It stands still until the user says something.
    Waits,
}

impl App {
    fn call(&self, row: ArchiveRow) -> Option<Call> {
        let (tab, row) = match row {
            ArchiveRow::Open(id, row) => (Some(id), row),
            ArchiveRow::Session(row) => (None, Some(row)),
            _ => return None,
        };
        let open = self.tabs.iter().find(|t| Some(t.id) == tab);
        if open.is_some_and(Tab::stands_still) {
            return Some(Call::Waits);
        }
        let marked = || self.key_of(Which { tab, row });
        let marked = || marked().is_some_and(|key| self.notes.later(&key));
        let news = open.is_some_and(|t| t.fresh || t.unread) || marked();
        news.then_some(Call::News)
    }
    /// The next one after the open chat, round the end of the list. Those that
    /// wait come before those that are only done.
    fn next_call(&self) -> Option<ArchiveRow> {
        let id = self.current().id;
        let open = |row: &ArchiveRow| matches!(row, ArchiveRow::Open(tab, _) if *tab == id);
        let at = self.rows.iter().position(open);
        let (before, after) = self.rows.split_at(at.map_or(0, |at| at + 1));
        let others = after.iter().chain(before).filter(|row| !open(row));
        let others = others.copied().chain(self.folded_calls());
        let calls: Vec<_> = others
            .filter_map(|row| Some((self.call(row)?, row)))
            .collect();
        let most = calls.iter().map(|(call, _)| *call).max()?;
        calls.into_iter().find_map(|(call, row)| {
            let first = call == most;
            first.then_some(row)
        })
    }
    /// Chats that have something to say, in a project that is folded in the list.
    fn folded_calls(&self) -> impl Iterator<Item = ArchiveRow> + '_ {
        let grouped = self.prefs.grouped && self.prefs.scope.is_none();
        let folded = |key: &str| {
            self.notes
                .folder(key)
                .is_some_and(|folder| self.prefs.closed.iter().any(|name| name == folder))
        };
        let closed = self.library.rows.iter().enumerate();
        let closed = closed.filter(move |(_, r)| {
            (grouped || !self.prefs.closed.is_empty() && folded(&r.key))
                && self.in_scope(&r.chat.cwd, false)
                && self.notes.later(&r.key)
                && !self.automatic(&r.key)
        });
        let closed = closed.filter(|(i, r)| {
            let is = |row: &ArchiveRow| matches!(row, ArchiveRow::Session(n) if n == i);
            let open = self.tabs.iter().any(|t| t.matches(&r.chat));
            !open && !self.notes.away(&r.key, r.last) && !self.rows.iter().any(is)
        });
        let closed = closed.map(|(i, _)| ArchiveRow::Session(i));
        let named = |id: u64| {
            let is = |row: &ArchiveRow| matches!(row, ArchiveRow::Open(tab, _) if *tab == id);
            self.rows.iter().any(is)
        };
        let tabs = self.tabs.iter().enumerate();
        let tabs = tabs.filter(move |(i, t)| *i != self.active && t.ssh.is_none());
        let tabs = tabs.filter(move |(_, t)| {
            let key = crate::notes::key(&t.chat);
            (grouped || key.as_deref().is_some_and(folded))
                && self.in_scope(&t.chat.cwd, false)
                && (t.calls() || key.as_deref().is_some_and(|k| self.notes.later(k)))
                && !named(t.id)
        });
        tabs.map(|(_, t)| ArchiveRow::Open(t.id, None))
            .chain(closed)
    }
    pub(crate) fn no_call(&self) -> bool {
        self.next_far().is_none() && self.next_call().is_none() && self.call_elsewhere().is_none()
    }
    /// Only a chat of this computer opens others of it. That it does so for a moment
    /// marks nothing in it as read.
    fn come_home(&mut self) -> Task<Msg> {
        if self.current().ssh.is_none() {
            return Task::none();
        }
        match self.tabs.iter().rposition(|t| t.ssh.is_none()) {
            Some(i) => {
                self.active = i;
                Task::none()
            }
            None => self.ssh_event(Ui::Local),
        }
    }
    pub(crate) fn go_to_call(&mut self) -> Task<Msg> {
        // The list of the computer in view, in the order that is seen.
        if let Some(open) = self.next_far() {
            return self.update(open);
        }
        let open = match self.next_call() {
            Some(ArchiveRow::Open(id, _)) => self.update(Msg::Focus(id)),
            Some(ArchiveRow::Session(row)) => {
                let home = self.come_home();
                Task::batch([home, self.update(Msg::Open(row))])
            }
            _ => match self.call_elsewhere() {
                Some(open) => return self.update(open),
                None => {
                    let words = "Bekleyen veya okunmamış başka sohbet yok.";
                    return self.toast(Toast::new(words));
                }
            },
        };
        let key = self.key_of(self.this_chat());
        let folder = key.as_deref().and_then(|key| self.notes.folder(key));
        let old = (self.prefs.closed.len(), self.prefs.folded.len());
        self.prefs
            .closed
            .retain(|name| Some(name.as_str()) != folder);
        if self.prefs.grouped && self.prefs.scope.is_none() && folder.is_none() {
            let home = self.home_of(&self.current().chat.cwd).to_owned();
            self.prefs.folded.retain(|dir| *dir != home);
            if !self.whole.contains(&home)
                && !self
                    .rows
                    .iter()
                    .any(|r| matches!(r, ArchiveRow::Open(id, _) if *id == self.current().id))
            {
                self.whole.push(home);
            }
        }
        self.arrange();
        let save = if old != (self.prefs.closed.len(), self.prefs.folded.len()) {
            self.save()
        } else {
            Task::none()
        };
        Task::batch([open, save, self.show_row(self.this_chat())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, shortcuts::Do, testing::Window, worker::Request};
    use huddlemux_core::connection::Connection;
    use iced::Size;

    const NAMES: [&str; 5] = ["Bir", "İki", "Üç", "Dört", "Beş"];

    /// Five open chats; the last one is in front.
    fn app() -> App {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(Size::new(1200., 700.)));
        for (i, name) in NAMES.iter().enumerate() {
            if i > 0 {
                let _ = a.update(Msg::New(Connection::Claude));
            }
            let t = a.tab();
            t.chat.cwd = "/projeler/notlar".into();
            t.title = (*name).into();
            t.add_doc(Doc::new(true, "Soru".into()))
        }
        a.filter();
        a
    }
    fn asks(a: &mut App, i: usize) {
        let ask = Request::new(
            a.tabs[i].id,
            0,
            1,
            "Bash".into(),
            r#"{"command":"ls"}"#.into(),
        );
        a.tabs[i].pending.push(ask);
        a.filter()
    }
    fn go(a: &mut App) -> String {
        let _ = a.update(Msg::Shortcut(Box::new(Msg::Do(Do::Waiting))));
        a.current().title.clone()
    }

    #[test]
    fn those_that_wait_come_before_those_that_are_done() {
        let mut a = app();
        a.tabs[3].fresh = true;
        asks(&mut a, 0);
        asks(&mut a, 2);
        let first = go(&mut a);
        let second = go(&mut a);
        let mut both = [first.as_str(), second.as_str()];
        both.sort_unstable();
        assert_eq!(both, ["Bir", "Üç"]);
        assert_eq!(go(&mut a), first, "it goes round");
        for t in &mut a.tabs {
            t.pending.clear()
        }
        a.filter();
        assert_eq!(go(&mut a), "Dört");
        // It was seen now, and nothing else calls.
        assert_eq!(go(&mut a), "Dört");
        let words = "Bekleyen veya okunmamış başka sohbet yok.";
        assert!(Window::new().texts(&a).iter().any(|t| t == words));
    }
    #[test]
    fn the_order_is_that_of_the_list() {
        let mut a = app();
        for i in [1, 3] {
            a.tabs[i].unread = true
        }
        a.filter();
        let shown = a.rows.iter().filter(|row| a.call(**row).is_some());
        let first = shown.copied().next().unwrap();
        // The open chat is the first of the list or stands after others.
        let id = a.current().id;
        let at = |id: u64| {
            let is = |row: &ArchiveRow| matches!(row, ArchiveRow::Open(tab, _) if *tab == id);
            a.rows.iter().position(is).unwrap()
        };
        let mut calls = [a.tabs[1].id, a.tabs[3].id];
        calls.sort_by_key(|tab| (at(*tab) < at(id), at(*tab)));
        assert!(matches!(first, ArchiveRow::Open(..)));
        let _ = go(&mut a);
        assert_eq!(a.current().id, calls[0]);
        let _ = go(&mut a);
        assert_eq!(a.current().id, calls[1]);
    }
    #[test]
    fn time_order_reaches_a_manual_mark_in_a_closed_folder() {
        let mut a = app();
        a.prefs.grouped = false;
        a.tabs[2].chat.id = Some("manual".into());
        let key = crate::notes::key(&a.tabs[2].chat).unwrap();
        a.notes.file(&key, "Sonra", 5);
        a.notes.mark(&key, true);
        a.prefs.closed = vec!["Sonra".into()];
        a.filter();
        assert_eq!(go(&mut a), "Üç");
        assert!(a.prefs.closed.is_empty());
        assert!(
            a.rows
                .iter()
                .any(|r| matches!(r, ArchiveRow::Open(id, _) if *id == a.current().id))
        );
        assert!(a.no_call());
    }
    #[test]
    fn a_chat_in_a_folded_project_is_reached() {
        let mut a = app();
        a.prefs.grouped = true;
        a.prefs.folded = vec!["/projeler/notlar".into()];
        a.tabs[2].unread = true;
        a.filter();
        let named = |row: &ArchiveRow| matches!(row, ArchiveRow::Open(..));
        assert!(!a.rows.iter().any(named));
        assert_eq!(go(&mut a), "Üç");
        assert!(a.no_call());
    }
    #[test]
    fn a_closed_chat_in_a_folded_project_is_reached_as_well() {
        let mut a = app();
        a.prefs.grouped = true;
        a.prefs.folded = vec!["/projeler/kargo".into()];
        let mut chat = a.tabs[0].chat.clone();
        chat.cwd = "/projeler/kargo".into();
        chat.id = Some("kapali".into());
        let key = crate::notes::key(&chat).unwrap();
        a.library = std::sync::Arc::new(crate::data::Library {
            rows: vec![crate::data::Row {
                title: "Kapalı".into(),
                query: "kapalı".into(),
                key: key.clone(),
                chat,
                last: huddlemux_core::time::now() - 60,
            }],
            ..Default::default()
        });
        a.filter();
        assert!(a.no_call());
        a.notes.mark(&key, true);
        assert!(!a.rows.iter().any(|r| matches!(r, ArchiveRow::Session(_))));
        assert!(matches!(a.next_call(), Some(ArchiveRow::Session(0))));
    }
    #[test]
    fn the_words_over_the_chat_lead_to_the_next_one_that_waits() {
        let mut a = app();
        a.left = false;
        asks(&mut a, 0);
        asks(&mut a, 1);
        let mut w = Window::new();
        let pressed = w.clicked(&a, "2 sohbet seni bekliyor");
        assert!(matches!(pressed[..], [Msg::Do(Do::Waiting)]));
    }
    #[test]
    fn a_plan_of_another_project_is_reached_from_the_list_of_one() {
        let mut a = app();
        a.tabs[1].chat.cwd = "/projeler/kargo".into();
        let named = |a: &App| {
            let ids = a.rows.iter().filter_map(|row| match row {
                ArchiveRow::Open(id, _) => Some(*id),
                _ => None,
            });
            ids.collect::<Vec<_>>().contains(&a.tabs[1].id)
        };
        a.prefs.scope = Some("/projeler/notlar".into());
        a.filter();
        assert!(!named(&a));
        let t = &mut a.tabs[1];
        t.turn = 1;
        t.begin_attempt("Planla".into(), None);
        t.docs.last_mut().unwrap().propose("# Plan");
        let attempt = t.docs.last_mut().unwrap().attempt.as_mut().unwrap();
        attempt.finish(false, false, false);
        t.response = None;
        let _ = a.update(Msg::Release);
        assert!(named(&a));
        assert_eq!(go(&mut a), "İki");
    }
    #[test]
    fn from_a_chat_of_another_computer_it_opens_one_of_this() {
        let mut a = app();
        let mut chat = a.tabs[0].chat.clone();
        chat.id = Some("eski".into());
        let key = crate::notes::key(&chat).unwrap();
        a.library = std::sync::Arc::new(crate::data::Library {
            rows: vec![crate::data::Row {
                title: "Eski".into(),
                query: "eski".into(),
                key: key.clone(),
                chat,
                last: 1,
            }],
            ..Default::default()
        });
        a.notes.mark(&key, true);
        a.tabs[4].unread = true;
        a.far("Ofis", "/srv/proje".into());
        a.filter();
        // The one that is open already comes first and is seen by that.
        assert_eq!(go(&mut a), "Beş");
        a.tabs[4].unread = true;
        a.active = 5;
        let _ = a.come_home();
        assert!(a.current().title == "Beş" && a.current().unread);
        a.tabs[4].unread = false;
        a.active = 5;
        assert_eq!(go(&mut a), "Eski");
        assert!(a.current().ssh.is_none() && a.current().error.is_empty());
        assert!(a.tabs.iter().all(|t| t.error.is_empty()));
    }
}
