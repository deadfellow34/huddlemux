//! Another file for a picture that stands in the message box already.
use super::{Act, Shot, next, read_files};
use crate::app::{App, Msg, blocking};
use huddlemux_core::picture::{self, Picture};
use iced::Task;
use std::path::PathBuf;

/// The same pictures for another message box. Each gets a key of its own, for a drawing
/// belongs to one box only.
pub(crate) fn again(shots: &[Shot]) -> Vec<Shot> {
    let own = |shot: &Shot| Shot {
        key: next(),
        ..shot.clone()
    };
    shots.iter().map(own).collect()
}
impl App {
    /// Another file takes the place of a picture in the message box. It is made beside the
    /// window, and Enter waits for it as for every other file.
    pub(crate) fn swap_picture(
        &mut self,
        key: u64,
        make: impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    ) -> Task<Msg> {
        let read = next();
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.pictures.iter().any(|shot| shot.key == key))
        else {
            return Task::none();
        };
        t.opening.cancel_send();
        t.opening.batches.push(read);
        self.extra.drawings.begins(key, read);
        let (tab, remote) = (t.id, t.ssh.is_some());
        let open = move || {
            let path = make()?;
            let mut found = read_files(vec![(read, path)], remote);
            found.pop().map_or(Err(String::new()), |(_, file)| file)
        };
        blocking(open, move |file| Act::Swapped(tab, read, key, file).into())
    }
    pub(super) fn swapped(
        &mut self,
        tab: u64,
        read: u64,
        key: u64,
        file: Result<Picture, String>,
    ) -> Task<Msg> {
        let tab = self.waiting_for(read).unwrap_or(tab);
        let front = self.takes_enter(tab);
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return Task::none();
        };
        t.opening.batches.retain(|own| *own != read);
        let mut looks = Vec::new();
        // It may have been taken out of the message meanwhile.
        if let Some(at) = t.pictures.iter().position(|shot| shot.key == key) {
            let mut all: Vec<_> = t.pictures.iter().map(|s| s.file.clone()).collect();
            let new = file.and_then(|file| {
                all[at] = file.clone();
                picture::fit(&all).map(|()| Shot::new(key, file))
            });
            // A quick second drawing can be ready before the first one.
            let newest = self.extra.drawings.ends(key, read, new.is_ok());
            match new {
                _ if !newest => {}
                Ok(shot) => {
                    looks.push(shot.look());
                    t.pictures[at] = shot
                }
                Err(why) => {
                    log::warn!("sketch: {why}");
                    t.error = "Çizim kaydedilemedi. Görsel eski halinde duruyor.".into();
                    t.opening.send = None
                }
            }
        }
        self.sends_after(tab, front, looks)
    }
    /// The chat whose message waits for this read.
    pub(super) fn waiting_for(&self, read: u64) -> Option<u64> {
        let waits = |t: &&crate::app::Tab| t.opening.batches.contains(&read);
        self.tabs.iter().find(waits).map(|t| t.id)
    }
    /// A delayed Enter must never select a menu item or answer another dialog.
    pub(super) fn takes_enter(&self, tab: u64) -> bool {
        self.current().id == tab
            && self.takes_files()
            && self.menu.is_none()
            && self.popup.is_none()
            && !self.projects
    }
    /// An Enter that waited for the files goes on once all of them are there.
    pub(super) fn sends_after(
        &mut self,
        tab: u64,
        front: bool,
        mut looks: Vec<Task<Msg>>,
    ) -> Task<Msg> {
        if self.pasting.as_ref().is_some_and(|p| p.serves(tab)) {
            return Task::batch(looks);
        }
        self.expire_paste();
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return Task::batch(looks);
        };
        if t.opening.batches.is_empty()
            && let Some(send) = t.opening.send.take()
        {
            if front && send.turn == t.turn && send.text == t.draft.text() {
                looks.push(self.apply(send.msg));
            } else {
                t.error = "Mesajın gönderilmedi. Yazdıkların duruyor.".into();
            }
        }
        Task::batch(looks)
    }
}
