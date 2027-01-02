//! Takes a copy away whose work is in commits. Git looks for what would be lost, and its
//! branch stays.
use super::Act;
use crate::{
    app::{App, Msg, Tab, blocking},
    toast::Toast,
    work::{Action, Approval, ResultView},
    worker::Handle,
};
use huddlemux_core::git::copy::Removal;
use iced::Task;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) const BUSY: &str =
    "Bu kopyada bir sohbet ya da başlattığı bir ajan çalışıyor. Bitmesini bekle veya onu durdur.";
/// So long the programs that stand in the folder get for leaving it.
const LEAVING: Duration = Duration::from_secs(5);

/// Compare the names reported by Git and the host without touching the
/// filesystem. A remote checkout might already be gone. Its host can also
/// use a different path syntax than the computer displaying the chat.
pub(crate) fn within(folder: &Path, top: &Path) -> bool {
    let (Some(dir), Some(root)) = (folder.to_str(), top.to_str()) else {
        return folder.starts_with(top);
    };
    let windows = |s: &str| {
        s.starts_with(r"\\")
            || s.starts_with("//")
            || matches!(s.as_bytes(),[d,b':',b'/' | b'\\',..] if d.is_ascii_alphabetic())
    };
    if windows(root) && windows(dir) {
        return under(&standard(dir), &standard(root));
    }
    if root.starts_with('/') {
        return under(dir, root);
    }
    folder.starts_with(top)
}
fn standard(path: &str) -> String {
    let name = huddlemux_core::editors::plain(path).replace('\\', "/");
    // There the same folder can be written in small and in capital letters.
    name.to_lowercase()
}
fn under(path: &str, root: &str) -> bool {
    path.strip_prefix(root.trim_end_matches('/'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl App {
    pub(super) fn chats_in<'a>(&'a self, top: &'a Path) -> impl Iterator<Item = &'a Tab> {
        let here = self.tabs.iter().filter(|t| t.ssh.is_none());
        here.filter(move |t| within(&t.chat.cwd, top))
    }
    /// The folder of this copy cannot go now: a chat of it works, or something works in it that
    /// a command of any chat has started.
    pub(crate) fn copy_at_work(&self, top: &Path) -> bool {
        let here = self.tabs.iter().filter(|t| t.ssh.is_none());
        let mut apart = here.flat_map(Tab::places_apart);
        self.chats_in(top).any(|t| t.works() || t.makes()) || apart.any(|at| within(at, top))
    }
    pub(super) fn clear_copy(&mut self, dir: PathBuf) -> Task<Msg> {
        self.close_popup();
        let id = self.current().id;
        blocking(
            move || Removal::prepare(&dir),
            move |removal| Act::Ready(id, Box::new(removal)).into(),
        )
    }
    pub(super) fn copy_ready(&mut self, id: u64, removal: Result<Removal, String>) -> Task<Msg> {
        let removal = match removal {
            Ok(removal) => removal,
            Err(why) => return self.toast(Toast::error(why)),
        };
        if self.copy_at_work(removal.path()) {
            return self.toast(Toast::error(BUSY));
        }
        let t = self.current();
        // The question belongs to where it was asked for.
        if t.id != id || t.waiting() || t.ssh.is_some() {
            return Task::none();
        }
        let ask = Approval {
            title: "Kopyayı kaldır".into(),
            detail: removal.detail(),
            action: Action::Clear(removal),
        };
        self.update(Msg::Worked(
            id,
            crate::git::Of::Chat,
            Ok(Box::new(ResultView::Confirm(ask))),
        ))
    }
    /// The user said yes.
    pub(crate) fn clear_now(&mut self, removal: Removal) -> Task<Msg> {
        let top = removal.path().to_owned();
        if self.copy_at_work(&top) {
            return self.toast(Toast::error(BUSY));
        }
        // On Windows a folder stays as long as a program works in it.
        let here = |t: &&mut Tab| t.ssh.is_none() && within(&t.chat.cwd, &top);
        let idle = self.tabs.iter_mut().filter(here);
        let idle: Vec<_> = idle.filter_map(|t| t.worker.take()).collect();
        let ends: Vec<_> = idle.into_iter().map(Handle::close).collect();
        let shared = self.work.clone();
        let place = top.clone();
        let work = move || {
            let until = Instant::now() + LEAVING;
            for end in ends {
                let _ = end.recv_timeout(until.saturating_duration_since(Instant::now()));
            }
            // Not held while Git works: other tasks go on meanwhile.
            shared
                .lock()
                .map_err(|_| "Görevler kilitli.")?
                .clears(&place)?;
            removal.apply()
        };
        blocking(work, move |r| Act::Cleared(top.clone(), r).into())
    }
    pub(super) fn copy_cleared(
        &mut self,
        top: PathBuf,
        result: Result<String, String>,
    ) -> Task<Msg> {
        self.apart.all.going = None;
        let words = match result {
            Ok(words) => words,
            Err(why) => return self.toast(Toast::error(why)),
        };
        self.apart.all.rows.retain(|row| row.dir != top);
        self.repos.retain(|dir, _| !within(dir, &top));
        self.branches.retain(|dir, _| !within(dir, &top));
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            if t.ssh.is_some() || !within(&t.chat.cwd, &top) {
                continue;
            }
            let dir = t.chat.cwd.clone();
            if t.welcome() {
                // It has nothing there yet, so it goes back to the project.
                let home = self.home_of(&dir).to_owned();
                self.settle_in(i, home)
            }
            self.apart.gone.insert(dir);
        }
        self.apart.cleared.insert(top);
        self.arrange();
        self.toast(Toast::new(words))
    }
    /// This folder was a copy that is no longer there.
    pub(crate) fn copy_gone(&self, dir: &Path) -> bool {
        self.is_copy(dir) && self.apart.gone.contains(dir)
    }
}
