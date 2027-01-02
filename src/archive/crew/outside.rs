//! Runs of `codex exec` that a step of the chat has started, most often through a script.
//! Codex keeps their logs among all others and does not say who began them. Two things
//! together tell: the run begins while the step goes on, and the step names its folder.
use super::*;
use crate::{
    accounts::Shelf,
    agents::Roster,
    archive::{Archive, follow::End, story},
    index::Index,
    model::safe_id,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, Mutex},
    thread,
};

mod named;

/// The clocks of two programs, and the moment that one needs to start.
const EARLY: i64 = 2;
const LATE: i64 = 15;
/// A command in the background gives its result at once and starts others later.
const BEHIND: i64 = 30 * 60;
/// A step of which no end is known. It may have waited long for a permission.
const OPEN: i64 = 2 * 60 * 60;
/// A log is listed a moment after it was begun.
const SETTLES: i64 = 60;
/// Steps that can still begin a run, and how much of each is kept.
const STEPS: usize = 64;
const WORDS: usize = 256 * 1024;
/// Runs that are older than that belong to no step that is looked for.
const PAST: i64 = 2 * time::DAY;
/// Windows of the chat that are looked through for the steps of earlier runs.
const REACH: usize = 64;
/// A shorter name of a folder stands in too many commands.
const NAME: usize = 3;
/// How often a chat of this program is looked after.
const PAUSE: Duration = Duration::from_secs(1);
/// They lie in no folder of the chat.
const NOWHERE: usize = usize::MAX;

/// A command that the assistant has given.
struct Step {
    id: String,
    words: String,
    from: i64,
    until: Option<i64>,
    behind: bool,
    /// Of the assistant itself. A sub-agent goes on with its own after the answer.
    own: bool,
}
impl Step {
    fn read(part: &Value<'_>, at: i64) -> Option<Self> {
        let (id, input) = (part["id"].text(), &part["input"]);
        let words = input["command"].text();
        let call = part["type"].text() == "tool_use" && !id.is_empty() && id.len() <= 256;
        let mut end = words.len().min(WORDS);
        while !words.is_char_boundary(end) {
            end -= 1
        }
        (call && !words.is_empty()).then(|| Self {
            id: id.into(),
            words: words[..end].to_lowercase(),
            from: at,
            until: None,
            behind: input["run_in_background"].yes(),
            own: true,
        })
    }
    fn over(&self) -> i64 {
        let until = self.until.unwrap_or(self.from + OPEN);
        until + if self.behind { BEHIND } else { LATE }
    }
    fn began(&self, run: &Begun) -> bool {
        (self.from - EARLY..=self.over()).contains(&run.at) && self.names(run)
    }
    fn names(&self, run: &Begun) -> bool {
        let name = run.cwd.file_name().map(|name| name.to_string_lossy());
        let name = name.unwrap_or_default().to_lowercase();
        // The folder of the chat itself is no sign: every command runs there.
        if run.here || name.chars().count() < NAME {
            let codex = word(&self.words, "codex");
            return codex.is_some_and(|at| word(&self.words[at..], "exec").is_some());
        }
        named::names(&self.words, &run.cwd, run.near)
    }
}
/// A name goes on with it.
fn part(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_')
}
/// Where the word ends. It is none when it is only a part of another one.
fn word(text: &str, word: &str) -> Option<usize> {
    text.match_indices(word).find_map(|(at, _)| {
        let end = at + word.len();
        let whole = !text[..at].ends_with(part) && !text[end..].starts_with(part);
        whole.then_some(end)
    })
}

/// A run, as the first record of its log tells of it.
pub(super) struct Begun {
    path: PathBuf,
    id: String,
    cwd: PathBuf,
    /// That is the folder of the chat.
    here: bool,
    /// It lies beside that one or below it.
    near: bool,
    at: i64,
}
impl Begun {
    /// `chat`: the real folder of the chat.
    fn read(path: &Path, row: &Value<'_>, chat: &Path) -> Option<Self> {
        let p = &row["payload"];
        let id = p["id"].text();
        let run = row["type"].text() == "session_meta"
            && p["originator"].text() == "codex_exec"
            && crate::parse::codex_parent(p, id).is_none();
        let at = time::parse(p["timestamp"].text()).or_else(|| chat::logged(row));
        let at = at.filter(|_| run && safe_id(id))?;
        let cwd = PathBuf::from(p["cwd"].text());
        let dir = real(&cwd);
        Some(Self {
            path: path.to_owned(),
            id: id.to_owned(),
            here: dir == chat,
            near: near(&dir, chat),
            cwd,
            at,
        })
    }
}
/// The same folder can have more than one name: behind a link, or as Windows writes it.
fn real(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_owned())
}

/// Beside the folder of the chat or below it. What lies deeper beside it counts too, unless
/// that is a whole disk.
fn near(dir: &Path, chat: &Path) -> bool {
    let beside = |above: &Path| {
        dir.parent() == Some(above) || above.parent().is_some() && dir.starts_with(above)
    };
    dir.starts_with(chat) || chat.parent().is_some_and(beside)
}

/// Finds the runs of one chat.
pub(super) struct Runs {
    /// The real folder of the chat.
    chat: PathBuf,
    /// The folder that holds one for each day.
    sessions: PathBuf,
    steps: VecDeque<Step>,
    listed: HashMap<PathBuf, SystemTime>,
    seen: HashSet<PathBuf>,
    /// The day of the last list.
    day: i64,
    /// Logs whose first record is still to be read.
    queue: Vec<PathBuf>,
    /// Runs that no step has named yet.
    strangers: Vec<Begun>,
}
impl Runs {
    /// None when there is no Codex here.
    pub(super) fn of(chat: &Path) -> Option<Self> {
        Some(Self {
            chat: real(chat),
            sessions: Shelf::here().ok()?.codex?.join("sessions"),
            steps: VecDeque::new(),
            listed: HashMap::new(),
            seen: HashSet::new(),
            day: 0,
            queue: Vec::new(),
            strangers: Vec::new(),
        })
    }
    /// A record of the chat, from its log or from the connection.
    pub(super) fn hear(&mut self, row: &Value<'_>, at: i64) {
        match row["type"].text() {
            "assistant" => {
                let own = row["parent_tool_use_id"].text().is_empty();
                for part in row["message"]["content"].items() {
                    let Some(mut step) = Step::read(part, at) else {
                        continue;
                    };
                    step.own = own;
                    if self.steps.iter().any(|known| known.id == step.id) {
                        continue;
                    }
                    if self.steps.len() == STEPS {
                        self.steps.pop_front();
                    }
                    self.steps.push_back(step)
                }
            }
            "user" => {
                for part in row["message"]["content"].items() {
                    let id = part["tool_use_id"].text();
                    let step = self.steps.iter_mut().find(|step| step.id == id);
                    if let Some(step) = step.filter(|_| part["type"].text() == "tool_result") {
                        step.until.get_or_insert(at);
                    }
                }
            }
            "result" => {
                for step in self.steps.iter_mut().filter(|step| step.own) {
                    step.until.get_or_insert(at);
                }
            }
            _ => {}
        }
    }
    /// The assistant is gone, and nobody will tell of the end of a step any more.
    fn rest(&mut self) {
        let now = time::now();
        for step in &mut self.steps {
            step.until.get_or_insert(now);
        }
    }
    /// The chat may wait for a step.
    pub(super) fn waits(&self) -> bool {
        self.steps.iter().any(|step| step.until.is_none())
    }
    /// The runs that the steps have begun since the last look. Without a step that could
    /// have begun one, nothing is asked of the disk.
    pub(super) fn look(&mut self) -> Vec<Begun> {
        let Some(oldest) = self.steps.iter().map(|step| step.from).min() else {
            return Vec::new();
        };
        let now = time::now();
        self.list(oldest - EARLY);
        let steps = &self.steps;
        let ours = |run: &mut Begun| steps.iter().any(|step| step.began(run));
        let found = self.strangers.extract_if(.., ours).collect();
        self.strangers.retain(|run| now - run.at < SETTLES);
        self.steps.retain(|step| now - step.over() < SETTLES);
        found
    }
    /// The runs of steps that the log of the chat tells of, back from this place. Steps that
    /// can still begin one are kept.
    pub(super) fn recall(&mut self, log: &mut Archive, mut end: u64) -> Vec<Begun> {
        let now = time::now();
        let written = log.file.metadata().and_then(|meta| meta.modified());
        if written.map_or(0, time::seconds) < now - PAST {
            return Vec::new();
        }
        self.list(now - PAST);
        let oldest = self.strangers.iter().map(|run| run.at).min();
        let oldest = oldest.unwrap_or(now);
        let (mut found, mut ends) = (Vec::new(), HashMap::new());
        'log: for _ in 0..REACH {
            let Ok((start, bytes)) = log.chunk(end) else {
                break;
            };
            let lines = bytes.rsplit(|&b| b == b'\n').filter(|line| speaks(line));
            for row in lines.filter_map(json::parse) {
                let Some(at) = chat::logged(&row) else {
                    continue;
                };
                let far = if self.strangers.is_empty() {
                    now
                } else {
                    oldest
                };
                if at < far - OPEN {
                    break 'log;
                }
                for part in row["message"]["content"].items() {
                    if part["type"].text() == "tool_result" {
                        ends.insert(part["tool_use_id"].text().to_owned(), at);
                    } else if let Some(mut step) = Step::read(part, at) {
                        step.until = ends.remove(&step.id);
                        let ours = |run: &mut Begun| step.began(run);
                        found.extend(self.strangers.extract_if(.., ours));
                        self.keep(step)
                    }
                }
            }
            if start == 0 {
                break;
            }
            end = start
        }
        found
    }
    /// Takes in a step that is older than the others.
    fn keep(&mut self, step: Step) {
        let known = self.steps.iter().any(|known| known.id == step.id);
        if !known && self.steps.len() < STEPS && step.over() > time::now() {
            self.steps.push_front(step)
        }
    }
    /// Reads who began the logs of today and yesterday that were written to since then.
    fn list(&mut self, since: i64) {
        let today = time::day(time::now());
        let folders = [today - 1, today].map(|date| {
            let (y, m, d) = time::civil(date);
            self.sessions.join(format!("{y:04}/{m:02}/{d:02}"))
        });
        if std::mem::replace(&mut self.day, today) != today {
            // A chat can stay open for weeks.
            let current = |path: &PathBuf| folders.iter().any(|dir| path.starts_with(dir));
            self.seen.retain(current)
        }
        folders.into_iter().for_each(|dir| self.enter(dir));
        for path in std::mem::take(&mut self.queue) {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.modified().map_or(0, time::seconds) < since {
                continue;
            }
            let Ok(line) = File::open(&path).and_then(|mut file| story::first(&mut file)) else {
                continue;
            };
            if (line.len() as u64) < WINDOW && !line.ends_with(b"\n") {
                self.queue.push(path)
            } else if let Some(run) =
                json::parse(&line).and_then(|row| Begun::read(&path, &row, &self.chat))
            {
                self.strangers.push(run)
            }
        }
    }
    fn enter(&mut self, folder: PathBuf) {
        let Some(stamp) = changed(&folder) else {
            return;
        };
        if self.listed.get(&folder) == Some(&stamp) {
            return;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            return;
        };
        if time::now() - time::seconds(stamp) > SETTLED {
            self.listed.insert(folder, stamp);
        }
        for entry in entries.flatten().take(KNOWN) {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "jsonl")
                && !self.seen.contains(&path)
                && self.seen.len() < KNOWN
            {
                self.seen.insert(path.clone());
                self.queue.push(path)
            }
        }
    }
}

impl Crew {
    /// For a chat that this program runs: its connection tells of the sub-agents of its own.
    fn apart(cwd: &Path) -> Option<Self> {
        Some(Self {
            cwd: cwd.to_owned(),
            codex: None,
            outside: Some(Runs::of(cwd)?),
            folders: Vec::new(),
            members: Vec::new(),
            places: HashMap::new(),
            pending: HashMap::new(),
            looks: 0,
            since: None,
        })
    }
    pub(in crate::archive) fn hear(&mut self, row: &Value<'_>) {
        if let Some(runs) = &mut self.outside {
            runs.hear(row, chat::logged(row).unwrap_or_else(time::now))
        }
    }
    /// The folders in which runs still work. Nobody may have asked for the rows for a while,
    /// so the logs tell it.
    pub(in crate::archive) fn places_apart(&self) -> Vec<PathBuf> {
        let from = time::now() - SILENCE;
        let works = |m: &&Member| {
            let written = fs::metadata(&m.path).and_then(|meta| meta.modified());
            m.agent.outside
                && written.is_ok_and(|at| time::seconds(at) >= from)
                && End::of(&m.path, Provider::Codex, None).is_ok_and(|end| end.runs)
        };
        let runs = self.members.iter().filter(works);
        runs.map(|m| m.agent.place.as_ref().unwrap_or(&self.cwd).clone())
            .collect()
    }
    /// What was begun before the chat was opened here.
    pub(in crate::archive) fn recall(&mut self, log: &mut Archive, end: u64) {
        if let Some(runs) = &mut self.outside {
            let found = runs.recall(log, end);
            self.take_in(found)
        }
    }
    pub(super) fn take_in(&mut self, mut found: Vec<Begun>) {
        found.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        for run in found {
            if self.members.len() >= KNOWN || self.places.contains_key(&run.id) {
                continue;
            }
            let mut member = Member::new(run.path, NOWHERE, self.members.len() as u64 + 1);
            let a = &mut member.agent;
            a.named(&run.id);
            (a.by, a.outside, a.background) = (Some(Provider::Codex), true, true);
            a.role = Provider::Codex.to_string();
            let name = run.cwd.file_name().map(|name| name.to_string_lossy());
            replace(&mut a.title, &name.unwrap_or_default());
            a.place = (!run.here).then_some(run.cwd);
            member.codex = Some(codex::Run::default());
            (member.named, member.fresh) = (true, true);
            member.measure(fs::metadata(&member.path).ok());
            self.places.insert(run.id, self.members.len());
            self.members.push(member)
        }
    }
}

/// Follows them for a chat that this program runs itself. The connection hears the steps.
/// Whoever owns it asks for the rows, also after it has ended: the runs go on without it.
#[derive(Clone, Default)]
pub(crate) struct Outside(Arc<Mutex<Option<Watch>>>);
struct Watch {
    /// The name of the chat, once it has one.
    id: Option<String>,
    crew: Crew,
    since: i64,
    looked: Option<Instant>,
    /// Those that the list had already. One that ended and has left it does not come back.
    told: HashSet<String>,
    /// Found in the log of the chat. One that has ended by then belongs to no answer here.
    recalled: HashSet<String>,
}
impl Watch {
    fn on(chat: &Chat) -> Option<Self> {
        Some(Self {
            id: chat.id.clone(),
            crew: Crew::apart(&chat.cwd)?,
            since: time::now(),
            looked: None,
            told: HashSet::new(),
            recalled: HashSet::new(),
        })
    }
    fn is_of(&self, chat: &Chat) -> bool {
        let named = chat.id.is_some() && (self.id.is_none() || self.id == chat.id);
        named && self.crew.cwd == chat.cwd
    }
}
impl Outside {
    /// The same for the next connection of a chat, as long as it stays in its folder.
    pub(crate) fn goes_on(&mut self, chat: &Chat) -> Self {
        if chat.connection != Connection::Claude || chat.background || chat.hired.is_some() {
            return Self::default();
        }
        self.rest();
        if self.with(|watch| watch.is_of(chat)) != Some(true) {
            *self = Self(Arc::new(Mutex::new(Watch::on(chat))))
        }
        // Somebody may have gone on with the chat outside of this program meanwhile.
        if chat.id.is_some()
            && let Some(runs) = Runs::of(&chat.cwd)
        {
            let (own, chat) = (self.clone(), chat.clone());
            // A long log takes a moment, and nobody waits for it.
            thread::spawn(move || own.recall(&chat, runs));
        }
        self.clone()
    }
    /// What an earlier connection of this chat has begun and still works.
    fn recall(&self, chat: &Chat, mut runs: Runs) -> Option<()> {
        let known = chat.source.clone().filter(|path| path.is_file());
        let path = known.or_else(|| {
            let index = Index::new().ok()?;
            index.transcript(Provider::Claude, chat.id.as_deref()?, &chat.cwd)
        })?;
        let mut log = Archive::new(&path, chat, "").ok()?;
        let end = log.ends[0];
        let found = runs.recall(&mut log, end);
        // Whoever gave these commands is gone. What they left running is not.
        runs.rest();
        self.with(|watch| {
            let new = found.iter().map(|run| &run.id);
            let new = new.filter(|id| !watch.crew.places.contains_key(*id));
            watch.recalled.extend(new.cloned());
            watch.crew.take_in(found);
            if let Some(own) = &mut watch.crew.outside {
                runs.steps.into_iter().rev().for_each(|step| own.keep(step))
            }
        })
    }
    fn with<T>(&self, act: impl FnOnce(&mut Watch) -> T) -> Option<T> {
        self.0.lock().ok()?.as_mut().map(act)
    }
    pub(crate) fn hear(&self, row: &Value<'_>) {
        self.with(|watch| {
            let id = row["session_id"].text();
            if watch.id.is_none() && safe_id(id) {
                watch.id = Some(id.into())
            }
            watch.crew.hear(row)
        });
    }
    /// The connection has ended, and so have its steps.
    pub(crate) fn rest(&self) {
        self.with(|watch| {
            if let Some(runs) = &mut watch.crew.outside {
                runs.rest()
            }
        });
    }
    /// Brings the rows up to date. True when one has changed.
    pub(crate) fn look(&self, roster: &mut Roster) -> bool {
        self.with(|watch| watch.look(roster)).unwrap_or(false)
    }
}
impl Watch {
    fn look(&mut self, roster: &mut Roster) -> bool {
        if self.looked.is_some_and(|at| at.elapsed() < PAUSE) {
            return false;
        }
        self.looked = Some(Instant::now());
        let Some(rows) = self.crew.read(Some(self.since)) else {
            return false;
        };
        let mut changed = false;
        for row in rows {
            let new = !self.told.contains(row.id()) && !self.recalled.contains(row.id());
            if roster.outside(&row, new || row.status.live()) {
                self.told.insert(row.id().to_owned());
                changed = true
            }
        }
        changed
    }
}

#[cfg(test)]
#[path = "tests/outside.rs"]
mod tests;
