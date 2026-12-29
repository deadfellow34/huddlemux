//! The pull request of the branch, through GitHub's own program. It is asked only after a
//! press, and nothing goes out that the card did not show. Without the program, or with a
//! remote elsewhere, the web page opens instead.
use super::{Call, Repo, there::is_far};
use crate::{
    app::{App, Msg, blocking, focus},
    layer,
    toast::Toast,
};
use huddlemux_core::{
    git::{
        message::{self, Failure, Request as Wish, Suggestion},
        request::{self, Agreed, Brought, Draft, Gh, Known, Outcome, State, Trouble},
        status::Status,
    },
    time,
};
use iced::{Task, widget::text_editor};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use text_editor::Content;

mod eye;
mod reach;
mod view;

pub use eye::Eye;
use eye::Watch;
use reach::Reach;

pub(crate) const OPEN: &str = "Pull request aç…";
pub(crate) const STATE: &str = "Pull request’in durumunu oku";
const TITLE: &str = "request-title";
const TEXT: &str = "request-text";

type Finder = dyn Fn(&Path) -> Option<Gh> + Send + Sync;
type Writer = dyn Fn(&Wish, &str, &Arc<AtomicBool>) -> Result<Suggestion, Failure> + Send + Sync;
/// What all folders share.
pub struct Forge {
    pub(super) find: Arc<Finder>,
    /// Blocks until the assistant has written.
    pub(super) write: Arc<Writer>,
    eyes: Vec<Watch>,
    pub(super) clock: fn() -> i64,
}
impl Default for Forge {
    fn default() -> Self {
        // No test and no picture may reach a real program.
        #[cfg(any(test, feature = "visual-test"))]
        return Self {
            find: Arc::new(|_| None),
            write: Arc::new(|_, _, _| Err(String::new().into())),
            eyes: vec![],
            clock: time::now,
        };
        #[cfg(not(any(test, feature = "visual-test")))]
        Self {
            find: Arc::new(Gh::find),
            write: Arc::new(message::introduce),
            eyes: vec![],
            clock: time::now,
        }
    }
}

/// What a click asks for, and what the threads answer.
#[derive(Clone, Debug)]
pub enum Ask {
    /// Asks GitHub about the branch. With true the card comes when there is no open request.
    Look(bool),
    Looked(PathBuf, u64, Result<Found, Trouble>),
    Stop,
    /// The line was read.
    Dismiss,
    /// Shows the checks, or folds them away.
    Checks,
    Title(String),
    Text(text_editor::Action),
    Base(String),
    Draft,
    /// The assistant writes title and text.
    Write,
    Wrote(PathBuf, u64, Result<Suggestion, Failure>),
    /// Puts back what stood there before.
    Back,
    /// The answer to the card.
    Answer(bool),
    Opened(PathBuf, u64, Result<Box<Known>, Trouble>),
    /// A failed check goes into the message.
    Report(usize),
    Reported(PathBuf, u64, String),
    /// The watch over it.
    Eye(Eye),
}
impl From<Ask> for Msg {
    fn from(ask: Ask) -> Self {
        Call::Hub(ask).into()
    }
}
#[derive(Clone, Debug)]
pub enum Found {
    /// It has to be opened in the browser.
    Web(Option<String>),
    Known(Box<Known>, Result<Brought, String>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Look,
    Write,
    Open,
    Report(usize),
}
/// What goes on about the pull request of a folder.
#[derive(Default)]
pub struct Hub {
    /// Tells the tries of a folder apart.
    tries: u64,
    work: Option<(Doing, Arc<AtomicBool>)>,
    known: Option<Known>,
    /// When that was read.
    at: i64,
    trouble: Option<String>,
    /// The checks are listed.
    listed: bool,
    card: Option<Card>,
    /// The card is what the look at GitHub is for.
    wanted: bool,
    /// The card covers the page. What was typed stays when it goes.
    shown: bool,
    /// The comments and the switches of the watch are listed.
    watched: bool,
    /// The question about a merge covers the page.
    merging: Option<Agreed>,
}
struct Card {
    title: String,
    text: Content,
    base: String,
    draft: bool,
    brought: Brought,
    /// Title and text as they were before the assistant wrote.
    before: Option<(String, String)>,
    /// What the assistant did not see.
    note: String,
    wrong: Option<String>,
}
impl Card {
    fn new(brought: Brought, base: &str) -> Self {
        Self {
            title: brought.title.clone(),
            text: Content::with_text(&brought.text),
            base: base.into(),
            draft: false,
            brought,
            before: None,
            note: String::new(),
            wrong: None,
        }
    }
}
impl Hub {
    fn begin(&mut self, doing: Doing) -> (u64, Arc<AtomicBool>) {
        self.stop();
        self.trouble = None;
        let cancel = Arc::new(AtomicBool::new(false));
        self.work = Some((doing, cancel.clone()));
        (self.tries, cancel)
    }
    /// This answer is the one that somebody waits for. With it the work is over.
    fn ends(&mut self, n: u64) -> bool {
        n == self.tries && self.work.take().is_some()
    }
    /// What still comes is thrown away.
    pub(super) fn stop(&mut self) {
        self.tries += 1;
        if let Some((_, cancel)) = self.work.take() {
            cancel.store(true, Ordering::Relaxed)
        }
    }
    fn does(&self) -> Option<Doing> {
        self.work.as_ref().map(|(doing, _)| *doing)
    }
    pub(super) fn asks(&self) -> bool {
        self.shown && self.card.is_some() || self.merging.is_some()
    }
    /// What is known, if it is about the open branch.
    fn here(&self, status: &Status) -> Option<&Known> {
        let known = self.known.as_ref()?;
        (status.branch() == Some(known.spot.local.as_str())).then_some(known)
    }
    /// Another branch has another text.
    fn learn(&mut self, known: Known) {
        let same = |old: &Known| old.spot.local == known.spot.local;
        if !self.known.as_ref().is_some_and(same) {
            self.card = None
        }
        let checks = known.request.as_ref().and_then(|r| r.checks.as_ref());
        let failed = |all: &Vec<request::Check>| all.iter().any(|c| c.outcome == Outcome::Failed);
        self.listed = checks.is_some_and(failed);
        self.at = time::now();
        self.known = Some(known)
    }
}
fn open(known: &Known) -> bool {
    let state = known.request.as_ref().map(|r| r.state);
    matches!(state, Some(State::Open | State::Draft))
}

impl App {
    pub(super) fn hub(&mut self, ask: Ask) -> Task<Msg> {
        match ask {
            Ask::Looked(dir, n, found) => return self.request_found(&dir, n, found),
            Ask::Wrote(dir, n, words) => {
                if let Some(repo) = self.at(&dir)
                    && repo.hub.ends(n)
                {
                    repo.hub.wrote(words)
                }
                return Task::none();
            }
            Ask::Opened(dir, n, known) => return self.request_opened(&dir, n, known),
            Ask::Reported(dir, n, words) => {
                let here = self.git_place().as_ref() == Some(&dir);
                let awaited = self.at(&dir).is_some_and(|r| r.hub.ends(n));
                return match (awaited, here) {
                    (true, true) => self.add_to_message(&self.placed(&words)),
                    (true, false) => self.toast(Toast::error(
                        "Başka bir sohbet açıldığı için kontrol mesaja eklenmedi.",
                    )),
                    _ => Task::none(),
                };
            }
            Ask::Eye(act) => return self.eye(act),
            _ => {}
        }
        let Some(dir) = self.git_place() else {
            return Task::none();
        };
        let Some(hub) = self.at_hand(&dir).map(|repo| &mut repo.hub) else {
            return Task::none();
        };
        match ask {
            // An answer that nobody would hear of is not left alone.
            Ask::Look(_) if hub.does() == Some(Doing::Open) => {}
            Ask::Look(card) => {
                hub.wanted = card;
                return self.ask_github(dir);
            }
            Ask::Stop => hub.stop(),
            Ask::Dismiss => (hub.known, hub.trouble) = (None, None),
            Ask::Checks => hub.listed = !hub.listed,
            Ask::Write => return self.write_request(dir),
            Ask::Answer(true) => return self.open_request(dir),
            Ask::Answer(false) => {
                if hub.merging.take().is_some() {
                    return focus();
                }
                hub.shown = false;
                if hub.does() == Some(Doing::Write) {
                    hub.stop()
                }
                return focus();
            }
            Ask::Report(check) => return self.report_check(dir, check),
            typed => hub.typed(typed),
        }
        Task::none()
    }
    /// The way to GitHub from there. `writes`: something goes out.
    fn github_from(&self, dir: &Path, writes: bool) -> Result<Reach, String> {
        Ok(match is_far(dir) {
            true => Reach::There(self.wire(dir, writes)?),
            false => Reach::Here(self.forge.find.clone(), dir.to_owned()),
        })
    }
    fn ask_github(&mut self, dir: PathBuf) -> Task<Msg> {
        let reach = self.github_from(&dir, false);
        let Some(repo) = self.at(&dir) else {
            return Task::none();
        };
        let reach = match reach {
            Ok(reach) => reach,
            Err(why) => {
                repo.hub.trouble = Some(why);
                return Task::none();
            }
        };
        let (n, cancel) = repo.hub.begin(Doing::Look);
        let at = dir.clone();
        blocking(
            move || reach.look(&cancel),
            move |found| Ask::Looked(at.clone(), n, found).into(),
        )
    }
    fn request_found(&mut self, dir: &Path, n: u64, found: Result<Found, Trouble>) -> Task<Msg> {
        let hub = self.at(dir).map(|r| &mut r.hub);
        let Some(hub) = hub.and_then(|h| h.ends(n).then_some(h)) else {
            return Task::none();
        };
        let wanted = std::mem::take(&mut hub.wanted);
        let (known, brought) = match found {
            Ok(Found::Known(known, brought)) => (*known, brought),
            Ok(Found::Web(page)) => return self.update(Call::Webbed(page).into()),
            Err(why) => {
                hub.trouble = Some(why.words);
                return Task::none();
            }
        };
        let sent = known.spot.unsent.is_some();
        let (fresh, main) = (!open(&known), known.goal.main.clone());
        hub.learn(known);
        // One that is open already is what the press was for.
        if !(wanted && fresh && sent) {
            return self.eye_meets(dir);
        }
        match brought {
            Ok(brought) => {
                match &mut hub.card {
                    Some(card) => (card.brought, card.wrong) = (brought, None),
                    None => hub.card = Some(Card::new(brought, &main)),
                }
                hub.shown = true;
                layer::take(TITLE)
            }
            Err(why) => {
                hub.trouble = Some(why);
                Task::none()
            }
        }
    }
    fn write_request(&mut self, dir: PathBuf) -> Task<Msg> {
        let Some(by) = self.writer() else {
            return Task::none();
        };
        let (chat, provider) = (&self.current().chat, by.provider());
        let model = message::model(&self.library.catalog, chat, provider);
        let write = self.forge.write.clone();
        let wire = is_far(&dir).then(|| self.wire(&dir, true));
        let account = match is_far(&dir) {
            true => self.account_there(super::there::chat(&dir), by),
            false => self.account_for(by),
        };
        let hub = self.at(&dir).map(|r| &mut r.hub);
        let Some(hub) = hub.filter(|h| h.does().is_none()) else {
            return Task::none();
        };
        let Some(card) = &mut hub.card else {
            return Task::none();
        };
        card.wrong = None;
        let since = card.brought.since.clone();
        let wire = match wire.transpose() {
            Ok(wire) => wire,
            Err(why) => {
                card.wrong = Some(why);
                return Task::none();
            }
        };
        let (n, cancel) = hub.begin(Doing::Write);
        let at = dir.clone();
        let told = move |words| Ask::Wrote(at.clone(), n, words).into();
        if let Some(wire) = wire {
            // The commits are there, and so is the assistant that reads them.
            let ask = json!({
                "what":"introduce","provider":by.provider().bin(),"since":since,"account":account.to_string()
            });
            return blocking(move || wire.words(ask, &cancel), told);
        }
        let wish = Wish {
            dir,
            paths: vec![],
            parts: vec![],
            provider,
            account,
            model,
        };
        blocking(move || write(&wish, &since, &cancel), told)
    }
    fn open_request(&mut self, dir: PathBuf) -> Task<Msg> {
        let reach = self.github_from(&dir, true);
        let hub = self.at(&dir).map(|r| &mut r.hub);
        let Some(hub) = hub.filter(|h| h.does().is_none() && h.asks()) else {
            return Task::none();
        };
        let (Some(card), Some(known)) = (&mut hub.card, hub.known.clone()) else {
            return Task::none();
        };
        card.wrong = None;
        let reach = match reach {
            Ok(reach) => reach,
            Err(why) => {
                card.wrong = Some(why);
                return Task::none();
            }
        };
        let draft = Draft {
            title: card.title.clone(),
            text: card.text.text(),
            base: card.base.clone(),
            draft: card.draft,
        };
        let (n, cancel) = hub.begin(Doing::Open);
        let at = dir.clone();
        blocking(
            move || reach.create(&known, &draft, &cancel),
            move |known| Ask::Opened(at.clone(), n, known).into(),
        )
    }
    fn request_opened(
        &mut self,
        dir: &Path,
        n: u64,
        known: Result<Box<Known>, Trouble>,
    ) -> Task<Msg> {
        let hub = self.at(dir).map(|r| &mut r.hub);
        let Some(hub) = hub.and_then(|h| h.ends(n).then_some(h)) else {
            return Task::none();
        };
        match known {
            Ok(known) => {
                if known.request.is_none() {
                    hub.trouble = Some("Pull request açıldı ama durumu okunamadı.".into())
                }
                hub.learn(*known);
                (hub.card, hub.shown) = (None, false);
                Task::batch([focus(), self.eye_meets(dir)])
            }
            Err(why) => {
                match &mut hub.card {
                    Some(card) if hub.shown => card.wrong = Some(why.words),
                    _ => hub.trouble = Some(why.words),
                }
                Task::none()
            }
        }
    }
    fn report_check(&mut self, dir: PathBuf, check: usize) -> Task<Msg> {
        let reach = self.github_from(&dir, true);
        let hub = self.at(&dir).map(|r| &mut r.hub);
        let Some(hub) = hub.filter(|h| h.does().is_none()) else {
            return Task::none();
        };
        let reach = match reach {
            Ok(reach) => reach,
            Err(why) => return self.toast(Toast::error(why)),
        };
        let Some(known) = hub.known.clone() else {
            return Task::none();
        };
        let checks = known.request.as_ref().and_then(|r| r.checks.as_ref());
        let Some(one) = checks.and_then(|all| all.get(check)).cloned() else {
            return Task::none();
        };
        let (n, cancel) = hub.begin(Doing::Report(check));
        let at = dir.clone();
        blocking(
            move || reach.report(&known, &one, &cancel),
            move |words| Ask::Reported(at.clone(), n, words).into(),
        )
    }
}
impl Hub {
    /// Something in the card changes. While something is on its way it stays as it is.
    fn typed(&mut self, ask: Ask) {
        let free = self.work.is_none();
        let Some(card) = self.card.as_mut() else {
            return;
        };
        match ask {
            // Moving and choosing in the text is always fine.
            Ask::Text(action) if free || !action.is_edit() => card.text.perform(action),
            _ if !free => {}
            Ask::Title(title) => card.title = title,
            Ask::Base(base) => card.base = base,
            Ask::Draft => card.draft = !card.draft,
            Ask::Back => {
                if let Some((title, text)) = card.before.take() {
                    (card.title, card.text) = (title, Content::with_text(&text));
                    card.note.clear()
                }
            }
            _ => {}
        }
    }
    fn wrote(&mut self, words: Result<Suggestion, Failure>) {
        let Some(card) = &mut self.card else {
            return;
        };
        match words {
            Ok(new) => {
                // However many suggestions follow, the user's own words are the ones to go back to.
                let old = (std::mem::take(&mut card.title), card.text.text());
                card.before.get_or_insert(old);
                card.title = new.subject;
                card.text = Content::with_text(&new.body);
                card.note = new.note
            }
            Err(why) => card.wrong = Some(why.words),
        }
    }
}
impl Repo {
    /// Why nobody can be asked about a pull request.
    pub(super) fn no_request(&self) -> Option<&'static str> {
        let status = self.status.as_deref()?;
        if !self.tied() {
            return Some("Uzak depo bağlı değil");
        }
        status.branch().is_none().then_some("Önce bir dal aç")
    }
}
#[cfg(feature = "visual-test")]
impl Hub {
    pub(super) fn settled(&self) -> bool {
        self.known.is_some() && self.work.is_none()
    }
}
#[cfg(all(test, unix))]
impl Hub {
    pub(super) fn typed_title(&self) -> &str {
        self.card.as_ref().map_or("", |card| &card.title)
    }
}
