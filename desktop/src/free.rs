//! A chat without a project. Every assistant works in some folder, so these chats share
//! an empty one of Ortak's own. It goes by its name in the list, like a project.
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    palette::{Entry, Item, MOST, Sign},
    sidebar::order::{above, folder_name},
    toast::Toast,
};
use huddlemux_core::system;
use iced::Task;
use std::path::{Path, PathBuf};

/// The name of the folder, and so of the "project".
pub(crate) const NAME: &str = "Projesiz";
/// What begins such a chat.
pub(crate) const TITLE: &str = "Projesiz sohbet";
/// Why its folder has no Git page.
pub(crate) const NO_GIT: &str = "Projesiz sohbette Git yok";
/// What takes it to a project.
pub(crate) const CARRY: &str = "Projeye taşı…";
pub(crate) const NOTE: &str = "Klasör seçmeden sor";

pub(crate) fn dir() -> Option<PathBuf> {
    system::own().ok().map(|own| own.join(NAME))
}
pub(crate) fn is(place: &Path) -> bool {
    place.ends_with(NAME) && dir().is_some_and(|dir| dir == place)
}
#[derive(Clone, Debug)]
pub enum Act {
    /// A chat without a project.
    Begin,
    /// Picks the folder in which such a chat goes on.
    Choose,
    Carry(Option<PathBuf>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Free(act)
    }
}
impl Tab {
    /// It belongs to no project.
    pub(crate) fn free(&self) -> bool {
        self.ssh.is_none() && is(&self.chat.cwd)
    }
}
impl App {
    pub(crate) fn free_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Begin => self.go_free(),
            Act::Choose => Task::perform(
                async {
                    let ask = rfd::AsyncFileDialog::new()
                        .set_title(crate::lang::say("Sohbetin taşınacağı proje"));
                    ask.pick_folder().await.map(|h| h.path().to_owned())
                },
                |dir| Act::Carry(dir).into(),
            ),
            Act::Carry(Some(dir)) if self.current().free() => {
                self.hand_on(self.current().chat.connection, Some(dir))
            }
            Act::Carry(_) => focus(),
        }
    }
    /// The projects a chat without one can go on in.
    pub(crate) fn carry_entries(&self) -> Vec<Entry> {
        let known = self.known_projects().into_iter();
        let known = known.filter(|(dir, ..)| dir.is_absolute() && !is(dir));
        let place = |(dir, ..): (&Path, usize, i64)| {
            let go = Act::Carry(Some(dir.to_owned())).into();
            let up = above(dir);
            let item = Item {
                id: format!("carry:{}", dir.display()),
                note: up.clone(),
                ..Item::say(Sign::Icon("folder"), folder_name(dir), go)
            };
            Entry::new(item).also(&up, 0.2)
        };
        let mut all: Vec<_> = known.map(place).collect();
        let other = Item::say(
            Sign::Icon("folder-plus"),
            "Başka bir klasör…",
            Act::Choose.into(),
        );
        all.insert(all.len().min(MOST - 1), Entry::new(other));
        all
    }
    /// Makes the folder when it is not there yet, and begins a chat in it.
    fn go_free(&mut self) -> Task<Msg> {
        self.projects = false;
        let make = || {
            let dir = system::own().map(|own| own.join(NAME))?;
            system::private(&dir).map_err(|e| format!("Projesiz sohbet açılamadı. {e}"))?;
            Ok(dir)
        };
        blocking(make, |made: Result<PathBuf, String>| match made {
            Ok(dir) => Msg::Project(Some(dir)),
            Err(e) => Msg::Say(Toast::error(e)),
        })
    }
}
