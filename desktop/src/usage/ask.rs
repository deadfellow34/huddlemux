//! External quota checks are opt-in outside Usage. During a turn the window
//! uses the active provider's own events. No message is sent by a quota check.
use crate::{
    app::{App, Msg, Page},
    platform::{self, QuotaMode},
};
use huddlemux_core::{
    accounts::Account,
    allowance::{self, ASKED, Card, Owner, kept},
    model::home,
};
use iced::{Task, futures::channel::oneshot};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// An answer younger than this is not asked for again while the page is open.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// For the numbers below the message box.
const AWAY: Duration = Duration::from_secs(30 * 60);

pub(crate) type Answer = Result<Vec<Card>, String>;

#[derive(Default)]
pub(crate) struct Asked {
    going: Vec<Owner>,
    manual: bool,
    last: Option<Instant>,
    /// What was told since the start, and why the last question had no answer.
    pub cards: Vec<Card>,
    notes: Vec<(Owner, String)>,
}
impl Asked {
    pub fn asks(&self, owner: Owner) -> bool {
        self.going.contains(&owner)
    }
    pub fn busy(&self) -> bool {
        !self.going.is_empty()
    }
    /// Brings a report up to date that was read from the disk.
    pub fn fill(&self, cards: &mut Vec<Card>) {
        let owners: std::collections::BTreeSet<_> = self.cards.iter().map(Card::owner).collect();
        for owner in owners {
            let own = self.cards.iter().filter(|c| c.owner() == owner);
            allowance::update(cards, own.cloned().collect(), true)
        }
        for (owner, note) in &self.notes {
            allowance::take_of(cards, *owner, Err(note.clone()))
        }
    }
    /// Forgets what was told of the others.
    pub fn keep_only(&mut self, here: impl Fn(Owner) -> bool) {
        self.cards.retain(|card| here(card.owner()));
        self.notes.retain(|(owner, _)| here(*owner))
    }
    fn hear(&mut self, owner: Owner, answer: Answer) {
        self.going.retain(|p| *p != owner);
        self.notes.retain(|(p, _)| *p != owner);
        match answer {
            Ok(cards) => allowance::take_of(&mut self.cards, owner, Ok(cards)),
            Err(note) => self.notes.push((owner, note)),
        }
    }
}
/// Remembers for the next start what an assistant told. This waits for the disk.
pub(crate) fn keep(owner: Owner, cards: &[Card]) {
    if platform::keeps() {
        let cards = cards.to_vec();
        std::thread::spawn(move || kept::keep(owner, &cards));
    }
}
impl App {
    fn quota_host_busy(&self) -> bool {
        let owner = self.usage_owner();
        self.tabs
            .iter()
            .any(|tab| tab.busy && self.owner_of(tab) == owner)
    }
    /// For the numbers that always show.
    pub(crate) fn ask_quotas(&mut self) -> Task<Msg> {
        if self.prefs.quota_mode != QuotaMode::Background || self.quota_host_busy() {
            return Task::none();
        }
        if self.current().ssh.is_some() {
            return self.ask_far_quotas(AWAY, false);
        }
        // They are those of this computer, which another window shows.
        if self.is_far() {
            return Task::none();
        }
        self.ask_after(AWAY, false)
    }
    /// Only Usage needs a new CLI when there is no live quota event. The user
    /// can always request an immediate refresh from that page.
    pub(crate) fn ask_for_page(&mut self, now: bool) -> Task<Msg> {
        if self.page != Page::Usage {
            return Task::none();
        }
        let remote = self.current().ssh.is_some();
        if !now && (self.prefs.quota_mode == QuotaMode::Manual || self.quota_host_busy()) {
            return if remote && self.usage.owner != self.usage_owner() {
                self.measure(false)
            } else {
                Task::none()
            };
        }
        let age = if now { Duration::ZERO } else { FRESH };
        if remote {
            self.ask_far_quotas(age, true)
        } else {
            self.ask_after(age, now)
        }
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
    fn ask_after(&mut self, age: Duration, manual: bool) -> Task<Msg> {
        #[cfg(feature = "visual-test")]
        if !crate::visual::has_peers() {
            return Task::none();
        }
        let further = self.extra.accounts.known().open();
        let further = further.filter(|e| e.trouble.is_none());
        let further: Vec<_> = further.map(|e| (e.provider, e.id)).collect();
        let asked = &mut self.asked;
        if asked.busy() || asked.last.is_some_and(|at| at.elapsed() < age) {
            return Task::none();
        }
        asked.last = Some(Instant::now());
        asked.going = ASKED.map(|p| (p, Account::USUAL)).into();
        asked.going.extend(further);
        asked.manual = manual;
        self.next_check()
    }
    /// Dispatch only one program at a time. Recheck the active page, host and
    /// conversations on each reply before starting another provider.
    fn next_check(&mut self) -> Task<Msg> {
        let Some(&owner) = self.asked.going.first() else {
            return Task::none();
        };
        if self.current().ssh.is_some()
            || self.is_far()
            || (!self.asked.manual
                && (self.quota_host_busy()
                    || match self.prefs.quota_mode {
                        QuotaMode::Manual => true,
                        QuotaMode::Usage => self.page != Page::Usage,
                        QuotaMode::Background => false,
                    }))
        {
            self.asked.going.clear();
            self.asked.last = None;
            return Task::none();
        }
        // Tests deliver their own replies.
        if cfg!(test) {
            return Task::none();
        }
        let dir = self.quota_dir();
        let (tell, told) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = tell.send(allowance::ask_of(owner, &dir));
        });
        Task::perform(told, move |answer| {
            let answer = answer.unwrap_or_else(|_| Err("Soru yarıda kaldı.".into()));
            crate::accounts::Act::Quota(owner, answer).into()
        })
    }
    /// The project on this computer, or the home folder.
    pub(crate) fn quota_dir(&self) -> PathBuf {
        let t = self.current();
        let project = Some(&t.chat.cwd).filter(|dir| t.ssh.is_none() && dir.is_dir());
        let home = || home().map_or_else(std::env::temp_dir, PathBuf::from);
        project.cloned().unwrap_or_else(home)
    }
    pub(crate) fn quota_told(&mut self, owner: Owner, answer: Answer) -> Task<Msg> {
        let told = answer.is_ok();
        if self.usage.owner == "local" && self.usage.report.at > 0 {
            allowance::take_of(&mut self.usage.report.cards, owner, answer.clone())
        }
        let expected = self.asked.going.first() == Some(&owner);
        self.asked.hear(owner, answer);
        if told {
            keep(owner, &self.asked.cards)
        }
        if expected {
            self.next_check()
        } else {
            Task::none()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::Library, testing::Window, usage::sample_cards};
    use huddlemux_core::{model::Provider, time};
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
    fn background_probes_require_explicit_opt_in() {
        let mut a = App::new().0;
        assert!(!a.asked.busy());
        let start = || Msg::Indexed(0, Ok(Arc::new(Library::default())));
        assert!(!asks(&mut a, start()));
        assert!(!asks(&mut a, Msg::Window(true)));
        a.prefs.quota_mode = QuotaMode::Background;
        assert!(asks(&mut a, start()));
        assert_eq!(a.asked.going, ASKED.map(|p| (p, Account::USUAL)));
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
    #[test]
    fn the_next_provider_is_not_started_after_leaving_usage_or_starting_a_chat() {
        for leave in [false, true] {
            let mut a = App::new().0;
            assert!(asks(&mut a, Msg::Page(Page::Usage)));
            if leave {
                let _ = a.update(Msg::Page(Page::Chat));
            } else {
                a.tab().busy = true;
            }
            let _ = a.update(Msg::Quota(ASKED[0], told(ASKED[0])));
            assert!(!a.asked.busy());
            assert!(a.asked.last.is_none());
            assert!(!a.asked.cards.is_empty());
        }
    }
    #[test]
    fn a_live_turn_does_not_spawn_an_extra_quota_cli() {
        let mut a = App::new().0;
        a.prefs.quota_mode = QuotaMode::Manual;
        assert!(!asks(&mut a, Msg::Window(true)));
        assert!(!asks(&mut a, Msg::Page(Page::Usage)));
        assert!(asks(&mut a, Msg::QuotaRefresh));
        for mode in [QuotaMode::Background, QuotaMode::Usage, QuotaMode::Manual] {
            a.prefs.quota_mode = mode;
            a.page = Page::Chat;
            a.tab().busy = true;
            long_ago(&mut a, 31);
            assert!(!asks(&mut a, Msg::QuotaTime));
            assert!(!asks(&mut a, Msg::Window(true)));
            assert!(!asks(&mut a, Msg::Page(Page::Usage)));
            assert!(asks(&mut a, Msg::QuotaRefresh));
        }
    }

    fn empty() -> allowance::Dashboard {
        allowance::Dashboard {
            at: time::now(),
            cards: ASKED.map(|p| allowance::snapshot(p, None)).into(),
            ..Default::default()
        }
    }
}
