//! What the row menu does with a chat: name it, put it away, find its folder.
use super::pick::What;
use crate::{
    app::{App, ArchiveRow, Msg, Page, Popup, blocking, focus},
    data::Library,
    layout::{CARD, HEADER},
    notes,
    platform::FOLDED,
    toast::Toast,
};
use huddlemux_core::time;
use iced::{
    Task,
    widget::{operation, scrollable},
};
use std::{path::PathBuf, sync::Arc};

/// The field that takes a new name.
pub const FIELD: &str = "chat-name";

/// A chat of the list: its open tab, its archive record, or both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Which {
    pub tab: Option<u64>,
    pub row: Option<usize>,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Turn the title of a chat into a field.
    Name(Which),
    /// The same for the open chat.
    NameThis,
    /// One of another computer that is not open here, by its key and its title.
    NameFar(String, String),
    AwayFar(String),
    Typed(String),
    Named,
    PutAway(Which),
    BringBack(String),
    /// Pins the chat with this key, or takes the pin away.
    Pin(String),
    /// Mark a chat to come back to it, or say that nothing is left in it.
    Later(Which, bool),
    /// Chooses the chat with this key, or all up to it.
    Pick(String, bool),
    Chosen(What),
    BringAllBack(Arc<Vec<(String, Option<i64>)>>),
    /// Puts away what nobody has used for a month.
    PutOldAway,
    Shelf,
    /// The list stands by project, or by time.
    Group(bool),
    /// Folds the chats of a project, or shows them.
    Fold(PathBuf),
    /// Closes a folder of the user, or opens it.
    Close(String),
    /// All chats of a project, however many.
    Whole(PathBuf),
    Folder(PathBuf),
    /// Put a text on the clipboard and say what it was.
    Copy(&'static str, String),
}
/// A chat that is getting a name.
#[derive(Clone, Debug)]
pub struct Naming {
    /// The field stands over the chat, not in the list.
    pub here: bool,
    pub tab: Option<u64>,
    pub key: Option<String>,
    pub text: String,
}

/// Messages after which the user is elsewhere. A name that is being typed is
/// kept then, like in any list of files.
fn leaves(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::Focus(_)
            | Msg::Open(_)
            | Msg::New(_)
            | Msg::Nth(_)
            | Msg::Cycle(_)
            | Msg::Only(_)
            | Msg::Page(_)
            | Msg::Preferences(_)
            | Msg::Popup(Some(_))
            | Msg::Projects
            | Msg::Palette(_)
            | Msg::Menu(_)
            | Msg::Edit(_)
            | Msg::ToggleLeft
            | Msg::Quit
    )
}

const OUT_OF_REACH: &str =
    "Bu işaret sohbetin bilgisayarında duruyor ve oraya bağlı değilsin. Önce yeniden bağlan.";

impl App {
    pub(crate) fn act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::NameThis => {
                let titled = self.page == Page::Chat && !self.current().welcome();
                let name = self.name_chat(self.this_chat(), titled);
                if self.naming.is_some() {
                    self.lift_panel();
                    self.panel.list |= !titled && self.list_yields()
                }
                return name;
            }
            Act::Name(which) => return self.name_chat(which, false),
            Act::NameFar(key, text) => {
                self.popup = None;
                self.naming = Some(Naming {
                    here: false,
                    tab: None,
                    key: Some(key),
                    text,
                });
                return Task::batch([operation::focus(FIELD), operation::select_all(FIELD)]);
            }
            Act::AwayFar(key) => return self.put_key_away(key, None),
            Act::Typed(text) => {
                if let Some(n) = &mut self.naming {
                    n.text = text
                }
            }
            Act::Named => return Task::batch([self.keep_name(), focus()]),
            Act::PutAway(which) => {
                self.popup = None;
                return match self.label_key(which) {
                    Some(key) => self.put_key_away(key, which.tab),
                    None => focus(),
                };
            }
            Act::BringBack(key) => {
                self.popup = None;
                self.toast = None;
                if self.marked_out_of_reach(&key) {
                    return self.toast(Toast::error(OUT_OF_REACH));
                }
                self.notes.put_away(&key, None);
                let there = self.mark_there(&key, "away", false);
                self.arrange();
                return Task::batch([focus(), self.save_notes(), there]);
            }
            Act::Pin(key) => {
                self.popup = None;
                let on = !self.pinned(&key);
                if !on && self.marked_out_of_reach(&key) {
                    return self.toast(Toast::error(OUT_OF_REACH));
                }
                self.prefs.pinned.retain(|k| *k != key);
                let there = self.mark_there(&key, "pin", on);
                if on && !self.marks_there(&key) {
                    self.prefs.pinned.push(key)
                }
                self.filter();
                return Task::batch([focus(), self.save(), there]);
            }
            Act::Later(which, on) => {
                self.popup = None;
                if let Some(key) = self.key_of(which) {
                    self.notes.mark(&key, on)
                }
                let tab = self.tabs.iter_mut().find(|t| Some(t.id) == which.tab);
                if let Some(t) = tab.filter(|_| !on) {
                    (t.fresh, t.unread) = (false, false)
                }
                return Task::batch([focus(), self.save_notes()]);
            }
            Act::Pick(key, range) => self.pick_chat(key, range),
            Act::Chosen(what) => return self.with_picked(what),
            Act::BringAllBack(keys) => return self.bring_all_back(&keys),
            Act::PutOldAway => {
                let old = self.old_chats();
                return self.put_all_away(old);
            }
            Act::Shelf => {
                self.shelf = !self.shelf;
                self.arrange()
            }
            Act::Group(on) => {
                self.projects = false;
                self.prefs.grouped = on;
                self.archive_offset = 0.;
                self.arrange();
                let top = scrollable::AbsoluteOffset { x: 0., y: 0. };
                let up = operation::scroll_to("recent", top);
                return Task::batch([up, focus(), self.save()]);
            }
            Act::Fold(dir) => {
                let folded = &mut self.prefs.folded;
                let known = folded.len();
                folded.retain(|d| *d != dir);
                if folded.len() == known {
                    folded.truncate(FOLDED - 1);
                    folded.insert(0, dir)
                }
                self.arrange();
                return self.save();
            }
            Act::Close(name) => {
                let closed = &mut self.prefs.closed;
                let known = closed.len();
                closed.retain(|n| *n != name);
                if closed.len() == known {
                    closed.truncate(FOLDED - 1);
                    closed.insert(0, name)
                }
                self.arrange();
                return self.save();
            }
            Act::Whole(dir) => {
                self.whole.push(dir);
                self.arrange()
            }
            Act::Folder(dir) => {
                self.popup = None;
                return blocking(
                    move || crate::platform::reveal(dir),
                    |done| match done {
                        Ok(()) => Msg::Seen,
                        Err(e) => Msg::Say(Toast::error(e)),
                    },
                );
            }
            Act::Copy(what, text) => {
                self.popup = None;
                let toast = self.toast(Toast::new(format!("{what} kopyalandı.")));
                return Task::batch([iced::clipboard::write(text), toast, focus()]);
            }
        }
        Task::none()
    }
    fn put_key_away(&mut self, key: String, tab: Option<u64>) -> Task<Msg> {
        self.popup = None;
        let there = self.mark_there(&key, "away", true);
        if !self.marks_there(&key) {
            self.notes.put_away(&key, Some(time::now()))
        }
        self.arrange();
        let undo = Act::BringBack(key).into();
        let toast = self.toast(Toast::new("Sohbet arşivlendi.").action("Geri al", undo));
        let close = match tab {
            Some(id) => self.update(Msg::Close(id)),
            None => focus(),
        };
        Task::batch([close, toast, self.save_notes(), there])
    }
    /// The chat in view needs no mark any longer.
    pub(crate) fn read_marked(&mut self) -> Task<Msg> {
        if self.page != Page::Chat {
            return Task::none();
        }
        let key = self.key_of(self.this_chat());
        let Some(key) = key.filter(|key| self.notes.later(key)) else {
            return Task::none();
        };
        self.notes.mark(&key, false);
        self.save_notes()
    }
    /// The chats were read again, so they may have other places now. An open menu stays
    /// with the chat it was opened for.
    pub(crate) fn renew_library(&mut self, library: Arc<Library>) {
        let key = match self.popup {
            Some(Popup::Row(_, Some(row), _)) => self.library.rows.get(row).map(|r| &r.key),
            _ => None,
        };
        let key = key.cloned();
        self.library = self.notes.apply(library);
        if let (Some(key), Some(Popup::Row(tab, _, y))) = (key, self.popup) {
            let row = self.library.rows.iter().position(|r| r.key == key);
            let known = tab.is_some() || row.is_some();
            self.popup = known.then_some(Popup::Row(tab, row, y))
        }
    }
    /// Where a chat stands in the notes.
    pub(crate) fn key_of(&self, which: Which) -> Option<String> {
        let row = which.row.and_then(|i| self.library.rows.get(i));
        let tab = which
            .tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id));
        row.map(|r| r.key.clone()).or_else(|| {
            tab.filter(|t| t.ssh.is_none())
                .and_then(|t| notes::key(&t.chat))
        })
    }
    /// The open chat, with its archive record when it has one.
    pub(crate) fn this_chat(&self) -> Which {
        let tab = self.current().id;
        let row = self.rows.iter().find_map(|r| match r {
            ArchiveRow::Open(id, row) if *id == tab => *row,
            _ => None,
        });
        Which {
            tab: Some(tab),
            row,
        }
    }
    fn name_chat(&mut self, which: Which, here: bool) -> Task<Msg> {
        self.popup = None;
        let tab = which
            .tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id));
        let row = which.row.and_then(|i| self.library.rows.get(i));
        let title = match (tab, row) {
            (Some(t), _) => t.title.clone(),
            (None, Some(r)) => r.title.clone(),
            _ => return focus(),
        };
        self.naming = Some(Naming {
            here,
            tab: which.tab,
            key: self.label_key(which),
            text: title,
        });
        let show = if here {
            Task::none()
        } else {
            self.left = true;
            self.show_row(which)
        };
        let take = Task::batch([operation::focus(FIELD), operation::select_all(FIELD)]);
        Task::batch([show, take])
    }
    /// Scrolls the list so that a chat is on screen. Rows outside do not
    /// exist as widgets, so a field there could not take the focus.
    pub(super) fn show_row(&mut self, which: Which) -> Task<Msg> {
        // Its row was pressed, so it is in view.
        if self.is_far() {
            return Task::none();
        }
        let mut y = 0.;
        for row in &self.rows {
            let height = match row {
                row if row.chat() => CARD,
                _ => HEADER,
            };
            let found = match *row {
                ArchiveRow::Open(id, _) => which.tab == Some(id),
                ArchiveRow::Session(i) => which.tab.is_none() && which.row == Some(i),
                _ => false,
            };
            if found {
                let room = self.height - super::LIST_TOP - super::FOOT_H - CARD;
                let shown = self.archive_offset..self.archive_offset + room.max(0.);
                if shown.contains(&y) {
                    return Task::none();
                }
                self.archive_offset = (y - room / 2.).max(0.);
                return operation::scroll_to(
                    "recent",
                    scrollable::AbsoluteOffset {
                        x: 0.,
                        y: self.archive_offset,
                    },
                );
            }
            y += height
        }
        Task::none()
    }
    /// Takes over the typed name. An empty one gives the chat its own title
    /// back.
    pub(crate) fn keep_name(&mut self) -> Task<Msg> {
        let Some(n) = self.naming.take() else {
            return Task::none();
        };
        let name = notes::tidy(&n.text);
        let tab = n
            .tab
            .and_then(|id| self.tabs.iter_mut().find(|t| t.id == id));
        if let Some(t) = tab {
            if t.title == name {
                return Task::none();
            }
            if !name.is_empty() {
                t.title.clone_from(&name);
                t.named = n.key.is_none();
            } else if let Some(d) = t.docs.iter().find(|d| d.asked()) {
                t.title = huddlemux_core::naming::of(&d.raw)
            }
        }
        let Some(key) = n.key else {
            self.arrange();
            return Task::none();
        };
        self.notes.rename(&key, &name);
        let library = if name.is_empty() {
            // The archive knows the title it had before.
            self.scan(false)
        } else {
            self.library = self.notes.apply(std::mem::take(&mut self.library));
            Task::none()
        };
        self.arrange();
        Task::batch([library, self.save_notes()])
    }
    /// A chat named before its first answer has no key yet. It gets its note
    /// as soon as the assistant tells its identity.
    pub(crate) fn settle_names(&mut self) -> Task<Msg> {
        let mut changed = false;
        let mut heirs = Vec::new();
        for t in self.tabs.iter_mut().filter(|t| t.named) {
            let key = match t.ssh.is_some() {
                true => crate::ssh::list::tab_key(t),
                false => notes::key(&t.chat),
            };
            if let Some(key) = key {
                self.notes.rename(&key, &t.title);
                if let Some(previous) = t.continuation.as_ref().and_then(|p| p.source.as_deref()) {
                    self.notes.link(&key, previous);
                    heirs.push((key, previous.to_owned()));
                }
                t.named = false;
                changed = true;
            }
        }
        if changed {
            let tags = heirs.iter().map(|(to, from)| self.tags_along(to, from));
            let tags = Task::batch(tags.collect::<Vec<_>>());
            let labels = heirs.iter().map(|(to, from)| self.label_along(to, from));
            let labels = Task::batch(labels.collect::<Vec<_>>());
            Task::batch([labels, tags, self.save_notes()])
        } else {
            Task::none()
        }
    }
    /// A chat that goes on with another assistant stays in its folder and keeps its colour.
    fn label_along(&mut self, to: &str, from: &str) -> Task<Msg> {
        let folder = self.chat_folder(from).unwrap_or_default().to_owned();
        let tint = self.chat_tint(from);
        let own = self.chat_folder(to).is_some() || self.chat_tint(to) != 0;
        if own || folder.is_empty() && tint == 0 {
            return Task::none();
        }
        self.notes.file(to, &folder, tint);
        self.label_there(to, tint, &folder)
    }
    /// The task that keeps a half typed name before `msg` leads elsewhere.
    pub(crate) fn leave_name(&mut self, msg: &Msg) -> Task<Msg> {
        if self.naming.is_some() && leaves(msg) {
            self.keep_name()
        } else {
            Task::none()
        }
    }
    pub(crate) fn save_notes(&mut self) -> Task<Msg> {
        self.notes.hand_over();
        blocking(notes::save, Msg::Saved)
    }
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Act(act)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::Row, testing::Window};
    use huddlemux_core::{chat::Chat, connection::Connection};

    /// Two chats of the archive; the first one is open as well.
    fn app() -> App {
        let (mut a, _) = App::new();
        let dir = std::env::temp_dir();
        let row = |id: &str, title: &str, last| {
            let mut chat = Chat::at(Connection::Codex, dir.clone(), None).unwrap();
            chat.id = Some(id.into());
            Row {
                title: title.into(),
                query: title.to_lowercase(),
                key: notes::key(&chat).unwrap(),
                chat,
                last,
            }
        };
        let now = time::now();
        let rows = vec![row("a", "ilk", now - 60), row("b", "ikinci", now - 120)];
        a.library = Arc::new(Library {
            rows,
            ..Library::default()
        });
        a.tab().chat = a.library.rows[0].chat.clone();
        a.tab().title = "ilk".into();
        a.arrange();
        a
    }
    fn key(a: &App, row: usize) -> String {
        a.library.rows[row].key.clone()
    }
    fn typed(a: &mut App, which: Which, name: &str) {
        let _ = a.update(Act::Name(which).into());
        let _ = a.update(Act::Typed(name.into()).into());
    }
    const FIRST: Which = Which {
        tab: Some(1),
        row: Some(0),
    };
    const SECOND: Which = Which {
        tab: None,
        row: Some(1),
    };

    #[test]
    fn a_name_reaches_the_tab_the_list_and_the_search() {
        let mut a = app();
        assert_eq!(a.current().id, 1);
        typed(&mut a, FIRST, "  Kargo \n düzeltmesi ");
        let _ = a.update(Act::Named.into());
        assert_eq!(a.current().title, "Kargo düzeltmesi");
        assert_eq!(a.library.rows[0].title, "Kargo düzeltmesi");
        assert!(a.library.rows[0].query.contains("kargo"));
        assert!(a.naming.is_none());
        // The same for a chat that is not open. A new scan keeps the name.
        typed(&mut a, SECOND, "Rapor");
        let _ = a.update(Act::Named.into());
        assert_eq!(a.notes.name(&key(&a, 1)), Some("Rapor"));
        assert_eq!(a.current().title, "Kargo düzeltmesi");
    }

    #[test]
    fn an_open_menu_stays_with_its_chat_when_the_list_is_read_again() {
        let mut a = app();
        let open = |a: &mut App| {
            let menu = Popup::Row(SECOND.tab, SECOND.row, 60);
            let _ = a.update(Msg::Popup(Some(menu)));
        };
        open(&mut a);
        // A terminal has begun a chat, and it comes first.
        let mut library = Library::clone(&a.library);
        let mut new = library.rows[0].clone();
        new.key = "yeni".into();
        library.rows.insert(0, new);
        a.renew_library(Arc::new(library.clone()));
        assert_eq!(a.popup, Some(Popup::Row(None, Some(2), 60)));
        // It is gone, and nothing else takes its menu.
        library.rows.pop();
        a.renew_library(Arc::new(library));
        assert_eq!(a.popup, None);
    }

    #[test]
    fn escape_drops_a_half_typed_name_and_going_elsewhere_keeps_it() {
        let mut a = app();
        typed(&mut a, FIRST, "Vazgeçilen");
        let _ = a.update(Msg::Escape);
        assert_eq!(a.current().title, "ilk");
        assert!(a.naming.is_none());
        typed(&mut a, FIRST, "Kalan");
        let _ = a.update(Msg::New(Connection::Claude));
        assert_eq!(a.notes.name(&key(&a, 0)), Some("Kalan"));
        // F2 names the open chat.
        let _ = a.update(Msg::Focus(1));
        let _ = a.update(Act::NameThis.into());
        assert_eq!(a.naming.as_ref().unwrap().text, "Kalan");
    }

    #[test]
    fn a_new_chat_keeps_its_name_until_it_can_be_filed() {
        let mut a = app();
        let _ = a.update(Msg::New(Connection::Claude));
        let id = a.current().id;
        let which = Which {
            tab: Some(id),
            row: None,
        };
        typed(&mut a, which, "Yeni konu");
        let _ = a.update(Act::Named.into());
        assert!(a.current().named);
        assert_eq!(a.notes, notes::Notes::default());
        a.tab().chat.id = Some("c".into());
        let _ = a.update(Msg::Minute);
        let key = notes::key(&a.current().chat).unwrap();
        assert_eq!(a.notes.name(&key), Some("Yeni konu"));
        assert!(!a.current().named);
    }

    #[test]
    fn a_chat_marked_for_later_stands_out_until_it_is_opened() {
        let mut a = app();
        let line = |a: &App| {
            let row = a.rows.iter().find(|r| **r == ArchiveRow::Session(1));
            let c = a.ink();
            a.recent_line(*row.unwrap(), 0., time::now(), c).unwrap()
        };
        let offers = |a: &mut App, which: Which, words: &str| {
            let menu = Popup::Row(which.tab, which.row, 60);
            let _ = a.update(Msg::Popup(Some(menu)));
            let found = Window::new().texts(a).contains(&words.into());
            let _ = a.update(Msg::Escape);
            found
        };
        assert!(!line(&a).fresh && offers(&mut a, SECOND, "Okunmadı yap"));
        assert!(!offers(&mut a, FIRST, "Okunmadı yap"), "it is in view");
        let _ = a.update(Act::Later(SECOND, true).into());
        assert!(line(&a).fresh && line(&a).state.words == "Okunmadı");
        assert!(offers(&mut a, SECOND, "Okundu yap"));
        let _ = a.update(Msg::Open(1));
        assert!(!a.notes.later(&key(&a, 1)));
        // A new answer that was not read is told as read the same way.
        let _ = a.update(Msg::Focus(1));
        let id = a.tabs.last().unwrap().id;
        a.tabs.last_mut().unwrap().fresh = true;
        let which = Which {
            tab: Some(id),
            row: Some(1),
        };
        assert!(offers(&mut a, which, "Okundu yap"));
        let _ = a.update(Act::Later(which, false).into());
        assert!(!a.tabs.last().unwrap().calls());
    }

    #[test]
    fn an_archived_chat_leaves_the_list_and_comes_back() {
        let mut a = app();
        let _ = a.update(Act::PutAway(SECOND).into());
        assert!(a.rows.contains(&ArchiveRow::Shelf(1)));
        assert!(!a.rows.contains(&ArchiveRow::Session(1)));
        assert!(a.toast.is_some(), "it can be undone");
        let _ = a.update(Act::Shelf.into());
        assert!(a.rows.contains(&ArchiveRow::Session(1)));
        let second = key(&a, 1);
        let _ = a.update(Act::BringBack(second).into());
        assert!(!a.rows.contains(&ArchiveRow::Shelf(1)));
        assert!(a.toast.is_none());
        // Putting the open chat away closes it.
        let _ = a.update(Act::PutAway(FIRST).into());
        assert!(a.tabs.iter().all(|t| t.id != 1));
    }
}
