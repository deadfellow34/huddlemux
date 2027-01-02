//! Looks for a newer version while Huddlemux stays open. It only says so: nothing is
//! loaded and nothing that runs is touched.
use super::{News, latest::Version, renew};
use crate::{
    app::{App, Msg},
    toast::Toast,
};
use huddlemux_core::time;
use iced::Task;

/// Seconds between two looks.
const EVERY: i64 = 2 * 60 * 60;

impl App {
    /// Asked every minute. The clock of the system counts the time a computer has slept.
    pub(crate) fn update_look(&mut self) -> Task<Msg> {
        let now = time::now();
        let fresh = self
            .about
            .tried
            .is_some_and(|at| (0..EVERY).contains(&(now - at)));
        // Pictures must not depend on what GitHub says today.
        if cfg!(feature = "visual-test")
            || !self.prefs.auto_update
            || fresh
            || self.about.renewal.under_way()
        {
            return Task::none();
        }
        self.news(News::AskSilent)
    }
    /// The answer to a look that nobody asked for.
    pub(super) fn heard(&mut self, told: Result<Version, String>) -> Task<Msg> {
        self.about.asking = false;
        self.about.tried = Some(time::now());
        // A download keeps the version it was begun for.
        if self.about.renewal.under_way() {
            return Task::none();
        }
        let version = match told {
            Ok(version) => version,
            Err(_) => return Task::none(),
        };
        self.about.checked = self.about.tried;
        self.about.latest = Some(Ok(version));
        if !version.newer() || !self.prefs.auto_update || self.about.announced == Some(version) {
            return Task::none();
        }
        self.about.announced = Some(version);
        let name = match self.about.renewal.here() {
            true => "İndir ve kur",
            false => "İndir",
        };
        let v = version;
        let toast = Toast::new(format!("Huddlemux {v} hazır."));
        self.withdraw_standing();
        self.toast(toast.action(name, renew::Act::Load.into()).stays())
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
