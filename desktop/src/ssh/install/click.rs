//! One press brings the program of a connected computer up to date. What is in view stays:
//! the line below the chats tells how it goes, and the connection begins anew by itself.
use super::{page::Event, *};
use crate::{
    fit::fit,
    kit::{Look, press},
    navigation::{entry, tool},
    theme::Ink,
    view::{El, glyph},
};
use iced::{Alignment::Center, Length::Fill, widget::row};

const UPDATE: &str = "Huddlemux’u güncelle";
/// The button in a message is short, its sentence has the rest.
const SHORT: &str = "Güncelle";

impl App {
    /// Something of this window runs over the connection, or a command there.
    pub(in crate::ssh) fn space_runs(&self, space: &str) -> bool {
        let runs = |t: &Tab| {
            let far = t.ssh.as_ref().filter(|s| s.space == space);
            // Sub-agents and commands that an answer has left running end with it as well.
            let left = |s: &Target| s.beside != own::Beside::Nothing || t.works();
            let asked = t.busy || t.approval.is_some();
            far.is_some_and(|s| asked || s.starting || s.working || left(s))
        };
        // An assistant that is being replaced there tells its end over this connection.
        let works = |l: &Link| l.list.active > 0 || self.versions.runs_at(&l.profile.id());
        self.ssh.links.get(space).is_some_and(works) || self.tabs.iter().any(runs)
    }
    /// The open connections to a computer, by their names.
    fn spaces_of(&self, id: &str) -> Vec<String> {
        let links = self.ssh.links.iter();
        let ours = links.filter(|(_, l)| l.profile.id() == id && !l.pipe.closed());
        ours.map(|(space, _)| space.clone()).collect()
    }
    pub(super) fn renew_there(&mut self, profile: Profile) -> Task<Msg> {
        if self.ssh.install.runs() || !self.ssh.install.stocked() {
            return Task::none();
        }
        let spaces = self.spaces_of(&profile.id());
        if spaces.iter().any(|space| self.space_runs(space)) {
            let words = format!(
                "{} üzerinde bir iş sürüyor. Bitince güncelle.",
                profile.name
            );
            return self.toast(Toast::waiting(words));
        }
        self.install_begin(profile, true)
    }
    /// The new program is there. Connections still talk to the old one.
    pub(super) fn renewed_there(&mut self, profile: &Profile) -> Task<Msg> {
        let (name, ours) = (&profile.name, ours());
        let mut words = format!("{name} üzerinde Huddlemux {ours} kuruldu.");
        let mut waits = false;
        for space in self.spaces_of(&profile.id()) {
            if self.space_runs(&space) {
                waits = true
            } else {
                self.ssh.links[&space].pipe.close()
            }
        }
        if waits {
            words.push_str(" Süren iş bitip yeniden bağlanınca kullanılır.")
        }
        Task::batch([self.toast(Toast::new(words)), self.ssh_pulse()])
    }
    /// The press that renews the program there, if this window has a newer one.
    fn outdated(&self, link: &Link) -> Option<Msg> {
        let updates = self.ssh.install.updates(&link.version, &link.features);
        let renew = || message(Ui::Install(Event::Renew(link.profile.clone())));
        updates.then(renew)
    }
    /// How far the press beside the chats has come.
    fn renewing(&self, link: &Link) -> Option<String> {
        self.ssh.install.beside(&link.profile.id())
    }
    /// Below the chats of a computer.
    pub(in crate::ssh) fn update_entry<'a>(&self, link: &Link, c: Ink) -> Option<El<'a>> {
        if let Some(words) = self.renewing(link) {
            let stop = message(Ui::Install(Event::Stop));
            let line = row![
                glyph("clock", c.muted, 15.),
                fit(words).size(13.).color(c.fg).width(Fill),
                tool("close", "Güncellemeyi durdur", stop, c)
            ];
            return Some(line.spacing(8).padding([0, 9]).align_y(Center).into());
        }
        let renew = self.outdated(link)?;
        Some(entry("install", UPDATE, renew, false, c))
    }
    /// The same among the other actions of a computer.
    pub(crate) fn update_act<'a>(&self, link: Option<&Link>) -> Option<El<'a>> {
        let link = link?;
        if let Some(words) = self.renewing(link) {
            return Some(press(words, Look::Outline, None));
        }
        Some(press(UPDATE, Look::Outline, Some(self.outdated(link)?)))
    }
    /// The button for a message that says that the program over there is too old. There is
    /// none when this window has no newer one for the computer of the chat in view.
    pub(crate) fn renews_for(&self, words: &str) -> Option<(&'static str, Msg)> {
        let words = words.to_lowercase();
        if !words.contains("huddlemux") || !words.contains(&SHORT.to_lowercase()) {
            return None;
        }
        let far = self.current().ssh.as_ref()?;
        let link = self.ssh.links.get(&far.space)?;
        let free = !self.ssh.install.runs() && !link.pipe.closed();
        let renew = free.then(|| self.outdated(link))??;
        Some((SHORT, renew))
    }
}
