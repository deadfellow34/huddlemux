//! Timed messages that this computer sends by itself, also while no window is connected.
//!
//! A window with the right to write puts them here. A program of its own, `ortak remote keep`,
//! waits for their time. It runs only while there are any, nothing is installed for it, and
//! after a restart of the computer the next connection starts it again. Nobody can answer a
//! request while it works, so each of them gets a no.
use super::{BAD, Root, available, connection, roots};
use crate::{
    chat::Chat,
    engine::Engine,
    hud::Hud,
    json::{self, Value, quote},
    mode::{Mode, offered},
    model::clean,
    stream::{Answer, Ask, Event, Sink},
    system, time, timetable,
};
use std::{
    cell::Cell,
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const LOCK: &str = "remote-keeper.lock";
/// The version of the program that keeps them now.
const KEEPER: &str = "remote-keeper.version";
/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "timed";
/// In the hello of a host that can send one only once.
pub const ONCE: &str = "timed-once-v1";
/// This host checks an order's revision under the same lock that saves it.
pub const REVISIONS: &str = "timed-revisions-v1";
pub const STALE_ORDER: &str =
    "Zamanlanmış iş başka bir pencerede değişti veya silindi. Listeyi yenile.";
const FILE: &str = "remote-timed.json";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// So many are kept, of all projects.
const ORDERS: usize = 60;
const RUNS: usize = 100;
const TEXT: usize = 96 * 1024;
/// So much of an answer is kept, in letters.
const TOLD: usize = 2000;
const AT_ONCE: usize = 3;
/// Longer than this no message works.
const LONGEST: Duration = Duration::from_secs(2 * 3600);
const LOOK: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub id: u64,
    pub revision: u64,
    /// The host fills it in, and the next one too.
    pub project: String,
    pub provider: String,
    pub text: String,
    /// It may change files of the project, else it only reads.
    pub edits: bool,
    pub at: u32,
    pub days: u8,
    /// It goes out on one day only, the one after `last`, and has no days of the week. So a
    /// program that does not know of this never sends it.
    pub once: bool,
    pub on: bool,
    pub last: i64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub id: u64,
    order: u64,
    project: String,
    pub provider: String,
    pub title: String,
    pub at: i64,
    pub end: i64,
    /// "runs", "done", "failed" or "stopped"
    pub state: String,
    pub words: String,
    pub session: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    /// IDs retired by deletion stay retired even when the last row is gone.
    issued: u64,
    orders: Vec<Order>,
    runs: Vec<Run>,
    /// The version that keeps them. An older program makes room for it.
    keeper: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct End {
    state: &'static str,
    words: String,
    session: String,
}

impl Order {
    fn write(&self) -> String {
        format!(
            r#"{{"id":{},"revision":{},"project":{},"provider":{},"text":{},"edits":{},"at":{},"days":{},"once":{},"on":{},"last":{}}}"#,
            self.id,
            self.revision,
            quote(&self.project),
            quote(&self.provider),
            quote(&self.text),
            self.edits,
            self.at,
            self.days,
            self.once,
            self.on,
            self.last
        )
    }
    /// None if it can never go out.
    pub fn read(v: &Value<'_>) -> Option<Self> {
        let text = v["text"].text();
        let fits = !text.trim().is_empty() && text.len() <= TEXT && !text.contains('\0');
        connection(v["provider"].text()).ok().filter(|_| fits)?;
        let once = v["once"].yes();
        let days = v["days"].number::<u8>()? & timetable::ALL_DAYS;
        Some(Self {
            id: v["id"].number()?,
            revision: match v["revision"] {
                Value::Null => 0,
                _ => v["revision"].number()?,
            },
            project: v["project"].text().into(),
            provider: v["provider"].text().into(),
            text: text.into(),
            edits: v["edits"].yes(),
            at: v["at"].number().filter(|n| *n < 24 * 60)?,
            days: if once { 0 } else { days },
            once,
            on: v["on"].yes(),
            last: v["last"].number().unwrap_or(0),
        })
    }
    /// The day whose message has to go out now.
    fn slot(&self, now: i64) -> Option<i64> {
        match self.once {
            _ if !self.on => None,
            true => timetable::due_once(now, self.at, self.last),
            false => timetable::due(now, self.at, self.days, self.last),
        }
    }
    /// It went out, or its hour has gone by. One that goes out once is over then.
    fn goes(&mut self, now: i64) -> Option<i64> {
        let day = self.slot(now);
        if self.on && self.once && (day.is_some() || timetable::missed(now, self.at, self.last)) {
            self.on = false;
            self.revision = self.revision.saturating_add(1);
        }
        day
    }
}
impl Run {
    fn write(&self) -> String {
        format!(
            r#"{{"id":{},"order":{},"project":{},"provider":{},"title":{},"at":{},"end":{},"state":{},"words":{},"session":{}}}"#,
            self.id,
            self.order,
            quote(&self.project),
            quote(&self.provider),
            quote(&self.title),
            self.at,
            self.end,
            quote(&self.state),
            quote(&self.words),
            quote(&self.session)
        )
    }
    pub fn read(v: &Value<'_>) -> Option<Self> {
        let word = |name: &str| clean(v[name].text());
        Some(Self {
            id: v["id"].number()?,
            order: v["order"].number().unwrap_or(0),
            project: word("project"),
            provider: word("provider"),
            title: word("title"),
            at: v["at"].number().unwrap_or(0),
            end: v["end"].number().unwrap_or(0),
            state: word("state"),
            words: word("words"),
            session: word("session"),
        })
    }
    fn ends(&mut self, end: End) {
        self.end = time::now();
        self.state = end.state.into();
        self.words = clean(end.words.trim()).chars().take(TOLD).collect();
        self.session = end.session
    }
}
/// Changes the file. One that cannot be read stays as it is.
fn edit<T>(home: &Path, change: impl FnOnce(&mut Book) -> T) -> Result<T, String> {
    let said = |e: std::io::Error| format!("Zamanlanmış işler okunamadı. {e}");
    system::private(home).map_err(said)?;
    let _lock = system::lock(&home.join("remote-timed.lock"), true)?;
    let file = home.join(FILE);
    let old = match fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Book::default(),
        Err(e) => return Err(said(e)),
        Ok(data) => json::parse(&data)
            .and_then(|v| Book::read(&v))
            .ok_or("Zamanlanmış işler okunamadı.")?,
    };
    let mut new = old.clone();
    let out = change(&mut new);
    // A missing live row is also the keeper's cancellation signal. Trim
    // completed history, never the record of a still-running worker.
    let mut extra = new.runs.len().saturating_sub(RUNS);
    new.runs.retain(|r| {
        if extra == 0 || r.state == "runs" {
            return true;
        }
        extra -= 1;
        false
    });
    if new != old {
        system::atomic(
            &file,
            write(&new.orders, &new.runs, &new.keeper, new.issued).as_bytes(),
        )
        .map_err(said)?
    }
    Ok(out)
}
fn write<'a>(
    orders: impl IntoIterator<Item = &'a Order>,
    runs: impl IntoIterator<Item = &'a Run>,
    keeper: &str,
    issued: u64,
) -> String {
    let orders: Vec<_> = orders.into_iter().map(Order::write).collect();
    let runs: Vec<_> = runs.into_iter().map(Run::write).collect();
    format!(
        r#"{{"orders":[{}],"runs":[{}],"keeper":{},"issued":{issued}}}"#,
        orders.join(","),
        runs.join(","),
        quote(keeper)
    )
}
impl Book {
    fn read(v: &Value<'_>) -> Option<Self> {
        let (Value::Array(orders), Value::Array(runs)) = (&v["orders"], &v["runs"]) else {
            return None;
        };
        if !v.unique_object() || !orders.iter().chain(runs).all(Value::unique_object) {
            return None;
        }
        // A wire request may lack a day since the host assigns it, but
        // every persisted order must record the last eligible day.
        let mut seen = std::collections::HashSet::new();
        let orders: Vec<_> = orders
            .iter()
            .map(|v| {
                let order = Order::read(v)?;
                v["last"].number::<i64>()?;
                (order.id != 0 && seen.insert(order.id)).then_some(order)
            })
            .collect::<Option<_>>()?;
        let runs: Vec<_> = runs.iter().map(Run::read).collect::<Option<_>>()?;
        let prior = match v["issued"] {
            Value::Null => 0,
            _ => v["issued"].number()?,
        };
        let issued = orders
            .iter()
            .map(|o| o.id)
            .chain(runs.iter().map(|r| r.order))
            .fold(prior, u64::max);
        Some(Self {
            issued,
            orders,
            runs,
            keeper: v["keeper"].text().into(),
        })
    }

    fn put(&mut self, mut new: Order, guarded: bool) -> Result<(), String> {
        if let Some(old) = self
            .orders
            .iter_mut()
            .find(|o| o.project == new.project && o.id == new.id)
        {
            if old.revision != new.revision {
                return Err(STALE_ORDER.into());
            }
            new.revision = old.revision.checked_add(1).ok_or(BAD)?;
            *old = new;
            return Ok(());
        }
        // A new client always creates with zero. Older windows suggest a
        // timestamp. It may collide with another project's live row, but
        // must never bring a retired ID back to life.
        let retired = new.id <= self.issued && !self.orders.iter().any(|o| o.id == new.id);
        if new.revision != 0 || new.id != 0 && (guarded || retired) {
            return Err(STALE_ORDER.into());
        }
        if self.orders.len() >= ORDERS {
            return Err(format!("Uzak bilgisayarda en çok {ORDERS} iş tutulur."));
        }
        // Legacy timestamps use seconds. An arbitrary oversized suggestion
        // cannot exhaust the server's counter.
        if new.id > i64::MAX as u64 {
            return Err(BAD.into());
        }
        self.issued = self.issued.checked_add(1).ok_or(BAD)?.max(new.id);
        new.id = self.issued;
        self.orders.push(new);
        Ok(())
    }
}
/// Whether this only looks.
pub(super) fn looks(action: &str) -> bool {
    action == "list"
}
/// What a window asks about the project that it has open. The answer is always the list.
pub(super) fn answer(home: &Path, project: &str, v: &Value<'_>) -> Result<String, String> {
    let new = match v["action"].text() {
        "put" => {
            let mut order = Order::read(&v["order"]).ok_or(BAD)?;
            order.project = project.into();
            order.last = timetable::begin(time::now(), order.at);
            Some(order)
        }
        "list" | "drop" | "clear" => None,
        _ => return Err(BAD.into()),
    };
    let id = v["order"].number::<u64>();
    let action = v["action"].text().to_owned();
    edit(home, |book| {
        let own = |o: &Order| o.project == project;
        if let Some(new) = new {
            book.put(new, v["order"]["revision"].exists())?
        }
        match &*action {
            "drop" => {
                if let Some(i) = book.orders.iter().position(|o| own(o) && Some(o.id) == id) {
                    let expected = match v["revision"] {
                        Value::Null => 0,
                        _ => v["revision"].number().ok_or(BAD)?,
                    };
                    if expected != book.orders[i].revision {
                        return Err(STALE_ORDER.into());
                    }
                    book.orders.remove(i);
                }
            }
            "clear" => book
                .runs
                .retain(|r| r.project != project || r.state == "runs"),
            _ => (),
        }
        let orders = book.orders.iter().filter(|o| own(o));
        let runs = book.runs.iter().filter(|r| r.project == project);
        Ok(write(orders, runs, "", 0))
    })?
}
/// Starts the program that keeps them, if there is anything to keep and nobody does it.
pub(super) fn wake(home: &Path, new: bool) {
    let own = home.join(FILE);
    if cfg!(test) || !own.exists() {
        return;
    }
    let old = edit(home, |book| {
        let old = std::mem::replace(&mut book.keeper, VERSION.into());
        (old, book.orders.iter().any(|o| o.on))
    });
    let Ok((old, true)) = old else {
        return;
    };
    let kept = || system::lock(&home.join(LOCK), false).is_err();
    if !new && old == VERSION && kept() {
        return;
    }
    let Ok(program) = system::program() else {
        return;
    };
    let mut keep = Command::new(program);
    keep.args(["remote", "keep"])
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = alone(keep);
}
/// Starts a program that lives on when the SSH connection ends.
#[cfg(unix)]
fn alone(mut program: Command) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    unsafe extern "C" {
        fn setsid() -> i32;
    }
    // SAFETY: setsid is async-signal-safe and allocates nothing.
    unsafe {
        program.pre_exec(|| match setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    let mut child = program.spawn()?;
    // Somebody has to hear of its end, or its number stays taken.
    thread::spawn(move || child.wait());
    Ok(())
}
#[cfg(windows)]
fn alone(mut program: Command) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    const OWN_GROUP: u32 = 0x0000_0200;
    // The SSH server ends everything in its job with the connection.
    const OUT_OF_JOB: u32 = 0x0100_0000;
    program.creation_flags(NO_WINDOW | OWN_GROUP | OUT_OF_JOB);
    if program.spawn().is_err() {
        program.creation_flags(NO_WINDOW | OWN_GROUP).spawn()?;
    }
    Ok(())
}

struct Quiet {
    hud: Hud,
    text: String,
    session: String,
    failure: Option<String>,
    /// So many requests got a no.
    denied: usize,
    stop: Arc<AtomicBool>,
    /// Whether the project may still be worked in, and when that was asked.
    open: fn(&Root) -> bool,
    root: Root,
    asked: Cell<Instant>,
}
/// The user of this computer still lets others work in it.
fn is_open(root: &Root) -> bool {
    root.valid()
        && roots().is_ok_and(|all| all.iter().any(|r| r.id == root.id && r.dir == root.dir))
}
impl Sink for Quiet {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        if self.text.len() < 256 * 1024 {
            self.text.push_str(text)
        }
    }
    fn cancelled(&self) -> bool {
        if self.asked.get().elapsed() >= Duration::from_secs(1) {
            self.asked.set(Instant::now());
            if !(self.open)(&self.root) {
                self.stop.store(true, Ordering::Release)
            }
        }
        self.stop.load(Ordering::Acquire)
    }
    fn session(&mut self, chat: &Chat) {
        self.session = chat.id.clone().unwrap_or_default()
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::Failure(f) => self.failure = Some(f.message().into()),
            Event::Session(id) => self.session = id,
            _ => (),
        }
    }
    fn ask(&mut self, _: &Ask, _: &mut dyn FnMut() -> bool) -> Answer {
        self.denied += 1;
        Answer::Deny
    }
}
fn failed(why: &str) -> End {
    End {
        state: "failed",
        words: why.into(),
        ..End::default()
    }
}
/// Sends one in a chat of its own and waits for the end.
fn send(home: &Path, order: &Order, stop: Arc<AtomicBool>) -> End {
    let open = roots().unwrap_or_default().into_iter();
    let Some(root) = open.filter(Root::valid).find(|r| r.id == order.project) else {
        return failed("Proje artık SSH’a açık değil.");
    };
    let chat = connection(&order.provider)
        .ok()
        .filter(|c| available(*c, &root.dir))
        .and_then(|c| Chat::at(c, root.dir.clone(), None).ok());
    let Some(mut chat) = chat else {
        return failed("Asistan bu bilgisayarda bulunamadı.");
    };
    chat.persona = Some(crate::persona::unwatched().into());
    if !offered(chat.connection).is_empty() {
        chat.mode = if order.edits { Mode::Edits } else { Mode::Ask }
    }
    let mut sink = Quiet {
        hud: Hud::new(&chat, &Default::default()),
        text: String::new(),
        session: String::new(),
        failure: None,
        denied: 0,
        stop,
        open: is_open,
        root,
        asked: Cell::new(Instant::now()),
    };
    let sent = Engine::default().send(&mut chat, home, &order.text, &mut sink);
    let mut words = sink.text;
    // The end of a long answer says what came of it.
    let long = words.chars().count().saturating_sub(TOLD - 200);
    if long > 0 {
        words = words.chars().skip(long).collect()
    }
    if sink.denied > 0 {
        let note = format!(
            "({} izin isteği, yanıtlayacak kimse olmadığı için reddedildi.)\n\n",
            sink.denied
        );
        words.insert_str(0, &note)
    }
    let state = match (&sent, &sink.failure) {
        _ if sink.stop.load(Ordering::Acquire) => "stopped",
        (Ok(()), None) => "done",
        _ => "failed",
    };
    if state == "failed" {
        let why = sink.failure.or(sent.err()).unwrap_or_default();
        words = format!("{why}\n\n{words}")
    }
    End {
        state,
        words,
        session: chat.id.unwrap_or(sink.session),
    }
}
struct Works {
    run: u64,
    since: Instant,
    stop: Arc<AtomicBool>,
    end: thread::JoinHandle<End>,
}
/// The program. It ends when there is nothing to wait for, or when another version takes over.
pub fn keep() -> Result<(), String> {
    let home = system::own()?;
    keep_in(&home, LOOK, send)
}
fn keep_in(
    home: &Path,
    look: Duration,
    send: fn(&Path, &Order, Arc<AtomicBool>) -> End,
) -> Result<(), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let start = Instant::now();
    let _lock = loop {
        let same = || fs::read(home.join(KEEPER)).is_ok_and(|v| v == VERSION.as_bytes());
        match system::lock(&home.join(LOCK), false) {
            Ok(lock) => break lock,
            Err(_) if start.elapsed() < look * 3 => thread::sleep(look / 20),
            // Somebody else keeps them.
            Err(_) if same() || start.elapsed() > LONGEST * 2 => return Ok(()),
            // Another version ends with its last message, which may take long.
            Err(_) => thread::sleep(look / 4),
        }
    };
    system::atomic(&home.join(KEEPER), VERSION.as_bytes()).map_err(|e| e.to_string())?;
    edit(home, |book| {
        let lost = book.runs.iter_mut().filter(|r| r.state == "runs");
        lost.for_each(|r| {
            r.ends(failed(
                "Bilgisayar ya da Huddlemux kapandığı için yarıda kaldı.",
            ))
        })
    })?;
    let mut works: Vec<Works> = Vec::new();
    loop {
        for at in (0..works.len()).rev() {
            if works[at].since.elapsed() > LONGEST {
                works[at].stop.store(true, Ordering::Release)
            }
            if works[at].end.is_finished() {
                let work = works.swap_remove(at);
                let end = work.end.join();
                let end = end.unwrap_or_else(|_| failed("Beklenmeyen bir hata oldu."));
                edit(home, |book| {
                    if let Some(run) = book.runs.iter_mut().find(|r| r.id == work.run) {
                        run.ends(end)
                    }
                })?
            }
        }
        let free = AT_ONCE - works.len();
        let now = time::now();
        let (begun, leave) = edit(home, |book| {
            for work in &works {
                // Somebody at this computer has taken all of them away.
                let runs = |r: &Run| r.id == work.run && r.state == "runs";
                if !book.runs.iter().any(runs) {
                    work.stop.store(true, Ordering::Release)
                }
            }
            let own = book.keeper.is_empty() || book.keeper == VERSION;
            let mut begun = Vec::new();
            let due = book.orders.iter_mut();
            let due = due.filter_map(|o| Some((o.goes(now)?, o)));
            for (day, order) in due.take(if own { free } else { 0 }) {
                order.last = day;
                let last = book.runs.last().map_or(0, |r| r.id);
                let title = clean(order.text.trim().lines().next().unwrap_or(""));
                let run = Run {
                    id: (now.unsigned_abs() * 1000).max(last + 1),
                    order: order.id,
                    project: order.project.clone(),
                    provider: order.provider.clone(),
                    title: title.chars().take(200).collect(),
                    at: now,
                    state: "runs".into(),
                    ..Run::default()
                };
                begun.push((run.id, order.clone()));
                book.runs.push(run)
            }
            (begun, !own || !book.orders.iter().any(|o| o.on))
        })?;
        if works.is_empty() && begun.is_empty() && leave {
            return Ok(());
        }
        for (run, order) in begun {
            let stop = Arc::new(AtomicBool::new(false));
            let (home, told) = (home.to_owned(), stop.clone());
            works.push(Works {
                run,
                since: Instant::now(),
                stop,
                end: thread::spawn(move || send(&home, &order, told)),
            })
        }
        thread::sleep(if works.is_empty() { look } else { look / 10 })
    }
}
/// For the terminal of this computer: what is kept, one line for each.
pub fn told() -> Result<Vec<String>, String> {
    let open = roots()?;
    edit(&system::own()?, |book| {
        let line = |o: &Order| {
            let dir = open.iter().find(|r| r.id == o.project);
            format!(
                "{:02}:{:02}  {}  {}  {}{}",
                o.at / 60,
                o.at % 60,
                o.provider,
                dir.map_or("?".into(), |r| clean(&r.dir.to_string_lossy())),
                clean(o.text.lines().next().unwrap_or("")),
                if o.on { "" } else { "  (kapalı)" }
            )
        };
        book.orders.iter().map(line).collect()
    })
}
/// Takes all of them away and stops what runs. The program ends by itself then.
pub fn clear() -> Result<(), String> {
    clear_in(&system::own()?)
}
fn clear_in(home: &Path) -> Result<(), String> {
    edit(home, |book| {
        book.orders.clear();
        for run in book.runs.iter_mut().filter(|r| r.state == "runs") {
            run.ends(End {
                state: "stopped",
                ..End::default()
            })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(std::path::PathBuf);
    impl Home {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir();
            let dir = dir.join(format!("ortak-keeper-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn ask(home: &Home, project: &str, words: &str) -> Result<Book, String> {
        let told = answer(&home.0, project, &json::parse(words.as_bytes()).unwrap())?;
        let v = json::parse(told.as_bytes()).unwrap();
        Ok(Book {
            issued: 0,
            orders: v["orders"].items().iter().filter_map(Order::read).collect(),
            runs: v["runs"].items().iter().filter_map(Run::read).collect(),
            keeper: String::new(),
        })
    }
    const PUT: &str = r#"{"action":"put","order":{"id":1,"provider":"codex","text":"Testleri çalıştır\nözetle","at":600,"days":127,"on":true}}"#;

    #[test]
    fn an_invalid_run_day_or_duplicate_order_does_not_reach_the_scheduler() {
        let home = Home::new("bad-book");
        let original = ask(&home, "a", PUT).unwrap().orders.remove(0);
        let orders = [original.clone(), original];
        let broken = [
            write(&orders, &[], VERSION, 1),
            r#"{"orders":[{}],"orders":[],"runs":[],"issued":1}"#.to_owned(),
            write(&orders[..1], &[], VERSION, 1).replace(
                &format!(r#""last":{}"#, orders[0].last),
                r#""last":5,"last":0"#,
            ),
            write(&orders[..1], &[], VERSION, 1).replace(
                &format!(r#""last":{}"#, orders[0].last),
                r#""last":"invalid""#,
            ),
        ];
        for contents in broken {
            fs::write(home.0.join(FILE), &contents).unwrap();
            assert!(
                ask(&home, "a", r#"{"action":"list"}"#).is_err(),
                "{contents}"
            );
            assert_eq!(fs::read_to_string(home.0.join(FILE)).unwrap(), contents);
        }
    }

    #[test]
    fn trimming_the_run_history_preserves_active_work() {
        let home = Home::new("history-live");
        edit(&home.0, |book| {
            for i in 0..=RUNS {
                book.runs.push(Run {
                    id: i as u64 + 1,
                    project: "a".into(),
                    state: if i == 0 { "runs" } else { "done" }.into(),
                    ..Run::default()
                });
            }
        })
        .unwrap();
        let runs = ask(&home, "a", r#"{"action":"list"}"#).unwrap().runs;
        assert_eq!(runs.len(), RUNS);
        assert!(runs.iter().any(|r| r.id == 1 && r.state == "runs"));
        assert!(runs.iter().any(|r| r.id == RUNS as u64 + 1));
    }

    #[test]
    fn a_window_sees_and_changes_only_its_own_project() {
        let home = Home::new("own");
        assert_eq!(ask(&home, "a", PUT).unwrap().orders.len(), 1);
        assert_eq!(ask(&home, "b", PUT).unwrap().orders.len(), 1);
        let own = ask(&home, "a", r#"{"action":"list"}"#).unwrap().orders;
        assert_eq!((own.len(), own[0].at, own[0].edits), (1, 600, false));
        // The number of the other one is another.
        let other = ask(&home, "b", r#"{"action":"list"}"#).unwrap().orders;
        assert_ne!(other[0].id, own[0].id);
        let drop = format!(r#"{{"action":"drop","order":{}}}"#, own[0].id);
        assert_eq!(ask(&home, "b", &drop).unwrap().orders.len(), 1);
        assert!(ask(&home, "a", &drop).unwrap().orders.is_empty());
        for bad in [
            PUT.replace("codex", "sh"),
            PUT.replace("600", "9999"),
            PUT.replace("put", "run"),
        ] {
            assert!(ask(&home, "a", &bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn what_is_due_goes_out_once_and_its_end_is_kept() {
        let home = Home::new("due");
        ask(&home, "a", PUT).unwrap();
        let now = timetable::moment(time::now()).2;
        edit(&home.0, |book| {
            (book.orders[0].last, book.orders[0].at) = (0, now);
            book.runs.push(Run {
                id: 1,
                project: "a".into(),
                state: "runs".into(),
                ..Run::default()
            })
        })
        .unwrap();
        fn send(home: &Path, order: &Order, _: Arc<AtomicBool>) -> End {
            assert!(order.text.starts_with("Testleri"));
            // The next look finds nothing to wait for.
            edit(home, |book| book.orders[0].on = false).unwrap();
            End {
                state: "done",
                words: "Hepsi geçti.".into(),
                session: "s1".into(),
            }
        }
        keep_in(&home.0, Duration::from_millis(40), send).unwrap();
        let runs = ask(&home, "a", r#"{"action":"list"}"#).unwrap().runs;
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!(runs[0].state, "failed", "it was lost");
        let run = &runs[1];
        assert_eq!((&*run.state, &*run.session), ("done", "s1"));
        assert_eq!(
            (&*run.title, &*run.words),
            ("Testleri çalıştır", "Hepsi geçti.")
        );
        let left = ask(&home, "a", r#"{"action":"clear"}"#).unwrap().runs;
        assert!(left.is_empty())
    }
    #[test]
    fn one_that_goes_out_once_is_over_after_that() {
        let home = Home::new("once");
        let put = PUT.replace(r#""days":127"#, r#""days":127,"once":true"#);
        let kept = ask(&home, "a", &put).unwrap().orders;
        assert!(kept[0].once && kept[0].on && kept[0].days == 0);
        let (day, _, now) = timetable::moment(time::now());
        let times = |last: i64| {
            edit(&home.0, |book| {
                let one = &mut book.orders[0];
                (one.last, one.at, one.on) = (last, now, true)
            })
            .unwrap()
        };
        fn send(_: &Path, _: &Order, _: Arc<AtomicBool>) -> End {
            End {
                state: "done",
                ..End::default()
            }
        }
        // It ends by itself: nothing is left to wait for.
        times(day - 1);
        keep_in(&home.0, Duration::from_millis(40), send).unwrap();
        let book = ask(&home, "a", r#"{"action":"list"}"#).unwrap();
        assert_eq!((book.orders[0].on, book.runs.len()), (false, 1));
        // The computer was off on its day.
        times(day - 3);
        keep_in(&home.0, Duration::from_millis(40), send).unwrap();
        let book = ask(&home, "a", r#"{"action":"list"}"#).unwrap();
        assert_eq!((book.orders[0].on, book.runs.len()), (false, 1));
    }
    #[test]
    fn a_running_one_ends_with_the_list_or_with_its_project() {
        let home = Home::new("clear");
        ask(&home, "a", PUT).unwrap();
        let now = timetable::moment(time::now()).2;
        edit(&home.0, |book| {
            (book.orders[0].last, book.orders[0].at) = (0, now)
        })
        .unwrap();
        fn send(home: &Path, _: &Order, stop: Arc<AtomicBool>) -> End {
            clear_in(home).unwrap();
            let start = Instant::now();
            while !stop.load(Ordering::Acquire) {
                assert!(start.elapsed() < Duration::from_secs(20), "it goes on");
                thread::sleep(Duration::from_millis(5))
            }
            End {
                state: "stopped",
                ..End::default()
            }
        }
        keep_in(&home.0, Duration::from_millis(40), send).unwrap();
        let book = ask(&home, "a", r#"{"action":"list"}"#).unwrap();
        assert_eq!((book.orders.len(), &*book.runs[0].state), (0, "stopped"));

        let chat = Chat::new(crate::model::Provider::Claude, None).unwrap();
        let sink = |open| Quiet {
            hud: Hud::new(&chat, &Default::default()),
            text: String::new(),
            session: String::new(),
            failure: None,
            denied: 0,
            stop: Default::default(),
            open,
            root: Root {
                id: "a".into(),
                dir: home.0.clone(),
            },
            asked: Cell::new(Instant::now() - Duration::from_secs(2)),
        };
        assert!(!sink(|_| true).cancelled());
        assert!(sink(|_| false).cancelled())
    }
    #[test]
    fn a_new_version_waits_for_the_last_message_of_the_old_one() {
        let home = Home::new("update");
        ask(&home, "a", PUT).unwrap();
        let now = timetable::moment(time::now()).2;
        edit(&home.0, |book| {
            (book.orders[0].last, book.orders[0].at) = (0, now)
        })
        .unwrap();
        fn send(home: &Path, _: &Order, _: Arc<AtomicBool>) -> End {
            clear_in(home).unwrap();
            End::default()
        }
        let look = Duration::from_millis(20);
        let keeps = |version: &str| {
            fs::write(home.0.join(KEEPER), version).unwrap();
            let lock = system::lock(&home.0.join(LOCK), false).unwrap();
            thread::scope(|s| {
                let new = s.spawn(|| keep_in(&home.0, look, send));
                thread::sleep(look * 12);
                drop(lock);
                new.join().unwrap().unwrap()
            });
            ask(&home, "a", r#"{"action":"list"}"#).unwrap().runs.len()
        };
        assert_eq!(keeps(VERSION), 0, "this version keeps them already");
        assert_eq!(keeps("0.1.0"), 1)
    }
    #[test]
    fn another_version_takes_over() {
        let home = Home::new("version");
        ask(&home, "a", PUT).unwrap();
        edit(&home.0, |book| book.keeper = "99.0.0".into()).unwrap();
        fn send(_: &Path, _: &Order, _: Arc<AtomicBool>) -> End {
            panic!("the other one sends it")
        }
        keep_in(&home.0, Duration::from_millis(40), send).unwrap()
    }
    #[test]
    fn a_stale_edit_toggle_or_delete_never_discards_a_newer_change() {
        let home = Home::new("stale-write");
        let mut original = ask(&home, "a", PUT).unwrap().orders.remove(0);
        let save = |order: &Order| format!(r#"{{"action":"put","order":{}}}"#, order.write());
        let mut edited = original.clone();
        edited.text = "New words".into();
        let current = ask(&home, "a", &save(&edited)).unwrap().orders.remove(0);
        assert_ne!(original.revision, current.revision);
        assert_eq!(ask(&home, "a", &save(&original)).unwrap_err(), STALE_ORDER);
        original.on = false;
        assert_eq!(ask(&home, "a", &save(&original)).unwrap_err(), STALE_ORDER);
        let delete = |o: &Order| {
            format!(
                r#"{{"action":"drop","order":{},"revision":{}}}"#,
                o.id, o.revision
            )
        };
        assert_eq!(
            ask(&home, "a", &delete(&original)).unwrap_err(),
            STALE_ORDER
        );
        let list = ask(&home, "a", r#"{"action":"list"}"#).unwrap();
        assert_eq!(list.orders.as_slice(), std::slice::from_ref(&current));
        assert!(
            ask(&home, "a", &delete(&current))
                .unwrap()
                .orders
                .is_empty()
        );
        assert_eq!(ask(&home, "a", &save(&current)).unwrap_err(), STALE_ORDER);
    }
    #[test]
    fn a_guarded_edit_cannot_create_an_order_in_another_project() {
        let home = Home::new("guarded-project");
        let old = ask(&home, "a", PUT).unwrap().orders.remove(0);
        let edit = format!(r#"{{"action":"put","order":{}}}"#, old.write());
        assert_eq!(ask(&home, "b", &edit).unwrap_err(), STALE_ORDER);
        assert!(
            ask(&home, "b", r#"{"action":"list"}"#)
                .unwrap()
                .orders
                .is_empty()
        );
    }
    #[test]
    fn audit_remote_job_reappears() {
        let home = Home::new("revive");
        let put = PUT.replace("\"id\":1", "\"id\":0");
        let id = ask(&home, "a", &put).unwrap().orders[0].id;
        let stale = put.replace("\"id\":0", &format!("\"id\":{id}"));
        let remove = format!(r#"{{"action":"drop","order":{id}}}"#);
        assert!(ask(&home, "a", &remove).unwrap().orders.is_empty());
        let _ = ask(&home, "a", &stale);
        assert!(
            ask(&home, "a", r#"{"action":"list"}"#)
                .unwrap()
                .orders
                .is_empty()
        );
    }
    #[test]
    fn audit_old_delete_cannot_drop_replacement() {
        let home = Home::new("reused");
        let put = PUT.replace("\"id\":1", "\"id\":0");
        let id = ask(&home, "a", &put).unwrap().orders[0].id;
        let remove = format!(r#"{{"action":"drop","order":{id}}}"#);
        assert!(ask(&home, "a", &remove).unwrap().orders.is_empty());
        let new_id = ask(&home, "a", &put.replace("Testleri", "NEW"))
            .unwrap()
            .orders[0]
            .id;
        assert_eq!(
            ask(&home, "a", &remove).unwrap().orders.len(),
            1,
            "old id={id} new id={new_id}"
        );
    }
}
