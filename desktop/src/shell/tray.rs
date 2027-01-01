//! The icon beside the clock. The window can go there instead of closing, so that what
//! runs goes on, and it comes back from there.
use super::{Event, HERE, Order, startup};
use crate::{
    alert::raise,
    app::{App, Msg, blocking},
    arrive::Errand,
    kit::{group, setting, switch},
    lang::say,
    preferences::Set,
    stand::Stand,
    theme::Ink,
    toast::Toast,
    view::{El, cut, small},
};
use iced::{Task, widget::column, window};

/// Where the window went, for somebody who sees that for the first time.
const WHERE: (&str, &str) = (
    "Huddlemux çalışmaya devam ediyor",
    "Açmak için saatin yanındaki simgesine tıkla. Simge görünmüyorsa oradaki ^ işaretinin altındadır.",
);
const NO_ICON: &str = "Windows saatin yanına simge eklemedi, bu yüzden pencere açık kaldı.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icon {
    /// What stands there when the pointer rests on it.
    pub hint: String,
    /// It has a mark: a chat waits for the user.
    pub waits: bool,
}
/// Why the window leaves. It does when Windows has the icon.
#[derive(Clone, Copy)]
enum Leaves {
    /// Without an icon it is closed, as if nobody had asked for one.
    Cross,
    Asked,
}
pub(crate) struct Tray {
    /// The window is out of sight.
    away: bool,
    /// Keep counting even when a request to hide the window is cancelled.
    request: u64,
    leaves: Option<Leaves>,
    /// What the thread knows.
    icon: Option<Icon>,
    /// The window was never shown yet. Then: whether it fills the screen.
    unseen: Option<bool>,
    /// Windows starts Ortak with the session, as far as that is known.
    starts: Result<bool, String>,
}
impl Default for Tray {
    fn default() -> Self {
        Self {
            away: false,
            request: 0,
            leaves: None,
            icon: None,
            unseen: None,
            starts: Ok(false),
        }
    }
}

impl App {
    pub(crate) fn away(&self) -> bool {
        self.shell.tray.away
    }
    /// The window was never in view, so its size is not one that the user gave it.
    pub(crate) fn unseen(&self) -> bool {
        self.shell.tray.unseen.is_some()
    }
    /// The first look at the window. Windows started it with the session, and then it
    /// may stay out of sight.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub(crate) fn first_look(&mut self, fills: bool) -> Task<Msg> {
        if self.place.quiet() && self.prefs.outside.stays {
            self.vanish();
            self.shell.tray.unseen = Some(fills);
            return Task::none();
        }
        #[cfg(windows)]
        return self.veiled(fills);
        #[cfg(not(windows))]
        Task::none()
    }
    /// The cross puts the window away instead of closing it. `busy`: something would stop.
    pub(crate) fn stays(&self, busy: bool) -> bool {
        let tray = &self.shell.tray;
        let first = self.place.first();
        self.prefs.outside.stays
            && self.shell.line.is_some()
            && !tray.away
            && tray.leaves.is_none()
            && (first || busy)
    }
    pub(crate) fn cross_stays(&mut self) -> Task<Msg> {
        self.leave_for_tray(Leaves::Cross)
    }
    /// The user wants the window away, whatever the cross does.
    pub(crate) fn put_away(&mut self) -> Task<Msg> {
        self.leave_for_tray(Leaves::Asked)
    }
    /// First the icon: a window without one could not be found again.
    fn leave_for_tray(&mut self, why: Leaves) -> Task<Msg> {
        // Nobody would see the question any more, and its answer could end Ortak.
        let stay = self.answered(false);
        if self.shell.line.is_none() {
            return Task::batch([stay, self.toast(Toast::error(NO_ICON))]);
        }
        let icon = self.icon();
        let tray = &mut self.shell.tray;
        let request = tray.request.wrapping_add(1);
        tray.request = request;
        tray.leaves = Some(why);
        tray.icon = Some(icon.clone());
        self.shell.order(Order::Icon {
            icon: Some(icon),
            reply: Some(request),
        });
        stay
    }
    /// Windows has taken the icon, or not.
    fn icon_told(&mut self, there: bool) -> Task<Msg> {
        let Some(why) = self.shell.tray.leaves.take() else {
            return Task::none();
        };
        match (there, why) {
            (true, _) => self.go_away(),
            (false, Leaves::Cross) => self.update(Msg::Quit),
            (false, Leaves::Asked) => self.toast(Toast::error(NO_ICON)),
        }
    }
    fn vanish(&mut self) {
        self.shell.tray.away = true;
        self.focused = false;
        self.place.set_away(true)
    }
    fn go_away(&mut self) -> Task<Msg> {
        self.vanish();
        let hide = window::oldest().and_then(|id| window::set_mode(id, window::Mode::Hidden));
        if self.prefs.outside.told {
            return hide;
        }
        self.prefs.outside.told = true;
        self.shell
            .order(Order::Say(say(WHERE.0).into(), say(WHERE.1).into()));
        Task::batch([hide, self.save()])
    }
    /// The window comes to the front, from wherever it is.
    pub(crate) fn come_forward(&mut self) -> Task<Msg> {
        if self.is_mini() {
            let large = self.mini_ends();
            return large.chain(self.come_forward());
        }
        let tray = &mut self.shell.tray;
        tray.leaves = None;
        if !std::mem::take(&mut tray.away) {
            return raise();
        }
        let unseen = tray.unseen.take();
        self.place.set_away(false);
        self.shell.order(Order::Shown);
        #[cfg(windows)]
        if let Some(fills) = unseen {
            return self.veiled_late(fills).chain(raise());
        }
        let _ = unseen;
        let show = window::oldest().and_then(|id| window::set_mode(id, window::Mode::Windowed));
        show.chain(raise())
    }
    pub(super) fn tray_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            // Nobody could find the window any more.
            Event::Lost if self.away() => self.come_forward(),
            Event::Icon(request, there) if request == self.shell.tray.request => {
                self.icon_told(there)
            }
            Event::Open => self.come_forward(),
            Event::New => self.called(Errand::New),
            Event::Quit => self.update(Msg::Quit),
            Event::Leave => self.setup_asks(),
            Event::Away => self.put_away(),
            Event::Start(on) => blocking(move || startup::set(on), |r| Event::Starts(r).into()),
            Event::Starts(now) => {
                self.shell.tray.starts = now;
                Task::none()
            }
            _ => Task::none(),
        }
    }
    /// Looks whether Windows starts Ortak. The user can change that elsewhere too.
    pub(crate) fn look_at_start(&self) -> Task<Msg> {
        match self.shell.line.is_some() && self.shell.tray.starts.is_ok() {
            true => blocking(startup::on, |on| Event::Starts(Ok(on)).into()),
            false => Task::none(),
        }
    }
    /// The icon that belongs there now.
    pub(super) fn tell_tray(&mut self) {
        // A newer close question supersedes a pending trip to the tray.
        // A late failure must never act as a second Quit and answer it.
        if self.asks_stop() {
            self.shell.tray.leaves = None;
        }
        let tray = &self.shell.tray;
        let always = self.prefs.outside.stays && self.place.first();
        let there = tray.away || tray.leaves.is_some() || always;
        let icon = there.then(|| self.icon());
        if icon != self.shell.tray.icon {
            self.shell.tray.icon = icon.clone();
            self.shell.order(Order::Icon { icon, reply: None })
        }
    }
    fn icon(&self) -> Icon {
        let said = self.in_window();
        let count = |stand| said.iter().filter(|said| said.row.stand == stand).count();
        let waits = count(Stand::Waits);
        let (runs, failed, ready) = (
            count(Stand::Runs),
            count(Stand::Failed),
            count(Stand::Ready),
        );
        let words = [
            (waits, "sohbet seni bekliyor"),
            (runs, "sohbet çalışıyor"),
            (failed, "yanıt tamamlanamadı"),
            (ready, "yanıt hazır"),
        ];
        let words = words.iter().filter(|(n, _)| *n > 0);
        let words: Vec<_> = words.map(|(n, words)| format!("{n} {words}")).collect();
        let name = match self.there().filter(|_| self.is_far()) {
            Some(profile) => format!("Huddlemux · {}", cut(&profile.name, 32)),
            None => "Huddlemux".into(),
        };
        let words = say(&words.join(", ")).into_owned();
        Icon {
            hint: match words.is_empty() {
                true => name,
                false => format!("{name}\n{words}"),
            },
            waits: waits > 0,
        }
    }
    pub(crate) fn tray_settings(&self, c: Ink) -> Option<El<'_>> {
        if !HERE {
            return None;
        }
        let now = self.prefs.outside.chosen();
        let on = now.stays;
        let flip = Set::Outside(super::Outside { stays: !on, ..now });
        let stays = setting(
            "Pencere kapanınca tepside çalışmaya devam et",
            "Çalışan sohbetler durmaz. Huddlemux’u saatin yanındaki simgesinden açar, oradan çıkarsın.",
            switch(on, flip.into(), c),
            c,
        );
        let starts = matches!(self.shell.tray.starts, Ok(true));
        let hint = match on {
            true => "Oturum açılınca Huddlemux pencere açmadan tepside bekler.",
            false => "Oturum açılınca Huddlemux penceresi açılır.",
        };
        let flip = switch(starts, Event::Start(!starts).into(), c);
        let trouble = self.shell.tray.starts.as_ref().err();
        let trouble = trouble.map(|why| small(why.as_str(), c.gold));
        let start = column![setting("Windows ile başla", hint, flip, c), trouble].spacing(10);
        let rows = [Some(stays), Some(start.into()), self.key_setting(c)];
        Some(group("Arka plan", rows, c))
    }
}

#[cfg(test)]
mod tests;
