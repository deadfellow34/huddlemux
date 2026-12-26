//! A chat without a project. Every assistant works in some folder, so these chats share
//! an empty one of Huddlemux's own. It goes by its name in the list, like a project.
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
    static LEGACY: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    if !place.ends_with(NAME) {
        return false;
    }
    let Some(current) = dir() else {
        return false;
    };
    current == place
        || (place.parent().is_some_and(|p| p.ends_with(".ortak"))
            && LEGACY.get_or_init(|| migrated_dir(&current)).as_deref() == Some(place))
}

/// Old transcripts store an absolute path. Only accept the legacy spelling when both
/// homes actually name the same directory. Resolve the link once, outside the hot path.
fn migrated_dir(current: &Path) -> Option<PathBuf> {
    let home = current.parent()?;
    if !home.ends_with(".huddlemux") {
        return None;
    }
    let old = home.with_file_name(".ortak");
    (old.canonicalize().ok()? == home.canonicalize().ok()?).then(|| old.join(NAME))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projectless_chats_only_follow_an_existing_home_alias() {
        let base = std::env::temp_dir().join(format!("huddlemux-free-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let home = base.join(".huddlemux");
        let current = home.join(NAME);
        let old = base.join(".ortak");
        assert_eq!(migrated_dir(&current), None);
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&old).unwrap();
        assert_eq!(migrated_dir(&current), None);
        #[cfg(unix)]
        {
            std::fs::remove_dir(&old).unwrap();
            std::os::unix::fs::symlink(&home, &old).unwrap();
            assert_eq!(migrated_dir(&current), Some(old.join(NAME)));
            assert_eq!(migrated_dir(&base.join("custom").join(NAME)), None);
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}
