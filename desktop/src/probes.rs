//! Looks for the programs of the providers and asks them whether they work.
use crate::app::{App, Msg, blocking};
use huddlemux_core::{
    connection::Connection,
    discovery::{self, Candidate},
    system,
};
use iced::Task;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
/// How long the result of a search is good enough.
const FRESH: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    Scan,
    /// Looks again, and forgets a chosen program that is gone.
    Repair,
    Check,
    Sync(bool),
    Choose(PathBuf),
    Reset,
}
#[derive(Clone, Debug)]
pub struct Ticket {
    pub id: u64,
    pub connection: Connection,
    pub dir: PathBuf,
    pub action: Probe,
}
/// What a try to reach a provider found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// As the program writes it: "codex-cli 0.179.0".
    pub version: String,
    pub words: String,
}
/// The program that is used for a provider.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub exe: PathBuf,
    /// Where it was found, as the core names it.
    pub source: &'static str,
}
#[derive(Debug, Clone)]
pub struct ResultRow {
    pub ticket: Ticket,
    pub program: Option<Program>,
    /// Every place that was searched.
    pub places: Vec<Candidate>,
    /// The program that was chosen by hand is gone.
    pub stale: bool,
    /// None when the program was only looked for.
    pub status: Result<Option<Found>, String>,
}
/// How the last try ended, and with which program.
#[derive(Clone, Debug)]
pub struct Proof {
    exe: PathBuf,
    pub at: i64,
    pub found: Result<Found, String>,
}
/// What the row of a connection says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Looking,
    Missing,
    /// Installed, and nothing more is known.
    Here,
    Trying,
    Works,
    Broken,
}
#[derive(Default)]
pub struct Probes {
    results: HashMap<Connection, Arc<ResultRow>>,
    proofs: HashMap<Connection, Proof>,
    active: HashMap<Connection, Ticket>,
    seq: u64,
    /// The project that was searched for last, and when.
    last: Option<(PathBuf, Instant)>,
    pub detail: Option<Connection>,
    /// Whether the places that were searched are listed.
    pub places: bool,
}
impl Probes {
    pub fn pending(&self, c: Connection) -> bool {
        self.active.contains_key(&c)
    }
    /// The newest answer for this project.
    pub fn row(&self, c: Connection, dir: &Path) -> Option<&ResultRow> {
        let row = self.results.get(&c).filter(|r| r.ticket.dir == dir);
        row.map(Arc::as_ref)
    }
    pub fn program(&self, c: Connection, dir: &Path) -> Option<&Program> {
        self.row(c, dir)?.program.as_ref()
    }
    /// A program was found the last time somebody looked, in any project.
    pub fn installed(&self, c: Connection) -> bool {
        let row = self.results.get(&c);
        row.is_some_and(|row| row.program.is_some())
    }
    /// The first assistant that is installed, once all of them were looked for.
    pub fn first(&self) -> Option<Connection> {
        let looked = programs().all(|c| self.results.contains_key(&c));
        programs().find(|c| looked && self.installed(*c))
    }
    /// Why another program could not be taken.
    pub fn refused(&self, c: Connection, dir: &Path) -> Option<&str> {
        let row = self.row(c, dir)?;
        let changed = matches!(row.ticket.action, Probe::Choose(_) | Probe::Reset);
        let why = row.status.as_ref().err().filter(|_| changed);
        why.map(String::as_str)
    }
    /// How the program that is in use answered. An account is the same in
    /// every project.
    pub fn proof(&self, c: Connection, dir: &Path) -> Option<&Proof> {
        let exe = &self.program(c, dir)?.exe;
        self.proofs.get(&c).filter(|proof| proof.exe == *exe)
    }
    pub fn state(&self, c: Connection, dir: &Path) -> State {
        let tries = |t: &Ticket| matches!(t.action, Probe::Check | Probe::Sync(_));
        if self.active.get(&c).is_some_and(tries) {
            return State::Trying;
        }
        match (self.row(c, dir), self.program(c, dir)) {
            (None, _) => State::Looking,
            (_, None) => State::Missing,
            _ => match self.proof(c, dir).map(|p| &p.found) {
                None => State::Here,
                Some(Ok(_)) => State::Works,
                Some(Err(_)) => State::Broken,
            },
        }
    }
    fn request(&mut self, c: Connection, dir: PathBuf, action: Probe) -> Option<Ticket> {
        if self
            .active
            .get(&c)
            .is_some_and(|r| r.dir == dir && (r.action == action || action == Probe::Scan))
        {
            return None;
        }
        self.seq += 1;
        let ticket = Ticket {
            id: self.seq,
            dir,
            action,
            connection: c,
        };
        self.active.insert(c, ticket.clone());
        Some(ticket)
    }
    fn accept(&mut self, row: Arc<ResultRow>, cwd: &Path) -> bool {
        let t = &row.ticket;
        if !self.active.get(&t.connection).is_some_and(|r| r.id == t.id) {
            return false;
        }
        self.active.remove(&t.connection);
        if t.dir != cwd {
            return false;
        }
        if let (Probe::Check | Probe::Sync(_), Some(program)) = (&t.action, &row.program) {
            let found = match &row.status {
                Ok(Some(found)) => Some(Ok(found.clone())),
                Ok(None) => None,
                Err(why) => Some(Err(why.clone())),
            };
            if let Some(found) = found {
                let proof = Proof {
                    exe: program.exe.clone(),
                    at: huddlemux_core::time::now(),
                    found,
                };
                self.proofs.insert(t.connection, proof);
            }
        }
        self.results.insert(t.connection, row);
        true
    }
}
/// The connections that need a program on this computer.
pub fn programs() -> impl Iterator<Item = Connection> {
    Connection::ALL.iter().copied().filter(|c| !c.api())
}
/// Where a program is opened to ask it. Without a project that is the folder for chats
/// that belong to none, so that a sign-in can be looked at before anything was opened.
fn place(dir: &Path) -> Result<PathBuf, String> {
    if !dir.as_os_str().is_empty() {
        return Ok(dir.to_owned());
    }
    let free = crate::free::dir().ok_or("Huddlemux klasörü bulunamadı.")?;
    huddlemux_core::system::private(&free).map_err(|e| e.to_string())?;
    Ok(free)
}
fn run(ticket: Ticket) -> Arc<ResultRow> {
    let c = ticket.connection;
    let p = c.provider();
    let dir = &ticket.dir;
    let result = match &ticket.action {
        Probe::Choose(path) => system::choose(p, path),
        Probe::Reset => system::reset(p),
        Probe::Repair => system::repair(p, dir).map(|_| ()),
        _ => Ok(()),
    };
    let report = discovery::discover(p, dir);
    let status = result.and_then(|_| {
        let spec = report.selected.as_ref().ok_or_else(|| report.message(p))?;
        if !matches!(ticket.action, Probe::Check | Probe::Sync(_)) {
            return Ok(None);
        }
        let place = place(dir)?;
        let found = crate::data::diagnose(c, place, &ticket.action)?;
        if discovery::resolve(p, dir)?.ne(spec) {
            return Err("Program bu sırada değişti. Yeniden dene.".into());
        }
        Ok(Some(found))
    });
    Arc::new(ResultRow {
        ticket,
        status,
        stale: report.stale,
        program: report.selected.map(|spec| Program {
            exe: spec.exe,
            source: spec.source,
        }),
        places: report.candidates,
    })
}
impl App {
    pub fn scan_programs(&mut self, force: bool) -> Task<Msg> {
        let dir = &self.current().chat.cwd;
        let last = self.diagnostics.last.as_ref();
        if !force && last.is_some_and(|(at, when)| at == dir && when.elapsed() < FRESH) {
            return Task::none();
        }
        self.diagnostics.last = Some((dir.clone(), Instant::now()));
        self.probe_all(Probe::Scan)
    }
    /// Asks every program that is installed.
    pub fn ask_programs(&mut self) -> Task<Msg> {
        let dir = self.current().chat.cwd.clone();
        let here = |c: &Connection| self.diagnostics.program(*c, &dir).is_some();
        let here: Vec<_> = programs().filter(here).collect();
        Task::batch(here.into_iter().map(|c| self.probe(c, Probe::Check)))
    }
    pub fn probe_all(&mut self, action: Probe) -> Task<Msg> {
        Task::batch(programs().map(|c| self.probe(c, action.clone())))
    }
    pub fn probe(&mut self, c: Connection, a: Probe) -> Task<Msg> {
        let dir = self.current().chat.cwd.clone();
        let Some(ticket) = self.diagnostics.request(c, dir, a) else {
            return Task::none();
        };
        blocking(move || run(ticket), Msg::Checked)
    }
    pub fn accept_probe(&mut self, row: Arc<ResultRow>) -> bool {
        let dir = self.current().chat.cwd.clone();
        self.diagnostics.accept(row, &dir)
    }
}
/// What a search and a check could have found, for pictures and tests.
#[cfg(any(test, feature = "visual-test"))]
impl Probes {
    /// Nothing was found.
    pub fn none(dir: &Path) -> Self {
        let mut probes = Self::sample(dir, 0);
        probes.proofs.clear();
        for row in probes.results.values_mut().filter_map(Arc::get_mut) {
            (row.program, row.status) = (None, Err(String::new()))
        }
        probes
    }
    pub fn sample(dir: &Path, now: i64) -> Self {
        use huddlemux_core::connection::Profile;
        let mut probes = Self::default();
        let mut put = |c: Connection, exe: Option<&str>, found: Option<Result<Found, String>>| {
            let source = if c == Connection::Claude {
                "user"
            } else {
                "PATH"
            };
            let exe = exe.map(PathBuf::from);
            let place = |path: PathBuf, source, reason| Candidate {
                path,
                source,
                reason,
            };
            let bin = c.provider().bin();
            let missing = "missing_or_not_executable";
            let tried = ["/usr/local/bin", "/usr/bin", "/opt/homebrew/bin"];
            let tried = tried.map(|d| place(Path::new(d).join(bin), "system", missing));
            let used = exe.iter().map(|exe| place(exe.clone(), source, "ok"));
            let places = used.chain(tried).collect();
            if let (Some(exe), Some(found)) = (&exe, found) {
                let proof = Proof {
                    exe: exe.clone(),
                    at: now - 190,
                    found,
                };
                probes.proofs.insert(c, proof);
            }
            let ticket = Ticket {
                id: 0,
                connection: c,
                dir: dir.to_owned(),
                action: Probe::Scan,
            };
            let row = ResultRow {
                ticket,
                status: exe.as_ref().map(|_| None).ok_or_else(String::new),
                program: exe.map(|exe| Program { exe, source }),
                places,
                stale: false,
            };
            probes.results.insert(c, Arc::new(row));
        };
        let found = Found {
            version: "codex-cli 0.179.0".into(),
            words: "Abonelik girişi doğrulandı.".into(),
        };
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let refused = "Giriş gerekiyor. Terminalde agy yazıp giriş yap.".to_owned();
        put(
            Connection::Codex,
            Some("/opt/homebrew/bin/codex"),
            Some(Ok(found)),
        );
        put(
            Connection::Claude,
            Some("/Users/deniz/.local/bin/claude"),
            None,
        );
        put(agy, Some("/opt/homebrew/bin/agy"), Some(Err(refused)));
        put(Connection::LocalAcp(Profile::OpenCode), None, None);
        put(Connection::LocalAcp(Profile::Copilot), None, None);
        probes
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const DIR: &str = "test";

    fn answer(
        ticket: Ticket,
        exe: Option<&str>,
        status: Result<Option<Found>, String>,
    ) -> Arc<ResultRow> {
        Arc::new(ResultRow {
            ticket,
            program: exe.map(|exe| Program {
                exe: exe.into(),
                source: "PATH",
            }),
            places: Vec::new(),
            stale: false,
            status,
        })
    }
    fn found() -> Found {
        Found {
            version: "codex-cli 1.0".into(),
            words: "ok".into(),
        }
    }
    #[test]
    fn stale_scan_cannot_override_selection() {
        let mut p = Probes::default();
        let (c, dir) = (Connection::Codex, PathBuf::from(DIR));
        let old = p.request(c, dir.clone(), Probe::Scan).unwrap();
        assert!(p.request(c, dir.clone(), Probe::Scan).is_none());
        let ticket = p.request(c, dir.clone(), Probe::Reset).unwrap();
        assert!(p.accept(answer(ticket, Some("new"), Ok(None)), &dir));
        assert!(!p.accept(answer(old, Some("old"), Ok(None)), &dir));
        assert_eq!(p.program(c, &dir).unwrap().exe, Path::new("new"));
    }
    #[test]
    fn a_check_holds_for_its_program_in_every_project() {
        let mut p = Probes::default();
        let c = Connection::Codex;
        let (dir, other) = (PathBuf::from(DIR), PathBuf::from("other"));
        assert_eq!(p.state(c, &dir), State::Looking);
        let take = |p: &mut Probes, dir: &PathBuf, action, exe, status| {
            let ticket = p.request(c, dir.clone(), action).unwrap();
            let state = p.state(c, dir);
            assert!(p.accept(answer(ticket, exe, status), dir));
            (state, p.state(c, dir))
        };
        let one = Some("one");
        assert_eq!(
            take(&mut p, &dir, Probe::Scan, None, Err("yok".into())),
            (State::Looking, State::Missing)
        );
        // "Kurulu değil" says it already.
        assert_eq!(p.refused(c, &dir), None);
        assert_eq!(
            take(&mut p, &dir, Probe::Scan, one, Ok(None)),
            (State::Missing, State::Here)
        );
        assert_eq!(
            take(&mut p, &dir, Probe::Check, one, Ok(Some(found()))),
            (State::Trying, State::Works)
        );
        // Looking again tells nothing about the account, and the account is
        // the same in another project.
        assert_eq!(
            take(&mut p, &dir, Probe::Scan, one, Ok(None)),
            (State::Works, State::Works)
        );
        assert_eq!(
            take(&mut p, &other, Probe::Scan, one, Ok(None)),
            (State::Looking, State::Works)
        );
        assert_eq!(
            take(&mut p, &other, Probe::Check, one, Err("giriş yok".into())),
            (State::Trying, State::Broken)
        );
        // Another program has not been asked yet.
        assert_eq!(
            take(&mut p, &other, Probe::Scan, Some("two"), Ok(None)),
            (State::Broken, State::Here)
        );
    }
    #[test]
    fn a_program_that_cannot_be_taken_is_told_until_the_next_search() {
        let mut p = Probes::default();
        let (c, dir) = (Connection::Claude, PathBuf::from(DIR));
        let choose = Probe::Choose("notes.txt".into());
        let ticket = p.request(c, dir.clone(), choose).unwrap();
        assert!(p.accept(answer(ticket, Some("one"), Err("olmaz".into())), &dir));
        assert_eq!(p.refused(c, &dir), Some("olmaz"));
        assert_eq!(p.state(c, &dir), State::Here);
        let ticket = p.request(c, dir.clone(), Probe::Repair).unwrap();
        assert!(p.accept(answer(ticket, Some("one"), Ok(None)), &dir));
        assert_eq!(p.refused(c, &dir), None);
    }
    #[test]
    fn another_project_is_searched_at_once() {
        let (mut a, _) = App::new();
        let _ = a.scan_programs(false);
        let asked = |a: &App| a.diagnostics.active[&Connection::Codex].clone();
        let first = asked(&a);
        // Nothing has changed, and the last search is new.
        a.diagnostics.active.clear();
        let _ = a.scan_programs(false);
        assert!(a.diagnostics.active.is_empty());
        let other = std::env::temp_dir();
        assert_ne!(first.dir, other);
        a.tab().chat.cwd = other.clone();
        let _ = a.scan_programs(false);
        assert_eq!(asked(&a).dir, other);
    }
}
