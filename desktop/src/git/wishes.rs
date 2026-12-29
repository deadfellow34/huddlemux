//! What the palette can ask of the Git page, and why it cannot now.
use super::{Repo, repo::Part, split::HALF};
use crate::app::App;

pub(crate) use super::{
    amend::TITLE as AMEND,
    away::{PUT, RETURN},
    request::{Ask, OPEN as REQUEST, STATE},
    throw::{BACK, CHOSEN as THROW},
};
pub const ALL: [&str; 7] = [AMEND, THROW, BACK, PUT, RETURN, REQUEST, STATE];

impl App {
    /// None when it can be done, or when nobody has looked at the folder yet.
    /// Then the page tells.
    pub(crate) fn wish_fails(&self, wish: &str) -> Option<&'static str> {
        let t = self.current();
        // Looking at a pull request needs no permission to write.
        let looks = matches!(wish, REQUEST | STATE) && self.far_able();
        if t.ssh.is_some() && !looks && self.far_locked().is_some() {
            return Some(match (self.reached(), self.far_able()) {
                (false, _) => "Önce bağlan",
                (_, true) => "Önce mesaj kutusunun üstünden yazmayı aç",
                _ => "Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle",
            });
        }
        if t.ssh.is_none() && t.chat.cwd.as_os_str().is_empty() {
            return Some("Önce klasör aç");
        }
        let repo = self.shown_repo();
        let known = repo.filter(|r| r.status.is_some());
        let clean = known.is_some_and(|r| r.changes().is_empty());
        match wish {
            AMEND => known.and_then(Repo::mends_not),
            REQUEST | STATE => known.and_then(Repo::no_request),
            BACK if repo.is_none_or(|r| r.returns_next().is_none()) => Some("Atılan bir şey yok"),
            RETURN if known.is_some_and(|r| r.aside.is_none()) => Some("Kenarda bir şey yok"),
            THROW | PUT if clean => Some("Değişiklik yok"),
            THROW | PUT if known.is_some_and(Repo::halted) => Some("Önce yarım kalan işlemi bitir"),
            THROW if known.is_some_and(|r| r.part() == Part::None) => Some("Seçili dosya yok"),
            THROW if known.is_some_and(|r| !r.splits.is_empty()) => Some(HALF),
            _ => None,
        }
    }
}
