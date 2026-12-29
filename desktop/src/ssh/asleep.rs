//! A saved computer that does not answer. Mostly it sleeps, or this one has no network yet, and
//! both pass: so nothing is set up anew. It is tried again by itself, more and more slowly, for
//! as long as the user looks at the page.
use super::*;
use crate::{
    kit::{Look, press, tip},
    theme::{Ink, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{column, container, row, tooltip},
};
use std::time::Duration;

pub(super) struct Asleep {
    profile: Profile,
    /// Straight to the project of the last time.
    direct: bool,
    tries: u32,
    due: Instant,
}
/// The pause after so many tries without an answer.
fn pause(tries: u32) -> Duration {
    Duration::from_secs(match tries {
        0 | 1 => 5,
        2 => 10,
        3 => 20,
        4 => 40,
        5 => 60,
        _ => 120,
    })
}
impl State {
    /// Whether that is all there is to say about this failure. What the user types into the
    /// form may be wrong, so there it stays a mistake of the form.
    pub(super) fn sleeps(&mut self, why: &str) -> bool {
        let known = self.edit.is_none() && self.saved(&self.form.id()).is_some();
        if !known || !transport::passes(why) {
            self.asleep = None;
            return false;
        }
        let id = self.form.id();
        let before = self.asleep.take().filter(|a| a.profile.id() == id);
        let tries = before.map_or(0, |a| a.tries) + 1;
        self.asleep = Some(Asleep {
            profile: self.form.clone(),
            direct: self.direct,
            tries,
            due: Instant::now() + pause(tries),
        });
        self.guide = false;
        self.step = Step::Device;
        self.error.clear();
        self.access = Access::Connect;
        true
    }
}
impl App {
    /// The page of the computers is about this one computer now.
    pub(crate) fn sleeping(&self) -> bool {
        self.ssh.asleep.is_some() && self.ssh.access == Access::Connect
    }
    fn sleeper_in_view(&self) -> bool {
        self.sleeping() && (self.arriving() || self.page == Page::Remote)
    }
    /// The next try, when it is time and nobody has gone on to something else.
    pub(super) fn wake_again(&mut self) -> Task<Msg> {
        let due = |a: &Asleep| a.due <= Instant::now();
        if self.ssh.busy() || !self.sleeper_in_view() || !self.ssh.asleep.as_ref().is_some_and(due)
        {
            return Task::none();
        }
        self.wake_now()
    }
    /// The page stays as it is while it is tried.
    pub(super) fn wake_now(&mut self) -> Task<Msg> {
        let Some(asleep) = &self.ssh.asleep else {
            return Task::none();
        };
        let (profile, direct) = (asleep.profile.clone(), asleep.direct);
        // Its address or name may have been changed in another window.
        let profile = self.ssh.saved(&profile.id()).cloned().unwrap_or(profile);
        self.ssh_dial(Some(profile), direct)
    }
    /// The page has to count the seconds, and to try again.
    pub(super) fn waits_for_sleeper(&self) -> bool {
        self.sleeper_in_view()
    }
    pub(super) fn asleep_page(&self, c: Ink) -> El<'_> {
        let Some(asleep) = &self.ssh.asleep else {
            return small("", c.muted);
        };
        let there = &asleep.profile;
        let title = crate::fit::fit(format!("{} yanıt vermiyor", there.name))
            .size(20.)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let title = tip(title, there.hint(), tooltip::Position::Bottom);
        let left = asleep.due.saturating_duration_since(Instant::now());
        let words = match self.ssh.testing {
            true => "Yeniden deneniyor…".to_owned(),
            false => format!("{} sn sonra yeniden denenecek", left.as_secs() + 1),
        };
        let again = (!self.ssh.testing).then(|| message(Ui::Again));
        let acts = row![
            press("Yeniden dene", Look::Primary, again),
            press(
                "Adresi düzenle",
                Look::Outline,
                Some(message(Ui::Edit(there.clone())))
            )
        ];
        let page = column![
            glyph("server", c.muted, 34.),
            title,
            small(
                "Kapalı, uykuda ya da başka bir ağda olabilir. Uyanınca kendiliğinden bağlanır.",
                c.muted
            ),
            small(words, c.fg),
            container(acts.spacing(8)).padding(Padding::ZERO.top(10))
        ];
        container(page.spacing(10).align_x(Center))
            .center(Fill)
            .padding(24)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;

    fn fails(a: &mut App, why: &str) {
        let turn = a.ssh.generation;
        let _ = a.ssh_event(Ui::Tested(turn, Err(why.into())));
    }
    /// A window that tries to reach the first saved computer.
    fn dials() -> App {
        let mut a = App::new().0;
        a.ssh_saved();
        a.ssh.here = Some(a.ssh.profiles[0].id());
        let ofis = a.ssh.profiles[0].clone();
        let _ = a.ssh_event(Ui::Test(Some(ofis)));
        assert!(a.ssh.testing);
        a
    }
    fn sees(a: &App, words: &str) -> bool {
        Window::new().texts(a).iter().any(|t| t.contains(words))
    }

    #[test]
    fn a_sleeping_computer_is_no_reason_to_set_it_up_again() {
        let mut a = dials();
        fails(&mut a, transport::asleep());
        assert!(!a.ssh.guide && a.ssh.access == Access::Connect);
        assert!(sees(&a, "Ofis yanıt vermiyor") && sees(&a, "Adresi düzenle"));
        // It is tried again when it is time, not before.
        let _ = a.wake_again();
        assert!(!a.ssh.testing);
        a.ssh.asleep.as_mut().unwrap().due = Instant::now();
        let _ = a.wake_again();
        assert!(a.ssh.testing && a.ssh.direct && sees(&a, "Yeniden deneniyor"));
        fails(&mut a, transport::asleep());
        assert_eq!(a.ssh.asleep.as_ref().unwrap().tries, 2);
        // Whoever looks at something else is left alone.
        a.ssh.asleep.as_mut().unwrap().due = Instant::now();
        a.page = Page::Chat;
        let _ = a.wake_again();
        assert!(!a.ssh.testing);
        a.page = Page::Remote;
        Window::new().click(&mut a, "Yeniden dene");
        assert!(a.ssh.testing);
    }
    #[test]
    fn a_wrong_key_or_another_identity_still_leads_to_the_step_that_helps() {
        for (trouble, step) in [
            (Trouble::Changed, Step::Verify),
            (Trouble::Unknown, Step::Verify),
            (Trouble::Refused, Step::Key),
        ] {
            let mut a = dials();
            fails(&mut a, transport::asleep());
            let _ = a.wake_now();
            fails(&mut a, trouble.words());
            assert!(a.ssh.asleep.is_none() && a.ssh.guide);
            assert!(a.ssh.access == Access::Ssh && a.ssh.step == step);
        }
    }
    #[test]
    fn in_the_form_it_stays_a_mistake_of_the_form() {
        let mut a = dials();
        let ofis = a.ssh.profiles[0].clone();
        let _ = a.ssh_event(Ui::Edit(ofis));
        let _ = a.ssh_event(Ui::Test(None));
        assert!(a.ssh.testing);
        fails(&mut a, transport::asleep());
        assert!(a.ssh.asleep.is_none() && a.ssh.access == Access::Ssh);
        assert!(!a.ssh.error.is_empty());
    }
    #[test]
    fn the_pauses_get_longer_and_then_stay() {
        let all: Vec<_> = (1..9).map(|n| pause(n).as_secs()).collect();
        assert_eq!(all, [5, 10, 20, 40, 60, 120, 120, 120]);
    }
}
