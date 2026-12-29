//! A commit message by the user's assistant, when somebody asks for one. Its words only go
//! into a field that the user still reads, and never over something that was typed.
use super::{Call, Repo, save::MESSAGE, there::is_far};
use crate::{
    app::{App, Msg, Page, blocking},
    probes::State,
    toast::Toast,
    view::short_name,
};
use huddlemux_core::{
    connection::Connection,
    git::{
        message::{self, Failure, Request, Suggestion},
        write::Part,
    },
};
use iced::{
    Task,
    futures::channel::mpsc::unbounded,
    widget::{operation, text_editor::Content},
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

mod form;

const LOST: &str = "Mesaj yazımı beklenmedik şekilde kesildi. Tekrar dene.";
/// Those that can write without any tool.
const BOTH: [Connection; 2] = [Connection::Codex, Connection::Claude];

type Write = dyn Fn(&Request, &Arc<AtomicBool>) -> Result<Suggestion, Failure> + Send + Sync;
/// What all folders share.
pub struct Scribe {
    /// Blocks until the message is there.
    pub(super) write: Arc<Write>,
    /// The assistant that could not do it the last time.
    pub(super) unable: Option<Connection>,
}
impl Default for Scribe {
    fn default() -> Self {
        // No test and no picture may reach a real program.
        #[cfg(any(test, feature = "visual-test"))]
        let write = |_: &Request, _: &Arc<AtomicBool>| Err(LOST.to_owned().into());
        #[cfg(not(any(test, feature = "visual-test")))]
        let write = message::suggest;
        Self {
            write: Arc::new(write),
            unable: None,
        }
    }
}

/// What a click in this part of the form asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pen {
    Write,
    Stop,
    /// Takes the suggestion into the field.
    Take,
    /// Puts back what stood there before.
    Back,
    /// Puts the suggestion away.
    Close,
    /// The failure was read.
    Dismiss,
}

/// What goes on in this part of the form, for one folder.
#[derive(Default)]
pub struct Desk {
    /// Tells the tries of a folder apart.
    tries: u64,
    pub(super) work: Option<Work>,
    pub(super) draft: Option<Draft>,
    /// Why there is no message.
    pub(super) failure: Option<String>,
}
/// An assistant writes.
pub struct Work {
    pub by: Connection,
    pub since: Instant,
    pub stopping: bool,
    /// The files the message will be about.
    pub paths: Vec<String>,
    /// Those of which only some blocks go in.
    parts: Vec<Part>,
    cancel: Arc<AtomicBool>,
    /// Closes when the thread has ended.
    over: mpsc::Receiver<()>,
}
/// What an assistant wrote.
pub struct Draft {
    /// The try it came from.
    n: u64,
    pub by: Connection,
    pub text: String,
    pub note: String,
    pub paths: Vec<String>,
    parts: Vec<Part>,
    pub stamp: u64,
    /// The files are not as they were.
    pub moved: bool,
    /// What stood in the field before. None while the suggestion only stands beside it.
    pub before: Option<String>,
    /// That was the user's own text. It stays the one to go back to, however many suggestions
    /// follow.
    own: bool,
}

impl Work {
    /// The thread is started by `start`.
    pub fn new(by: Connection, paths: Vec<String>, over: mpsc::Receiver<()>) -> Self {
        Self {
            by,
            since: Instant::now(),
            stopping: false,
            paths,
            parts: vec![],
            cancel: Default::default(),
            over,
        }
    }
    fn stop(&mut self) {
        self.stopping = true;
        self.cancel.store(true, Ordering::Relaxed)
    }
}
impl Desk {
    pub fn busy(&self) -> bool {
        self.work.is_some()
    }
    /// Nobody waits for the message any more. What still comes is thrown away.
    pub fn stop(&mut self) {
        if let Some(work) = &mut self.work {
            work.stop()
        }
    }
    /// Ends the work and gives what tells when it has ended.
    pub fn end(&mut self) -> Option<mpsc::Receiver<()>> {
        let mut work = self.work.take()?;
        work.stop();
        Some(work.over)
    }
    /// The files are committed, so there is nothing left to say about them.
    pub fn clear(&mut self) {
        self.draft = None;
        self.failure = None
    }
    /// From the first letter on the text in the field is the user's own.
    pub fn typed(&mut self) {
        self.draft = self.draft.take().filter(|d| d.before.is_none())
    }
}

/// Starts the work. The answer comes in any case, also when the thread dies or never began.
fn start(n: u64, by: Connection, request: Request, write: Arc<Write>) -> (Work, Task<Msg>) {
    let (alive, over) = mpsc::channel::<()>();
    let (tx, rx) = unbounded();
    let mut work = Work::new(by, request.paths.clone(), over);
    work.parts = request.parts.clone();
    let cancel = work.cancel.clone();
    let dir = request.dir.clone();
    let lost = Call::Written(dir.clone(), n, Err(LOST.to_owned().into()));
    let run = move || {
        let _alive = alive;
        let result = write(&request, &cancel);
        let _ = tx.unbounded_send(Call::Written(dir, n, result));
    };
    let _ = thread::Builder::new().name("message".into()).spawn(run);
    let task = Task::run(rx, Msg::Repo).chain(Task::done(lost.into()));
    (work, task)
}

impl Repo {
    /// Fills an empty field, or one that still holds an older suggestion as it came. Beside
    /// anything else the new one waits for a click.
    fn receive(&mut self, n: u64, work: Work, new: Suggestion) {
        let text = self.message.text();
        let untouched = self.desk.draft.take().filter(|d| d.before.is_some());
        let free = text.trim().is_empty() || untouched.is_some();
        let mut draft = Draft {
            n,
            by: work.by,
            text: new.text(),
            note: new.note,
            paths: work.paths,
            parts: work.parts,
            stamp: new.stamp,
            moved: false,
            before: None,
            own: false,
        };
        if free {
            self.message = Content::with_text(&draft.text);
            let own = untouched.filter(|d| d.own).and_then(|d| d.before);
            draft.own = own.is_some();
            draft.before = own.or(Some(text))
        }
        self.desk.draft = Some(draft)
    }
    /// Swaps the suggestion and what stands in the field, in either direction.
    fn swap(&mut self, take: bool) {
        let Some(draft) = &mut self.desk.draft else {
            return;
        };
        match (take, draft.before.take()) {
            (true, None) => {
                let text = self.message.text();
                draft.own = !text.trim().is_empty();
                draft.before = Some(text);
                self.message = Content::with_text(&draft.text)
            }
            (false, Some(before)) => self.message = Content::with_text(&before),
            (_, before) => draft.before = before,
        }
    }
    /// The next commit is not the one that the suggestion is about.
    pub(super) fn stale(&self, draft: &Draft) -> bool {
        let same = self.chosen().map(|c| &c.path).eq(&draft.paths);
        draft.moved || !same || self.parts() != draft.parts
    }
}

impl App {
    /// The assistant that would write: that of the open chat, or else one that is installed.
    /// An assistant that answered before goes first, and one that just failed last.
    pub(super) fn writer(&self) -> Option<Connection> {
        let chat = &self.current().chat;
        if self.current().ssh.is_some() {
            return self.far_writer();
        }
        let (dir, probes) = (&chat.cwd, &self.diagnostics);
        // Until somebody looks for the program, the chat is reason enough to believe in it.
        if BOTH.contains(&chat.connection) && probes.state(chat.connection, dir) != State::Missing {
            return Some(chat.connection);
        }
        let works = |c: &Connection| {
            let refused = probes.proof(*c, dir).is_some_and(|p| p.found.is_err());
            probes.program(*c, dir).is_some() && !refused
        };
        let order = |c: &Connection| {
            let failed = self.scribe.unable == Some(*c);
            (failed, probes.proof(*c, dir).is_none())
        };
        BOTH.into_iter().filter(works).min_by_key(order)
    }
    /// The same on the computer of the chat, which says what is installed there.
    fn far_writer(&self) -> Option<Connection> {
        if self.far_locked().is_some() {
            return None;
        }
        let open = self.current().chat.connection;
        if BOTH.contains(&open) {
            return Some(open);
        }
        let known = self.ssh_link()?.providers.as_array()?;
        let there = |c: &Connection| {
            let own = known.iter().find(|p| p["bin"] == c.provider().bin());
            own.is_some_and(|p| p["installed"] == true)
        };
        let failed = |c: &Connection| self.scribe.unable == Some(*c);
        BOTH.into_iter().filter(there).min_by_key(failed)
    }
    /// Looks for the programs, when that of the open chat cannot write and nobody knows yet
    /// which others are here.
    pub(super) fn find_writer(&mut self) -> Task<Msg> {
        let chat = &self.current().chat;
        let searched = self.diagnostics.row(BOTH[0], &chat.cwd).is_some();
        if !self.git_shown() || BOTH.contains(&chat.connection) || searched {
            return Task::none();
        }
        self.scan_programs(false)
    }
    pub(super) fn pen(&mut self, dir: PathBuf, pen: Pen) -> Task<Msg> {
        if pen == Pen::Write {
            return self.ask_writer(dir);
        }
        let Some(repo) = self.at(&dir) else {
            return Task::none();
        };
        match pen {
            Pen::Stop => repo.desk.stop(),
            // While a commit runs, its message stays what it is.
            Pen::Take | Pen::Back if repo.run.is_none() => {
                repo.swap(pen == Pen::Take);
                return operation::focus(MESSAGE);
            }
            Pen::Close => repo.desk.draft = None,
            Pen::Dismiss => repo.desk.failure = None,
            _ => {}
        }
        Task::none()
    }
    fn ask_writer(&mut self, dir: PathBuf) -> Task<Msg> {
        let Some(by) = self.writer() else {
            return Task::none();
        };
        let (chat, provider) = (&self.current().chat, by.provider());
        let model = message::model(&self.library.catalog, chat, provider);
        let wire = is_far(&dir).then(|| self.wire(&dir, true)).transpose();
        let write = self.scribe.write.clone();
        let account = match is_far(&dir) {
            true => self.account_there(super::there::chat(&dir), by),
            false => self.account_for(by),
        };
        let ready = |r: &&mut Repo| !r.desk.busy() && r.blocked().is_none();
        let Some(repo) = self.at(&dir).filter(ready) else {
            return Task::none();
        };
        let write: Arc<Write> = match wire {
            Ok(None) => write,
            Ok(Some(wire)) => {
                let mut ask = super::deeds::files(repo);
                ask["what"] = json!("suggest");
                ask["provider"] = json!(provider.bin());
                ask["account"] = json!(account.to_string());
                Arc::new(move |_: &Request, cancel: &Arc<AtomicBool>| {
                    wire.words(ask.clone(), cancel)
                })
            }
            Err(why) => {
                repo.desk.failure = Some(why);
                return Task::none();
            }
        };
        let request = Request {
            dir,
            paths: repo.chosen().map(|c| c.path.clone()).collect(),
            parts: repo.parts(),
            provider,
            account,
            model,
        };
        repo.desk.tries += 1;
        repo.desk.failure = None;
        let (work, task) = start(repo.desk.tries, by, request, write);
        repo.desk.work = Some(work);
        task
    }
    pub(super) fn written(
        &mut self,
        dir: &Path,
        n: u64,
        result: Result<Suggestion, Failure>,
    ) -> Task<Msg> {
        let seen = self.repo_in_view(dir);
        let Some(repo) = self.at(dir).filter(|r| r.desk.tries == n) else {
            return Task::none();
        };
        let Some(work) = repo.desk.work.take().filter(|work| !work.stopping) else {
            return Task::none();
        };
        let by = work.by;
        let mut unable = None;
        let news = match result {
            Ok(new) => {
                repo.receive(n, work, new);
                Toast::new(format!("{} commit mesajını yazdı.", short_name(by)))
            }
            Err(failure) => {
                unable = failure.assistant.then_some(by);
                let toast = Toast::error(&failure.words);
                repo.desk.failure = Some(failure.words);
                toast
            }
        };
        let fine = repo.desk.failure.is_none();
        match unable {
            Some(_) => self.scribe.unable = unable,
            None if fine => self.scribe.unable = self.scribe.unable.filter(|c| *c != by),
            None => {}
        }
        // Somebody who went back to a chat hears of it there.
        let show = Call::GoIn(dir.to_owned(), Box::new(Msg::Page(Page::Git)));
        let news = (!seen).then(|| news.action("Göster", show.into()));
        let news = news.map_or_else(Task::none, |toast| self.toast(toast));
        // The files had time to change.
        Task::batch([news, self.look_anew(dir)])
    }
    /// Asks whether the files are still as the suggestion knows them.
    pub(super) fn restamp(&self, dir: &Path) -> Task<Msg> {
        let asked = self.repos.get(dir).and_then(|repo| {
            let draft = repo.desk.draft.as_ref()?;
            Some((draft.n, draft.paths.clone(), repo.status.clone()?))
        });
        let Some((n, paths, status)) = asked else {
            return Task::none();
        };
        let dir = dir.to_owned();
        blocking(
            move || message::stamp(&status, &paths),
            move |stamp| Call::Stamped(dir.clone(), n, stamp).into(),
        )
    }
    pub(super) fn stamped(&mut self, dir: &Path, n: u64, stamp: u64) {
        let draft = self.repos.get_mut(dir).and_then(|r| r.desk.draft.as_mut());
        if let Some(draft) = draft.filter(|d| d.n == n) {
            draft.moved = draft.stamp != stamp
        }
    }
}
