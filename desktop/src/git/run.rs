//! What takes a while: Git works on a thread of its own and tells how far it
//! has come. Hooks of the project can keep it busy for minutes.
use super::{
    Call, Pane, Side,
    card::Plan,
    solve::Solve,
    there::{There, is_far},
    throw::Bin,
};
use crate::{
    app::{App, Msg, Page},
    toast::Toast,
    touched::Records,
};
use huddlemux_core::{
    git::{
        self,
        branch::Switch,
        write::{
            Aside, Commit, Connect, Done, Failure, Fetch, Finish, GiveUp, Part, Phase, Pull, Step,
        },
    },
    time,
};
use iced::{Task, futures::channel::mpsc::unbounded, widget::text_editor::Content};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// How long good news stays. A failure stays until it was read.
const GOOD: Duration = Duration::from_secs(10);
/// The end of an output that goes into a message.
const TOLD: usize = 6000;
const LOST: &str = "Git işlemi beklenmedik şekilde kesildi. Listeye bakıp tekrar dene.";
/// The core tells what to type. The page has a button for it.
const REDO: &str = " /redo ile yeniden uygula.";
const REBASE: &str = " Terminalde git pull --rebase ile birleştir.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Commit,
    Push,
    Pull,
    Fetch,
    /// To a remote repository.
    Tie,
    /// Commits of another branch come into the open one.
    Merge,
    /// The main branch moves on to the open one.
    Land,
    Switch,
    Start,
    /// A merge or the like that had stopped.
    Finish,
    Quit,
    /// Changes go back to the last commit, and come again.
    Throw,
    Restore,
    /// They go aside, come back from there, or are deleted there.
    Aside,
    Return,
    Forget,
    /// A typed command. It does not run here.
    Other,
}
impl What {
    /// What goes on before the first step was told.
    fn begins(self) -> &'static str {
        match self {
            Self::Commit => "Dosyalar hazırlanıyor",
            Self::Push => "Commit’ler gönderiliyor",
            Self::Pull | Self::Fetch | Self::Tie => "Uzak depoya soruluyor",
            Self::Merge | Self::Land => "Dallar birleştiriliyor",
            Self::Switch => "Dal değiştiriliyor",
            Self::Start => "Depo başlatılıyor",
            Self::Finish => "Yarım kalan işlem sürdürülüyor",
            Self::Quit => "Eski haline dönülüyor",
            Self::Throw => "Değişiklikler atılıyor",
            Self::Restore | Self::Return => "Değişiklikler geri getiriliyor",
            Self::Aside => "Değişiklikler kenara konuyor",
            Self::Forget => "Kenardakiler siliniyor",
            Self::Other => "Git çalışıyor",
        }
    }
    /// The failure in the words of a message.
    fn failed(self) -> &'static str {
        match self {
            Self::Commit => "Commit oluşturulamadı.",
            Self::Push => "Commit’ler gönderilemedi.",
            Self::Pull => "Uzaktaki yenilikler alınamadı.",
            Self::Fetch => "Uzak depo denetlenemedi.",
            Self::Tie => "Uzak depo bağlanamadı.",
            Self::Merge => "Öbür daldaki commit’ler bu dala alınamadı.",
            Self::Land => "Dal ana dala birleştirilemedi.",
            Self::Switch => "Dal değiştirilemedi.",
            Self::Start => "Git deposu başlatılamadı.",
            Self::Finish => "Yarım kalan işlem sürdürülemedi.",
            Self::Quit => "Yarım kalan işlem iptal edilemedi.",
            Self::Throw => "Değişiklikler atılamadı.",
            Self::Restore | Self::Return => "Değişiklikler geri getirilemedi.",
            Self::Aside => "Değişiklikler kenara konamadı.",
            Self::Forget => "Kenardaki değişiklikler silinemedi.",
            Self::Other => "Git işlemi tamamlanamadı.",
        }
    }
}

pub enum Errand {
    Commit {
        review: Option<String>,
        message: String,
        paths: Vec<String>,
        /// Those of which only some blocks go in.
        parts: Vec<Part>,
        branch: Option<String>,
        /// The branch that the page shows. Empty: it shows that none is open.
        on: Option<String>,
        /// It takes the place of the last one, which has this id.
        amend: Option<String>,
    },
    /// Shown to the user before.
    Plan(Plan),
    Pull,
    Fetch,
    /// This address was typed.
    Tie(String),
    Switch {
        name: String,
        create: bool,
    },
    Start,
    Finish,
    /// Shown to the user before.
    Quit(Box<GiveUp>),
    /// What was thrown away last comes again.
    Restore(Bin, Records),
    /// So does what lies aside.
    Return(Box<Aside>),
    /// Whatever it is, another computer does it.
    There(There),
}
impl Errand {
    pub(super) fn what(&self) -> What {
        match self {
            Self::Commit { .. } => What::Commit,
            Self::Plan(plan) => plan.what(),
            Self::Pull => What::Pull,
            Self::Fetch => What::Fetch,
            Self::Tie(_) => What::Tie,
            Self::Switch { .. } => What::Switch,
            Self::Start => What::Start,
            Self::Finish => What::Finish,
            Self::Quit(_) => What::Quit,
            Self::Restore(..) => What::Restore,
            Self::Return(_) => What::Return,
            Self::There(there) => there.what,
        }
    }
    fn run(
        self,
        dir: &Path,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> Result<Done, Failure> {
        let quiet = |message| Done::new(message, "");
        match self {
            Self::Commit {
                review,
                message,
                paths,
                parts,
                on,
                amend: Some(oid),
                ..
            } => Commit::amend(dir, &oid, &message, &paths)?
                .on(on.as_deref())?
                .with(&parts)?
                .run_reviewed(review.as_deref(), report, cancel),
            Self::Commit {
                review,
                message,
                paths,
                parts,
                branch,
                on,
                ..
            } => Commit::prepare(dir, &message, &paths, branch.as_deref())?
                .on(on.as_deref())?
                .with(&parts)?
                .run_reviewed(review.as_deref(), report, cancel),
            Self::Plan(plan) => plan.run(report, cancel),
            Self::Pull => Pull::prepare(dir)?.run(report, cancel),
            Self::Fetch => Fetch::prepare(dir)?.run(report, cancel),
            Self::Tie(address) => Connect::prepare(dir, &address)?.run(report, cancel),
            Self::Switch { name, create } => {
                Ok(quiet(Switch::prepare(dir, &name, create)?.apply()?))
            }
            Self::Start => Ok(quiet(git::start(dir)?)),
            Self::Finish => Finish::prepare(dir)?.run(report, cancel),
            Self::Quit(quit) => quit.run(report, cancel),
            Self::Restore(bin, records) => bin.bring_back(&records),
            Self::Return(aside) => aside.run(report, cancel),
            Self::There(there) => there.run(report, cancel),
        }
    }
}

/// Something that goes on in a folder.
pub struct Run {
    pub what: What,
    pub step: Option<Step>,
    pub since: Instant,
    /// Sending the commit comes next.
    pub send: bool,
    /// The message and the new branch as they were typed.
    pub typed: (String, Option<String>),
    /// The main branch that moves, and the folder that has it open.
    pub lands: Option<(String, Option<PathBuf>)>,
    /// The branch that opens.
    pub to: Option<String>,
    pub stopping: bool,
    cancel: Arc<AtomicBool>,
    /// Closes when the thread has ended.
    pub over: mpsc::Receiver<()>,
}
impl Run {
    /// The thread is started by `start`.
    pub fn new(what: What, send: bool, over: mpsc::Receiver<()>) -> Self {
        Self {
            what,
            step: None,
            since: Instant::now(),
            send,
            typed: Default::default(),
            lands: None,
            to: None,
            stopping: false,
            cancel: Default::default(),
            over,
        }
    }
    pub fn stop(&mut self) {
        self.stopping = true;
        self.cancel.store(true, Ordering::Relaxed)
    }
    /// A switch cannot be stopped halfway, and neither can the files of a
    /// pull: half of them would be old.
    pub fn stops(&self) -> bool {
        use What::*;
        let bound = matches!(
            self.what,
            Switch | Start | Quit | Throw | Restore | Aside | Return | Forget
        );
        let writes = self.step.as_ref().is_some_and(|s| s.phase == Phase::Update);
        !bound && !writes && !self.stopping
    }
    pub fn title(&self) -> String {
        if self.stopping {
            return "Durduruluyor…".into();
        }
        let phase = self.step.as_ref().map(|s| s.phase.label());
        format!("{}…", phase.unwrap_or_else(|| self.what.begins().into()))
    }
    /// The last line that was printed.
    pub fn line(&self) -> &str {
        self.step.as_ref().map_or("", |s| &s.line)
    }
}

/// How the last run ended.
pub struct Last {
    pub what: What,
    pub words: String,
    /// The end of what Git and the hooks printed. Untrusted.
    pub output: String,
    pub failed: bool,
    /// A block was taken back and can be put in again.
    pub redo: bool,
    /// Where a pull request starts.
    pub page: Option<String>,
    /// The step after it, as a button.
    pub then: Option<(String, Msg)>,
    pub(super) at: Instant,
}
impl Last {
    pub fn new(what: What, result: Result<Done, Failure>) -> Self {
        let failed = result.is_err();
        let (words, output) = match result {
            Ok(done) => (done.message, done.output),
            Err(failure) => (failure.message, failure.output),
        };
        let undone = words.strip_suffix(REDO).filter(|_| !failed);
        let short = undone.or(words.strip_suffix(REBASE));
        Self {
            what,
            redo: undone.is_some(),
            words: short.unwrap_or(&words).to_owned(),
            output,
            failed,
            page: None,
            then: None,
            at: Instant::now(),
        }
    }
    /// It leaves by itself.
    pub fn fades(&self) -> bool {
        !self.failed
    }
    pub fn over(&self) -> bool {
        // What can be clicked needs reading and reaching.
        let acts = self.redo || self.page.is_some() || self.then.is_some();
        let shown = if acts { GOOD * 3 } else { GOOD };
        self.fades() && self.at.elapsed() >= shown
    }
    /// The same for somebody who does not see the page of this folder. Another chat can be
    /// in view when they press.
    pub fn toast(&self, dir: &Path) -> Toast {
        let there = |msg| Call::GoIn(dir.to_owned(), Box::new(msg)).into();
        match (self.failed, self.redo) {
            (true, _) => Toast::error(&self.words).action("Göster", there(Msg::Page(Page::Git))),
            (_, true) => {
                let again = there(Msg::Work("/redo".into()));
                Toast::new(&self.words).action("Yeniden uygula", again)
            }
            _ if self.what == What::Throw => {
                let back = Call::RestoreIn(dir.to_owned()).into();
                Toast::new(&self.words).action("Geri al", back)
            }
            _ => Toast::new(&self.words),
        }
    }
    /// What went wrong, as a message to an assistant.
    pub fn plea(&self) -> String {
        let mut text = format!("{} {}", self.what.failed(), self.words.trim());
        let output = self.output.trim();
        if !output.is_empty() {
            let mut start = output.len().saturating_sub(TOLD);
            while !output.is_char_boundary(start) {
                start += 1
            }
            text.push_str("\n\n");
            text.push_str(&crate::lang::say("Çıktısı:"));
            text.push('\n');
            text.push_str(&super::sheet::fenced("text", &output[start..]));
        }
        text.push_str("\n\n");
        text.push_str(&crate::lang::say(
            "Nedenini bul ve düzelt. Commit oluşturma, gönderme de yapma; ikisini ben yaparım.",
        ));
        text
    }
}

/// Starts the work. The task tells its steps and its end.
fn start(dir: PathBuf, n: u64, errand: Errand, send: bool) -> (Run, Task<Msg>) {
    let (alive, over) = mpsc::channel::<()>();
    let (tx, rx) = unbounded();
    let run = Run::new(errand.what(), send, over);
    let cancel = run.cancel.clone();
    let last = Call::Over(dir.clone(), n);
    let work = move || {
        let _alive = alive;
        let mut report = |step| {
            let _ = tx.unbounded_send(Call::Told(dir.clone(), n, step));
        };
        let result = errand.run(&dir, &mut report, &cancel);
        let _ = tx.unbounded_send(Call::Ended(dir, n, result));
    };
    // Without a thread the channel closes at once, and so does the run.
    let _ = thread::Builder::new().name("git".into()).spawn(work);
    let task = Task::run(rx, Msg::Repo).chain(Task::done(last.into()));
    (run, task)
}

impl App {
    /// Something on the page changes with time alone.
    pub(crate) fn git_ticks(&self) -> bool {
        let moves = |r: &super::Repo| {
            r.run.is_some() || r.desk.busy() || r.last.as_ref().is_some_and(Last::fades)
        };
        self.page == Page::Git && self.shown_repo().is_some_and(moves)
    }
    /// What Git would leave half done if Ortak ended now.
    pub(crate) fn git_work(&self) -> impl Iterator<Item = &'static str> {
        let tabs = self.tabs.iter();
        let far = tabs.flat_map(|t| std::iter::once(&t.far).chain(t.far_parked.values()));
        let runs = self.repos.values().chain(far);
        let runs = runs.filter_map(|r| r.run.as_ref());
        let work = runs.map(|run| run.what).filter(|w| *w != What::Fetch);
        work.map(What::begins)
    }
    pub(super) fn running(&mut self, dir: &Path, n: u64) -> Option<&mut Run> {
        let repo = self.at(dir).filter(|r| r.runs == n)?;
        repo.run.as_mut()
    }
    pub(super) fn set_off(&mut self, dir: PathBuf, errand: Errand, send: bool) -> Task<Msg> {
        let Some(repo) = self.at_hand(&dir).filter(|r| r.run.is_none()) else {
            return Task::none();
        };
        repo.runs += 1;
        repo.last = None;
        if repo.side == Side::Output {
            repo.turn(Side::Nothing);
        }
        let lands = match &errand {
            Errand::Plan(plan) => plan.lands(),
            _ => None,
        };
        let to = match &errand {
            Errand::Switch {
                name,
                create: false,
            } => Some(name.clone()),
            _ => None,
        };
        let (mut run, task) = start(dir, repo.runs, errand, send);
        (run.lands, run.to) = (lands, to);
        run.typed = (repo.message.text(), repo.branch.clone());
        repo.run = Some(run);
        task
    }
    pub(super) fn over(&mut self, dir: &Path, n: u64) -> Task<Msg> {
        match self.running(dir, n) {
            Some(_) => self.ended(dir, n, Err(LOST.into())),
            None => Task::none(),
        }
    }
    pub(super) fn ended(&mut self, dir: &Path, n: u64, result: Result<Done, Failure>) -> Task<Msg> {
        let seen = self.repo_in_view(dir);
        let wide = self.git_wide();
        let Some(repo) = self.at(dir).filter(|r| r.runs == n) else {
            return Task::none();
        };
        let Some(run) = repo.run.take() else {
            return Task::none();
        };
        let fine = result.is_ok();
        let halted = result.as_ref().is_ok_and(|done| done.halted);
        // The reason stands in what a hook printed.
        let reason = result.as_ref().is_err_and(|f| !f.output.is_empty());
        repo.say(run.what, result);
        // Somebody who went back to a chat hears of it there. With a remote
        // repository the line about the branch has the next step, so nothing
        // may stand in its place.
        // And nothing there tells of the copy that a conflict leaves aside.
        let tied = fine && run.what == What::Tie || halted && run.what == What::Return;
        let toast = repo.last.as_ref().filter(|_| !seen || tied);
        let toast = toast.map(|last| match halted {
            true => Toast::waiting(&last.words).action("Göster", Msg::Page(Page::Git)),
            false => last.toast(dir),
        });
        if fine {
            match run.what {
                What::Fetch | What::Pull => repo.asked = Some(time::now()),
                What::Tie => {
                    (repo.asked, repo.last) = (Some(time::now()), None);
                    repo.tie = Default::default()
                }
                What::Commit => {
                    // What was typed since is for the next one.
                    let (message, branch) = run.typed;
                    if repo.message.text() == message {
                        repo.message = Content::new()
                    }
                    if repo.amend.is_some() {
                        repo.mended()
                    }
                    if repo.branch == branch {
                        repo.branch = None
                    }
                    repo.desk.clear();
                    repo.split_done()
                }
                What::Throw => {
                    if let Some(last) = &mut repo.last {
                        last.then = Some(("Geri al".into(), Call::Restore.into()))
                    }
                }
                What::Finish | What::Quit | What::Merge | What::Return => {
                    // The next commit may have a conflict as well.
                    repo.solve = Solve::anew()
                }
                _ => {}
            }
            if halted {
                // The line about the branch says it, with the way on.
                repo.last = None
            }
        } else if reason && wide {
            repo.turn(Side::Output);
        }
        // A commit says whether it was sent.
        let past = repo.pane == Pane::Past || matches!(repo.side, Side::Commit(_));
        // Also after a failure: a hook may have changed files.
        let mut tasks = vec![self.look_anew(dir)];
        if fine && past && !is_far(dir) {
            tasks.push(self.read_past(dir.to_owned(), 0))
        }
        if fine && run.send {
            tasks.push(self.plan_push(dir.to_owned()))
        }
        if let Some(branch) = run.to.filter(|_| !fine) {
            tasks.push(Self::why_not(dir.to_owned(), branch))
        }
        if fine && run.what == What::Push {
            let at = dir.to_owned();
            let told = move |page| Call::Page(at.clone(), page);
            tasks.push(self.find_page(dir.to_owned(), told))
        }
        if let Some((main, home)) = run.lands.filter(|_| fine) {
            tasks.push(self.landed(dir, main, home))
        }
        if let Some(toast) = toast {
            tasks.push(self.toast(toast))
        }
        Task::batch(tasks)
    }
    /// Asks everything that runs to end and gives what tells when it has.
    pub(crate) fn stop_git(&mut self) -> Vec<mpsc::Receiver<()>> {
        self.forge.stop_eyes();
        let stop = |mut run: Run| {
            run.stop();
            run.over
        };
        let both = |r: &mut super::Repo| {
            r.hub.stop();
            [r.run.take().map(stop), r.desk.end()]
        };
        let far = self.tabs.iter_mut();
        let far = far.flat_map(|t| std::iter::once(&mut t.far).chain(t.far_parked.values_mut()));
        let all = self.repos.values_mut().chain(far).flat_map(both);
        all.flatten().collect()
    }
    /// What went wrong as a message for the assistant, which the user can
    /// still change.
    pub(super) fn hand_over(&mut self) -> Task<Msg> {
        let words = self.shown_repo().and_then(|repo| {
            let last = repo.last.as_ref();
            let last = last.filter(|l| l.failed && l.what != What::Other);
            let state = || super::state::plea(repo.status.as_ref()?);
            last.map(Last::plea).or_else(state)
        });
        match words {
            Some(words) => self.add_to_message(&self.placed(&words)),
            None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(output: &str) -> Last {
        let failure = Failure {
            message: "pre-commit hook’u işlemi durdurdu.".into(),
            output: output.into(),
        };
        Last::new(What::Commit, Err(failure))
    }

    #[test]
    fn good_news_leaves_and_a_failure_stays() {
        let mut last = Last::new(
            What::Other,
            Ok(Done::new(format!("Geri alındı.{REDO}"), "")),
        );
        assert_eq!((last.words.as_str(), last.redo), ("Geri alındı.", true));
        let apart = Err(format!("Dallar ayrışmış.{REBASE}").into());
        let bad = Last::new(What::Pull, apart);
        assert_eq!((bad.words.as_str(), bad.redo), ("Dallar ayrışmış.", false));
        assert!(last.fades() && !last.over());
        last.at -= GOOD;
        assert!(!last.over(), "there is a button to reach");
        last.at -= GOOD * 2;
        assert!(last.over());
        let mut bad = failure("");
        bad.at -= GOOD * 100;
        assert!(!bad.fades() && !bad.over());
    }

    #[test]
    fn an_assistant_gets_the_end_of_the_output_whole_and_fenced() {
        assert!(!failure("  \n").plea().contains("Çıktısı"));
        let long = format!("{}ışık\n```\nson satır", "ş".repeat(TOLD));
        let plea = failure(&long).plea();
        assert!(plea.starts_with("Commit oluşturulamadı. pre-commit"));
        assert!(plea.contains("\n````text\nş"), "{}", &plea[..200]);
        assert!(plea.contains("ışık\n```\nson satır\n````\n"));
        assert!(plea.len() < TOLD + 400);
    }

    #[test]
    fn what_writes_files_cannot_be_stopped_halfway() {
        let run = |what| Run::new(what, false, mpsc::channel().1);
        assert!(!run(What::Switch).stops() && !run(What::Start).stops());
        let mut pull = run(What::Pull);
        assert!(pull.stops());
        assert_eq!(pull.title(), "Uzak depoya soruluyor…");
        let step = |phase| Step {
            phase,
            line: "a.txt".into(),
        };
        pull.step = Some(step(Phase::Fetch));
        assert!(pull.stops() && pull.line() == "a.txt");
        pull.step = Some(step(Phase::Update));
        assert!(!pull.stops());
        let mut push = run(What::Push);
        push.stop();
        assert!(!push.stops() && push.cancel.load(Ordering::Relaxed));
        assert_eq!(push.title(), "Durduruluyor…");
    }
}
