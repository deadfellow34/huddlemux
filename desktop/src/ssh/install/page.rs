//! What is offered where Ortak is missing or too old, and how it goes after the press.
use super::*;
use crate::{
    fit::fit,
    kit::{Act, Look, fold, notice, press, steps},
    navigation::entry,
    ssh::way::{RELEASES, title},
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::remote::bridge::{PERSISTENT, features};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, container, row},
};

#[cfg(test)]
mod tests;

const UPDATE: &str = "Huddlemux’u güncelle";
const UNSEEN: &str = "Huddlemux oraya kuruldu, ama bağlantı onu başlatamadı. Orada bir komut satırında huddlemux --version çalıştırıp ne dediğine bak, sonra yeniden bağlan.";

/// Why no connection came about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Need {
    Missing,
    Outdated,
}
struct Run {
    stop: Cancel,
    gauge: Arc<Gauge>,
}
pub struct Install {
    stock: &'static [Program],
    need: Option<Need>,
    run: Option<Run>,
    turn: u64,
    /// It was just put there, and the connection begins anew.
    fresh: bool,
    /// The press was beside a project that is open, so the way leads back to it.
    back: bool,
    /// The way without this window is unfolded.
    hand: bool,
}
/// The programs in this window. A test says itself whether there are any, for it can be
/// built with or without them.
fn carried() -> &'static [Program] {
    if cfg!(test) { &[] } else { STOCK }
}
impl Default for Install {
    fn default() -> Self {
        Self {
            stock: carried(),
            need: None,
            run: None,
            turn: 0,
            fresh: false,
            back: false,
            hand: false,
        }
    }
}
#[derive(Clone)]
pub enum Event {
    /// To the page of a computer with an older Ortak. Nothing is changed by this yet.
    Come(Profile),
    /// The press on “Kur” or “Güncelle”.
    Go,
    Stop,
    /// Only draws the window again.
    Beat,
    Hand,
    Told(u64, Result<Done, String>),
}
impl Install {
    /// Nobody waits any more.
    pub(in crate::ssh) fn rest(&mut self) {
        self.stop();
        (self.need, self.fresh, self.back, self.hand) = (None, false, false, false)
    }
    fn stop(&mut self) {
        self.turn += 1;
        if let Some(run) = self.run.take() {
            run.stop.store(true, Ordering::Release)
        }
    }
    pub(in crate::ssh) fn runs(&self) -> bool {
        self.run.is_some()
    }
    /// Whether this page stands where the steps would be. `testing`: a connection begins.
    pub(in crate::ssh) fn shows(&self, testing: bool) -> bool {
        self.need.is_some() || self.fresh && testing
    }
    /// Takes over what went wrong, if a press can mend it, and gives back what is left to say.
    pub(in crate::ssh) fn mends(&mut self, reason: String) -> String {
        let fresh = std::mem::take(&mut self.fresh);
        self.need = match &reason {
            _ if self.stock.is_empty() => None,
            r if transport::missing(r) => Some(Need::Missing),
            r if transport::outdated(r) => Some(Need::Outdated),
            _ => None,
        };
        match self.need {
            None => reason,
            // It has just been put there. The same press again would go round in a circle.
            Some(_) if fresh => {
                self.need = None;
                UNSEEN.into()
            }
            Some(_) => String::new(),
        }
    }
    /// Whether an Ortak of this version can be brought up to date from here. `knows`: what it
    /// says that it can do.
    pub(in crate::ssh) fn updates<S: AsRef<str>>(&self, version: &str, knows: &[S]) -> bool {
        !self.stock.is_empty() && (older(version, OURS) || earlier(version, knows))
    }
    /// There is something to install at all.
    pub(in crate::ssh) fn stocked(&self) -> bool {
        !self.stock.is_empty()
    }
}
/// A build before this one with the same number. It does not know something that the program
/// in this window does.
fn earlier<S: AsRef<str>>(version: &str, knows: &[S]) -> bool {
    let known = |word: &str| word == PERSISTENT || knows.iter().any(|k| k.as_ref() == word);
    let same = number(version).is_some() && number(version) == number(OURS);
    same && !features().into_iter().all(known)
}
/// What helps where an older Ortak there does not know something.
pub(in crate::ssh) fn hint() -> &'static str {
    match carried().is_empty() {
        true => "Orada güncelle.",
        false => "Sol listenin altındaki “Huddlemux’u güncelle” onu yeniler.",
    }
}

impl App {
    pub(in crate::ssh) fn install_event(&mut self, event: Event) -> Task<Msg> {
        let s = &mut self.ssh;
        match event {
            Event::Come(profile) => {
                let come = self.ssh_event(Ui::Projects(profile));
                self.ssh.install.back = self.ssh.testing;
                return come;
            }
            Event::Go if !s.busy() && s.install.stocked() => {
                let profile = s.form.clone();
                s.error.clear();
                let run = Run {
                    stop: Cancel::default(),
                    gauge: Arc::default(),
                };
                let (stop, gauge) = (run.stop.clone(), run.gauge.clone());
                let i = &mut s.install;
                i.turn += 1;
                i.run = Some(run);
                let (turn, stock) = (i.turn, i.stock);
                return blocking(
                    move || super::run(&profile, stock, &gauge, &stop),
                    move |r| message(Ui::Install(Event::Told(turn, r))),
                );
            }
            Event::Stop => s.install.stop(),
            Event::Hand => s.install.hand = !s.install.hand,
            Event::Told(turn, answer) if turn == s.install.turn => return self.installed(answer),
            Event::Go | Event::Beat | Event::Told(..) => {}
        }
        Task::none()
    }
    fn installed(&mut self, answer: Result<Done, String>) -> Task<Msg> {
        let s = &mut self.ssh;
        s.install.run = None;
        let name = s.form.name.clone();
        // It goes on by itself, but it does not call anybody back who has left the page.
        let empty = self.is_far() && !self.tabs.iter().any(|t| t.ssh.is_some());
        let watched = self.page == Page::Remote || empty;
        let s = &mut self.ssh;
        let why = match answer {
            Ok(done) if done.first.is_empty() => String::new(),
            Ok(done) => {
                // Another press would change nothing about this.
                s.install.need = None;
                format!(
                    "Huddlemux {} oradaki kullanıcı klasörüne kuruldu, ama orada önce {} bulunuyor ve o bu sürüm değil. Onu orada kaldır ya da güncelle, sonra yeniden bağlan.",
                    ours(),
                    done.first
                )
            }
            Err(why) => why,
        };
        if !why.is_empty() {
            if !watched {
                return self.toast(Toast::error(format!("{name}: {why}")));
            }
            s.error = why;
            return Task::none();
        }
        let told = self.toast(Toast::new(format!(
            "{name} üzerinde Huddlemux {} kuruldu.",
            ours()
        )));
        if !watched {
            return told;
        }
        // The connection to the old one ends when its project is opened again (ssh_outgrow).
        let back = self.ssh.install.back;
        let again = self.ssh_test(None, back);
        self.ssh.install.fresh = true;
        self.ssh.install.back = back;
        Task::batch([told, again])
    }
    pub(crate) fn install_beat(&self) -> Option<iced::Subscription<Msg>> {
        let beat = |_| message(Ui::Install(Event::Beat));
        let runs = self.ssh.install.runs();
        runs.then(|| iced::time::every(Duration::from_millis(200)).map(beat))
    }
    /// How it goes, in the room of the buttons.
    pub(in crate::ssh) fn install_goes<'a>(&self, c: Ink) -> Option<El<'a>> {
        let run = self.ssh.install.run.as_ref()?;
        let stop = message(Ui::Install(Event::Stop));
        let line = row![
            glyph("clock", c.muted, 15.),
            fit(run.gauge.words()).size(13.).color(c.fg).width(Fill),
            press("İptal", Look::Outline, Some(stop))
        ];
        Some(line.spacing(8).align_y(Center).into())
    }
    /// The page in place of the steps: SSH works, only Ortak is not there.
    pub(in crate::ssh) fn install_step(&self, c: Ink) -> (El<'_>, Option<El<'_>>) {
        let s = &self.ssh;
        let (address, ours) = (s.form.address(), ours());
        let (words, about, go) = match s.install.need {
            None => (
                "Huddlemux orada hazır",
                format!("Huddlemux {ours}, {address} hesabına kuruldu. Şimdi bağlanılıyor."),
                "",
            ),
            Some(Need::Missing) => (
                "Huddlemux orada kurulu değil",
                format!(
                    "SSH çalışıyor. “Kur” dersen Huddlemux {ours}, {address} hesabının kendi klasörüne kopyalanır ve bağlantı kendiliğinden sürer. Başka bir şey değişmez, yönetici izni istenmez."
                ),
                "Kur",
            ),
            Some(Need::Outdated) => (
                "Oradaki Huddlemux bu pencereyle konuşamıyor",
                format!(
                    "“Güncelle” dersen {address} hesabındaki Huddlemux’un yerine Huddlemux {ours} kopyalanır ve bağlantı kendiliğinden sürer. Sohbetler, projeler ve ayarlar yerinde kalır."
                ),
                "Güncelle",
            ),
        };
        let head = title(words, about, c);
        if s.install.need.is_none() {
            return (head, Some(self.go([], c)));
        }
        let hand = message(Ui::Install(Event::Hand));
        let hand = column![
            fold("Elle kurmak istersen", s.install.hand, hand, c),
            s.install.hand.then(|| by_hand(s.busy(), c))
        ];
        let back = message(Ui::Step(Step::Device));
        let acts = [
            press("Geri", Look::Outline, Some(back)),
            press(go, Look::Primary, Some(message(Ui::Install(Event::Go)))),
        ];
        let page = column![head, hand.spacing(12)].spacing(18);
        (page.into(), Some(self.go(acts, c)))
    }
    /// Over the projects of a computer whose Ortak is older than this window.
    pub(in crate::ssh) fn update_offer<'a>(&self, c: Ink) -> Option<El<'a>> {
        let s = &self.ssh;
        let there = chats::version(&s.hello);
        if !s.install.updates(&there, &work::features(&s.hello)) {
            return None;
        }
        let words = if older(&there, OURS) {
            format!(
                "Orada Huddlemux {there} var, bu pencere {}. Yenisi oradaki kullanıcı klasörüne kopyalanır, başka bir şey değişmez.",
                ours()
            )
        } else {
            format!(
                "Orada Huddlemux {there} sürümünün daha eski bir derlemesi var. Yenisi oradaki kullanıcı klasörüne kopyalanır, başka bir şey değişmez."
            )
        };
        let go = (!s.busy()).then(|| message(Ui::Install(Event::Go)));
        let line = row![
            container(notice("info", c.gold, words, c)).width(Fill),
            press("Güncelle", Look::Primary, go)
        ];
        Some(line.spacing(12).align_y(Center).into())
    }
    /// The way to the offer from the list of chats of a computer.
    pub(in crate::ssh) fn update_entry<'a>(&self, link: &Link, c: Ink) -> Option<El<'a>> {
        self.outdated(link)
            .map(|come| entry("install", format!("{UPDATE}…"), come, false, c))
    }
    /// The same among the other actions of a computer.
    pub(crate) fn update_act<'a>(&self, link: Option<&Link>) -> Option<El<'a>> {
        let come = self.outdated(link?)?;
        Some(press(UPDATE, Look::Outline, Some(come)))
    }
    fn outdated(&self, link: &Link) -> Option<Msg> {
        let come = || message(Ui::Install(Event::Come(link.profile.clone())));
        let updates = self.ssh.install.updates(&link.version, &link.features);
        updates.then(come)
    }
}
fn by_hand<'a>(busy: bool, c: Ink) -> El<'a> {
    let page = Msg::OpenLink(RELEASES.into());
    let again = (!busy).then(|| message(Ui::Test(None)));
    let list = steps(
        [
            (
                "Huddlemux CLI’ı oradaki sistem için indir ve orada kur.",
                Act::Beside(press("İndirme sayfası", Look::Outline, Some(page))),
            ),
            (
                "Kurulunca yeniden bağlan.",
                Act::Beside(press("Bağlan", Look::Outline, again)),
            ),
        ],
        c,
    );
    let place = "Bu pencere Mac ve Linux’ta ~/.local/bin/huddlemux yoluna, Windows’ta %LOCALAPPDATA%\\Programs\\Huddlemux CLI klasörüne kurar. Mac ve Linux’ta kullanıcı klasöründe başka bir yerdeki Huddlemux kullanılıyorsa onu yeniler.";
    column![list, small(place, c.muted)].spacing(12).into()
}

#[cfg(any(test, feature = "visual-test"))]
impl App {
    /// This window has a program for every system in it, as a release has.
    pub(crate) fn install_stock(&mut self) {
        const fn of(system: System) -> Program {
            Program {
                system,
                size: 0,
                packed: &[],
            }
        }
        static ALL: [Program; 3] = [of(System::Mac), of(System::Linux), of(System::Windows)];
        self.ssh.install.stock = &ALL
    }
    /// So much of it has gone over, in percent.
    pub(crate) fn install_at(&mut self, part: usize) {
        if let Some(run) = &self.ssh.install.run {
            run.gauge.all.store(1000, Ordering::Release);
            run.gauge.sent.store(part * 10, Ordering::Release)
        }
    }
    /// The try has come to its end.
    pub(crate) fn install_ends(&mut self, answer: Result<&str, &str>) -> Task<Msg> {
        let turn = self.ssh.install.turn;
        let answer = answer.map(|first| Done {
            first: first.into(),
        });
        self.install_event(Event::Told(turn, answer.map_err(String::from)))
    }
}
