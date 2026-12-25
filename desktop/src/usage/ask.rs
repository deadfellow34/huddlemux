//! Asks the assistants of this computer what is left: when Ortak starts, when its user
//! comes back to it, and while the page of the usage is open. No message is sent.
use crate::{
    app::{App, Msg, Page},
    platform,
};
use huddlemux_core::{
    allowance::{self, ASKED, Card, kept},
    model::{Provider, home},
};
use iced::{Task, futures::channel::oneshot};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// An answer younger than this is not asked for again while the page is open.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// While a turn is actively running, refresh quotas at most this often so the live gauge moves.
const LIVE_QUOTA: Duration = Duration::from_secs(25);
/// For the numbers below the message box.
const AWAY: Duration = Duration::from_secs(30 * 60);

pub(crate) type Answer = Result<Vec<Card>, String>;

#[derive(Default)]
pub(crate) struct Asked {
    going: Vec<Provider>,
    last: Option<Instant>,
    /// What was told since the start, and why the last question had no answer.
    pub cards: Vec<Card>,
    notes: Vec<(Provider, String)>,
}
impl Asked {
    pub fn asks(&self, provider: Provider) -> bool {
        self.going.contains(&provider)
    }
    pub fn busy(&self) -> bool {
        !self.going.is_empty()
    }
    /// Brings a report up to date that was read from the disk.
    pub fn fill(&self, cards: &mut Vec<Card>) {
        for provider in ASKED {
            let own = self.cards.iter().filter(|c| c.provider == provider);
            let own: Vec<_> = own.cloned().collect();
            if !own.is_empty() {
                allowance::update(cards, own, true)
            }
        }
        for (provider, note) in &self.notes {
            allowance::take(cards, *provider, Err(note.clone()))
        }
    }
    fn hear(&mut self, provider: Provider, answer: Answer) {
        self.going.retain(|p| *p != provider);
        self.notes.retain(|(p, _)| *p != provider);
        match answer {
            Ok(cards) => allowance::take(&mut self.cards, provider, Ok(cards)),
            Err(note) => self.notes.push((provider, note)),
        }
    }
}
/// Remembers for the next start what an assistant told. This waits for the disk.
pub(crate) fn keep(provider: Provider, cards: &[Card]) {
    if platform::keeps() {
        let cards = cards.to_vec();
        std::thread::spawn(move || kept::keep(provider, &cards));
    }
}
impl App {
    /// For the numbers that always show.
    pub(crate) fn ask_quotas(&mut self) -> Task<Msg> {
        if self.current().ssh.is_some() {
            return self.ask_far_quotas(AWAY, false);
        }
        // They are those of this computer, which another window shows.
        if self.is_far() {
            return Task::none();
        }
        self.ask_after(AWAY)
    }
    /// While the page is open, or while a turn is actively running, refresh quotas.
    pub(crate) fn ask_for_page(&mut self, now: bool) -> Task<Msg> {
        if self.page != Page::Usage {
            if !now && self.current().busy {
                return self.ask_live_quotas();
            }
            return Task::none();
        }
        if self.current().ssh.is_some() {
            let age = if now { Duration::ZERO } else { FRESH };
            return self.ask_far_quotas(age, true);
        }
        self.ask_after(if now { Duration::ZERO } else { FRESH })
    }
    /// Lightweight throttled quota refresh during an active turn (local + SSH).
    pub(crate) fn ask_live_quotas(&mut self) -> Task<Msg> {
        if self.current().ssh.is_some() {
            return self.ask_far_quotas(LIVE_QUOTA, false);
        }
        if self.is_far() {
            return Task::none();
        }
        self.ask_after(LIVE_QUOTA)
    }
    /// Asks the remote host for fresh quotas when needed.
    pub(crate) fn ask_far_quotas(&mut self, age: Duration, load: bool) -> Task<Msg> {
        if self.current().ssh.is_none() || self.ssh_link().is_none_or(|l| l.pipe.closed()) {
            return Task::none();
        }
        let owner = self.usage_owner();
        let stale =
            self.usage.owner != owner || self.usage.last.is_none_or(|at| at.elapsed() >= age);
        if stale {
            self.measure(true)
        } else if load {
            self.measure(false)
        } else {
            Task::none()
        }
    }
    fn ask_after(&mut self, age: Duration) -> Task<Msg> {
        #[cfg(feature = "visual-test")]
        if !crate::visual::has_peers() {
            return Task::none();
        }
        let asked = &mut self.asked;
        if asked.busy() || asked.last.is_some_and(|at| at.elapsed() < age) {
            return Task::none();
        }
        asked.last = Some(Instant::now());
        asked.going = ASKED.to_vec();
        // A test answers by itself and starts nobody.
        if cfg!(test) {
            return Task::none();
        }
        let dir = self.quota_dir();
        Task::batch(ASKED.map(|provider| {
            let dir = dir.clone();
            let (tell, told) = oneshot::channel();
            // Nobody has to wait for this thread when Ortak is closed.
            std::thread::spawn(move || tell.send(allowance::ask(provider, &dir)));
            Task::perform(told, move |answer| {
                let lost = |_| Err("Soru yarıda kaldı.".into());
                Msg::Quota(provider, answer.unwrap_or_else(lost))
            })
        }))
    }
    /// The project on this computer, or the home folder.
    fn quota_dir(&self) -> PathBuf {
        let t = self.current();
        let project = Some(&t.chat.cwd).filter(|dir| t.ssh.is_none() && dir.is_dir());
        let home = || home().map_or_else(std::env::temp_dir, PathBuf::from);
        project.cloned().unwrap_or_else(home)
    }
    pub(crate) fn quota_told(&mut self, provider: Provider, answer: Answer) {
        let told = answer.is_ok();
        if self.usage.owner == "local" && self.usage.report.at > 0 {
            allowance::take(&mut self.usage.report.cards, provider, answer.clone())
        }
        self.asked.hear(provider, answer);
        if told {
            keep(provider, &self.asked.cards)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::Library, testing::Window, usage::sample_cards};
    use huddlemux_core::time;
    use std::sync::Arc;

    fn told(provider: Provider) -> Answer {
        let cards = sample_cards(time::now());
        Ok(cards
            .into_iter()
            .filter(|c| c.provider == provider)
            .collect())
    }
    fn long_ago(a: &mut App, minutes: u64) {
        let before = Instant::now().checked_sub(Duration::from_secs(minutes * 60));
        a.asked.last = before;
    }
    /// The archive was looked through. It knows of no quota.
    fn counted(a: &mut App) {
        let _ = a.update(Msg::Totals(a.usage_epoch, a.usage_owner(), Ok(empty())));
    }
    /// Whether the message led to a question.
    fn asks(a: &mut App, msg: Msg) -> bool {
        a.asked.going.clear();
        let _ = a.update(msg);
        a.asked.busy()
    }
    #[test]
    fn everybody_is_asked_when_ortak_starts_and_comes_back() {
        let mut a = App::new().0;
        assert!(!a.asked.busy());
        let start = || Msg::Indexed(0, Ok(Arc::new(Library::default())));
        assert!(asks(&mut a, start()));
        assert_eq!(a.asked.going, ASKED);
        // Not again with every look at the archive or at the window.
        long_ago(&mut a, 20);
        assert!(!asks(&mut a, start()));
        assert!(!asks(&mut a, Msg::Window(true)));
        long_ago(&mut a, 31);
        assert!(asks(&mut a, Msg::Window(true)));
    }
    #[test]
    fn the_page_asks_by_itself_and_shows_the_answer_at_once() {
        let mut a = App::new().0;
        assert!(asks(&mut a, Msg::Page(Page::Usage)));
        counted(&mut a);
        let mut w = Window::new();
        let words = "Soruluyor…";
        let count = |texts: &[String], part: &str| texts.iter().filter(|t| *t == part).count();
        assert_eq!(count(&w.texts(&a), words), 3);
        let _ = a.update(Msg::Quota(Provider::Codex, told(Provider::Codex)));
        let texts = w.texts(&a);
        assert_eq!((count(&texts, words), count(&texts, "%74 kaldı")), (2, 1));
        let lost = Err("Claude Code yanıt vermedi.".to_owned());
        let _ = a.update(Msg::Quota(Provider::Claude, lost));
        let texts = w.texts(&a);
        assert_eq!(count(&texts, "Claude Code yanıt vermedi."), 1);
        let _ = a.update(Msg::Quota(ASKED[2], told(ASKED[2])));
        assert!(!a.asked.busy());
        // A new look at the archive keeps what was told.
        counted(&mut a);
        let texts = w.texts(&a);
        assert_eq!(count(&texts, "%74 kaldı"), 1);
        assert_eq!(count(&texts, "Claude Code yanıt vermedi."), 1);
        assert!(
            !texts
                .iter()
                .any(|t| t.to_lowercase().contains("durum satırı"))
        );
        // Again after five minutes, or at once with the button.
        long_ago(&mut a, 4);
        assert!(!asks(&mut a, Msg::QuotaTime));
        assert!(asks(&mut a, Msg::QuotaRefresh));
        long_ago(&mut a, 6);
        assert!(asks(&mut a, Msg::QuotaTime));
        let _ = a.update(Msg::Page(Page::Chat));
        assert!(!asks(&mut a, Msg::QuotaTime));
    }
    #[test]
    fn another_computer_is_not_answered_for_by_this_one() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/proje".into());
        assert!(!asks(&mut a, Msg::Page(Page::Usage)));
        assert!(!asks(&mut a, Msg::QuotaTime));
        // An answer for this computer that was on its way does not stand there.
        a.usage.report = empty();
        a.usage.owner = a.usage_owner();
        let _ = a.update(Msg::Quota(Provider::Codex, told(Provider::Codex)));
        assert!(a.usage.report.cards.iter().all(|c| c.windows.is_empty()));
        assert_eq!(a.asked.cards.len(), 1);
    }
    fn empty() -> allowance::Dashboard {
        allowance::Dashboard {
            at: time::now(),
            cards: ASKED.map(|p| allowance::snapshot(p, None)).into(),
            ..Default::default()
        }
    }
}
