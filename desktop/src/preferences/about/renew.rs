//! "İndir ve kur": brings the setup of the newer version, checks it and hands over to it.
//! Nothing is loaded without a click, and nothing that runs is stopped without a question.
use super::{
    About, News,
    latest::Version,
    load,
    setup::{self, Setup},
};
use crate::{
    app::{App, Msg, Page, SettingsTab},
    details::gauge,
    kit::{Look, notice, press},
    theme::Ink,
    toast::Toast,
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    futures::channel::mpsc,
    widget::{column, row},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

const MB: u64 = 1024 * 1024;

#[derive(Default)]
enum Step {
    #[default]
    Rests,
    Loads {
        got: u64,
        of: u64,
        stop: Arc<AtomicBool>,
    },
    Ready(Setup),
    Failed(String),
}
#[derive(Default)]
pub(super) struct Renewal {
    step: Step,
    /// News of a download that was stopped count no more.
    run: u64,
    /// The user wants the setup to start, and Huddlemux may still have to ask something.
    wanted: bool,
    /// Tests and pictures show what only Windows has.
    #[cfg(any(test, feature = "visual-test"))]
    pub(super) sample: bool,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Brings the newest version that is known, and installs it.
    Load,
    Got(u64, u64, u64),
    Loaded(u64, Result<Setup, String>),
    Stop,
    Install,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        News::Renew(act).into()
    }
}
impl Renewal {
    /// Whether this window can be renewed from within. Else the page of the release opens.
    pub(super) fn here(&self) -> bool {
        #[cfg(any(test, feature = "visual-test"))]
        if self.sample {
            return true;
        }
        setup::installed()
    }
    /// A setup is coming or has arrived.
    pub(super) fn under_way(&self) -> bool {
        matches!(self.step, Step::Loads { .. } | Step::Ready(_))
    }
    fn stop(&mut self) {
        if let Step::Loads { stop, .. } = &self.step {
            stop.store(true, Relaxed)
        }
        self.run += 1;
        self.step = Step::Rests
    }
    fn begin(&mut self) -> (u64, Arc<AtomicBool>) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        self.step = Step::Loads {
            got: 0,
            of: 0,
            stop: stop.clone(),
        };
        (self.run, stop)
    }
}
/// Loads and checks on a thread of its own and tells how far it is.
fn bring(version: Version, run: u64, stop: Arc<AtomicBool>) -> Task<Msg> {
    let (tell, heard) = mpsc::unbounded();
    std::thread::spawn(move || {
        setup::sweep();
        let mut last = 0;
        let mut on = |got: u64, of: u64| {
            // A hundred steps are enough for the eye.
            if of > 0 && (last == 0 || got == of || got.saturating_sub(last) > of / 100) {
                last = got.max(1);
                let _ = tell.unbounded_send(Act::Got(run, got, of));
            }
            !stop.load(Relaxed)
        };
        let done = load::setup(&mut load::net, version, &mut on);
        let done = done.and_then(|(bytes, digest)| setup::keep(version, &bytes, digest));
        let _ = tell.unbounded_send(Act::Loaded(run, done));
    });
    Task::run(heard, Msg::from)
}
/// Takes away what earlier updates have left.
pub(crate) fn tidy() {
    if !cfg!(test) {
        std::thread::spawn(setup::sweep);
    }
}

impl About {
    /// The version that can be installed.
    fn newer(&self) -> Option<Version> {
        let told = self.latest.as_ref()?.as_ref().ok()?;
        told.newer().then_some(*told)
    }
}
impl App {
    pub(super) fn renew(&mut self, act: Act) -> Task<Msg> {
        let at = &mut self.about.renewal;
        match act {
            Act::Load => {
                let Some(version) = self.about.newer() else {
                    return Task::none();
                };
                // A toast can have led here. What happens now is on this page.
                self.withdraw_standing();
                let page = self.update(Msg::Preferences(SettingsTab::About));
                let at = &mut self.about.renewal;
                if !at.here() {
                    return Task::batch([page, self.update(Msg::OpenLink(version.page()))]);
                }
                let (run, stop) = at.begin();
                if cfg!(any(test, feature = "visual-test")) {
                    return page;
                }
                return Task::batch([page, bring(version, run, stop)]);
            }
            Act::Got(run, now, all) if run == at.run => {
                if let Step::Loads { got, of, .. } = &mut at.step {
                    (*got, *of) = (now, all)
                }
            }
            Act::Loaded(run, Ok(setup)) if run == at.run => {
                let version = setup.version;
                at.step = Step::Ready(setup);
                let watched = self.page == Page::Settings && self.preferences == SettingsTab::About;
                // Whoever has gone on working is not interrupted.
                if watched && !self.asks_before_end() {
                    return self.renew(Act::Install);
                }
                let words = format!("Huddlemux {version} indirildi, kurulmaya hazır.");
                let toast = Toast::new(words).action("Kur", Act::Install.into());
                return self.toast(toast);
            }
            Act::Loaded(run, Err(why)) if run == at.run => at.step = Step::Failed(why),
            // It was stopped in the last moment.
            Act::Loaded(_, Ok(setup)) => setup.forget(),
            Act::Got(..) | Act::Loaded(..) => {}
            Act::Stop => at.stop(),
            Act::Install => {
                if matches!(at.step, Step::Ready(_)) {
                    at.wanted = true;
                    return self.update(Msg::Quit);
                }
            }
        }
        Task::none()
    }
    /// The user wants to go on here for now.
    pub(crate) fn renewal_waits(&mut self) {
        self.about.renewal.wanted = false
    }
    pub(crate) fn renewal_wanted(&self) -> bool {
        self.about.renewal.wanted
    }
    /// Huddlemux is about to end. If that is for an update, its setup starts now and waits
    /// until this window has saved everything. None: nothing stands in the way of the end.
    pub(crate) fn renewal_starts(&mut self) -> Option<Task<Msg>> {
        let at = &mut self.about.renewal;
        if !std::mem::take(&mut at.wanted) {
            return None;
        }
        let Step::Ready(setup) = &at.step else {
            return None;
        };
        // No program is started by a test.
        let why = match cfg!(test) {
            true => Err("Kurulum başlatılamadı.".to_owned()),
            false => setup.start(),
        }
        .err()?;
        at.step = Step::Failed(why.clone());
        Some(self.toast(Toast::error(why)))
    }
    /// What is done with the newer version, and its button beside the name of this one.
    pub(super) fn renewal_view(&self, c: Ink) -> (Option<El<'_>>, Option<El<'_>>) {
        let Some(version) = self.about.newer() else {
            return (None, None);
        };
        let at = &self.about.renewal;
        let button = |name, act: Act| Some(press(name, Look::Primary, Some(act.into())));
        let page = || {
            let open = Msg::OpenLink(version.page());
            Some(press("İndir", Look::Primary, Some(open)))
        };
        if !at.here() {
            return (None, page());
        }
        match &at.step {
            Step::Rests => (None, button("İndir ve kur", Act::Load)),
            Step::Loads { got, of, .. } => {
                let share = *got as f64 * 100. / (*of).max(1) as f64;
                let words = match *of {
                    0 => format!("{version} hazırlanıyor…"),
                    of => format!("{version} iniyor, {} / {} MB", got / MB, of.div_ceil(MB)),
                };
                let stop = press("Vazgeç", Look::Outline, Some(Act::Stop.into()));
                let bar = gauge(share, c.fg, c.edge);
                let line = column![small(words, c.muted), bar].spacing(6).width(Fill);
                (
                    Some(row![line, stop].spacing(16).align_y(Center).into()),
                    None,
                )
            }
            Step::Ready(_) => {
                let words = "Kurulum dosyası indi ve doğrulandı. Kurarken Huddlemux kapanır, bitince yeniden açılır.";
                (
                    Some(small(words, c.muted)),
                    button("Kur ve yeniden başlat", Act::Install),
                )
            }
            Step::Failed(why) => (
                Some(notice("warn", c.red, why.as_str(), c)),
                button("Yeniden dene", Act::Load),
            ),
        }
    }
}
#[cfg(feature = "visual-test")]
impl About {
    /// As on Windows, with a download that is on its way.
    pub(crate) fn sample_loading(&mut self) {
        self.latest = Some(Ok(Version::sample(1)));
        self.renewal.sample = true;
        self.renewal.begin();
        if let Step::Loads { got, of, .. } = &mut self.renewal.step {
            (*got, *of) = (17 * MB, 41 * MB)
        }
    }
}

#[cfg(test)]
#[path = "renew_tests.rs"]
mod tests;
