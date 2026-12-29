//! What the windows of this user tell each other: each keeps a small file of its own with the
//! titles of its chats that run or wait, and never a word of what was said in them. A lock
//! that the system gives back when a program ends says whether the window is still there.
use super::{Act, Row};
use crate::{
    app::{Msg, blocking},
    permit::Want,
    post::{LOOK, Post, leave, waits},
    shared::mark,
    stand::Stand,
    view::cut,
};
use huddlemux_core::{model::Provider, stream::visible, system};
use iced::{
    Task,
    futures::{Stream, stream},
    task::Handle,
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FOLDER: &str = "waiting";
/// How often a window looks at what the others say.
const PULSE: Duration = Duration::from_secs(2);
/// A window that does not hear a call for so long does not hear it at all.
const PATIENCE: Duration = Duration::from_secs(4);
/// More than a page of ours can have.
const MOST: u64 = 1024 * 1024;
const WINDOWS: usize = 32;
const ROWS: usize = 100;
/// Letters of a key and of a title.
const KEY: usize = 600;
const TITLE: usize = 160;
const NAME: usize = 80;

/// What a window has said.
#[derive(Clone, Debug, PartialEq)]
struct Page {
    window: String,
    rows: Vec<Row>,
}
/// What the other windows say now.
#[derive(Clone, Debug, PartialEq)]
pub struct Told(Vec<Page>);

/// The place of this window among the others.
struct Own {
    post: Post,
    page: Arc<Mutex<PathBuf>>,
    /// Only the last page is written, whichever thread comes first.
    turn: Arc<AtomicU64>,
    told: Vec<Row>,
    _look: Handle,
}
impl Drop for Own {
    fn drop(&mut self) {
        self.turn.store(u64::MAX, Ordering::Release);
        if let Ok(page) = self.page.lock() {
            let _ = fs::remove_file(&*page);
        }
        Post::forget(&self.post.home, &self.post.id)
    }
}
#[derive(Default)]
pub(super) struct Windows {
    own: Option<Own>,
    others: Vec<Page>,
}
impl Windows {
    pub fn open(&self) -> bool {
        self.own.is_some()
    }
    /// The rows of the other windows, each with the window.
    pub fn rows(&self) -> impl Iterator<Item = (&str, &Row)> {
        let rows = |page: &Page| page.rows.len();
        debug_assert!(self.others.iter().map(rows).all(|n| n <= ROWS));
        let all = self.others.iter();
        all.flat_map(|page| page.rows.iter().map(|row| (page.window.as_str(), row)))
    }
    pub fn hear(&mut self, told: Told) {
        self.others = told.0
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub fn sample(&mut self, window: &str, rows: Vec<Row>) {
        self.others.push(Page {
            window: window.into(),
            rows,
        })
    }
    pub fn begin(&mut self) -> Task<Msg> {
        if !crate::keep::real() {
            return Task::none();
        }
        let home = system::own();
        home.map_or_else(|_| Task::none(), |home| self.begin_in(&home))
    }
    /// Without its place the window works as before, and the others do not see it.
    fn begin_in(&mut self, home: &Path) -> Task<Msg> {
        let dirs = [home.join("locks"), home.join(FOLDER)];
        if dirs.iter().any(|dir| system::private(dir).is_err()) {
            return Task::none();
        }
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let since = since.unwrap_or_default().as_nanos();
        let id = format!("waiting-{}-{since:x}", std::process::id());
        let Some(mut post) = Post::take(home, &id) else {
            return Task::none();
        };
        let hears = |key: String| Act::Called(cut(&key, KEY)).into();
        let calls = post.listen(hears);
        let looks = Task::run(looks(home.into(), id.clone()), |told| {
            Act::Heard(told).into()
        });
        let (looks, look) = looks.abortable();
        self.own = Some(Own {
            post,
            page: Arc::new(Mutex::new(page_of(home, &id))),
            turn: Arc::default(),
            told: Vec::new(),
            _look: look.abort_on_drop(),
        });
        Task::batch([calls, looks])
    }
    /// Writes what this window has to say, when that is something else than before.
    pub fn tell(&mut self, mut rows: Vec<Row>) -> Task<Msg> {
        let Some(own) = &mut self.own else {
            return Task::none();
        };
        rows.truncate(ROWS);
        let same = |(a, b): (&Row, &Row)| a.same(b);
        if own.told.len() == rows.len() && own.told.iter().zip(&rows).all(same) {
            return Task::none();
        }
        let page = Page {
            window: own.post.id.clone(),
            rows: rows.clone(),
        };
        own.told = rows;
        let mine = own.turn.fetch_add(1, Ordering::AcqRel) + 1;
        let (path, turn) = (own.page.clone(), own.turn.clone());
        let write = move || {
            let Ok(path) = path.lock() else { return };
            if turn.load(Ordering::Acquire) == mine {
                // The others would only see an older state until the next change.
                let _ = system::atomic(&path, page.write().as_bytes());
            }
        };
        let write = async move { tokio::task::spawn_blocking(write).await };
        Task::perform(write, drop).discard()
    }
}
fn page_of(home: &Path, id: &str) -> PathBuf {
    home.join(FOLDER).join(format!("{}.json", mark(id)))
}
/// Only a name that a window of ours can have. It leads to files.
fn is_id(id: &str) -> bool {
    let rest = id.strip_prefix("waiting-");
    rest.is_some_and(|rest| {
        rest.len() < 80 && rest.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    })
}
fn looks(home: PathBuf, own: String) -> impl Stream<Item = Told> {
    stream::unfold(
        (home, own, Told(Vec::new())),
        |(home, own, last)| async move {
            loop {
                tokio::time::sleep(PULSE).await;
                let now = read(&home, &own);
                if now != last {
                    return Some((now.clone(), (home, own, now)));
                }
            }
        },
    )
}
/// What the other windows say. What a window that is gone has left is taken away.
fn read(home: &Path, own: &str) -> Told {
    let files = fs::read_dir(home.join(FOLDER)).into_iter().flatten();
    let files = files.flatten().map(|file| file.path());
    let pages = files.filter(|path| path.extension().is_some_and(|end| end == "json"));
    let mut all = Vec::new();
    for path in pages.take(WINDOWS) {
        let Some(page) = Page::read(&path) else {
            continue;
        };
        if page.window == own || page_of(home, &page.window) != path {
            continue;
        }
        if Post::taken(home, &page.window) {
            all.push(page)
        } else {
            let _ = fs::remove_file(&path);
            Post::forget(home, &page.window)
        }
    }
    all.sort_by(|a, b| a.window.cmp(&b.window));
    Told(all)
}
/// Leaves word for another window and waits until that has heard it.
pub(super) fn call(window: String, key: String) -> Task<Msg> {
    if !is_id(&window) || !crate::keep::real() {
        return Task::none();
    }
    let ask = move || system::own().is_ok_and(|home| ask(&home, &window, &key, PATIENCE));
    blocking(ask, |heard| Act::Left(heard).into())
}
fn ask(home: &Path, window: &str, key: &str, patience: Duration) -> bool {
    let call = Post::call(home, window);
    if !Post::taken(home, window) || !leave(&call, key) {
        return false;
    }
    let until = Instant::now() + patience;
    while waits(&call, key) {
        if Instant::now() >= until {
            let _ = fs::remove_file(&call);
            return false;
        }
        thread::sleep(LOOK / 4)
    }
    true
}

impl Page {
    fn write(&self) -> String {
        let rows: Vec<_> = self.rows.iter().map(Row::write).collect();
        json!({"window": self.window, "rows": rows}).to_string()
    }
    fn read(path: &Path) -> Option<Self> {
        let mut text = String::new();
        let file = File::open(path).ok()?;
        file.take(MOST).read_to_string(&mut text).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        let window = v["window"].as_str().filter(|id| is_id(id))?.to_owned();
        let rows = v["rows"].as_array()?.iter().take(ROWS);
        let rows = rows.filter_map(Row::read).collect();
        Some(Self { window, rows })
    }
}
const STANDS: [(Stand, &str); 4] = [
    (Stand::Waits, "waits"),
    (Stand::Failed, "failed"),
    (Stand::Ready, "ready"),
    (Stand::Runs, "runs"),
];
const WANTS: [(Want, &str); 3] = [
    (Want::Permission, "permission"),
    (Want::Answer, "question"),
    (Want::Plan, "plan"),
];
/// One line of a page as it can be shown.
fn line(v: &Value, most: usize) -> String {
    short(v.as_str().unwrap_or_default(), most)
}
fn short(text: &str, most: usize) -> String {
    let text: String = text.chars().take(most * 4).collect();
    cut(visible(&text).replace('\n', " ").trim(), most)
}
impl Row {
    fn write(&self) -> Value {
        let stand = STANDS.iter().find(|(stand, _)| *stand == self.stand);
        let want = WANTS.iter().find(|(want, _)| Some(*want) == self.want);
        json!({
            "key": self.key,
            "chat": self.chat,
            "stand": stand.map(|(_, name)| *name),
            "want": want.map(|(_, name)| *name),
            "state": short(&self.state, NAME),
            "agents": self.agents,
            "since": self.since,
            // Another computer may call a chat whatever it likes.
            "title": short(&self.title, TITLE),
            "project": short(&self.project, NAME),
            "place": short(&self.place, NAME),
            "provider": self.provider.bin(),
        })
    }
    fn read(v: &Value) -> Option<Self> {
        let key = v["key"].as_str().filter(|key| key.len() <= KEY)?.to_owned();
        let stand = STANDS.iter().find(|(_, name)| v["stand"] == *name)?.0;
        let want = WANTS.iter().find(|(_, name)| v["want"] == *name);
        Some(Self {
            key,
            chat: v["chat"]
                .as_str()
                .filter(|key| key.len() <= KEY)
                .unwrap_or_default()
                .into(),
            stand,
            want: want.map(|(want, _)| *want),
            state: line(&v["state"], NAME),
            agents: v["agents"].as_u64().unwrap_or(0).min(999) as usize,
            since: v["since"].as_i64(),
            title: line(&v["title"], TITLE),
            project: line(&v["project"], NAME),
            place: line(&v["place"], NAME),
            provider: Provider::parse(v["provider"].as_str()?).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Home;

    fn row(key: &str, stand: Stand) -> Row {
        Row {
            key: key.into(),
            chat: String::new(),
            stand,
            want: (stand == Stand::Waits).then_some(Want::Permission),
            state: String::new(),
            agents: 0,
            since: Some(1_000),
            title: "Kargo\u{202e} takibi".into(),
            project: "kargo".into(),
            place: "mac".into(),
            provider: Provider::Claude,
        }
    }
    fn window(home: &Path) -> Windows {
        let mut w = Windows::default();
        let _ = w.begin_in(home);
        w
    }
    /// Writes at once what the thread of a window would.
    fn told(w: &mut Windows, rows: Vec<Row>) {
        let _ = w.tell(rows.clone());
        let own = w.own.as_ref().unwrap();
        let window = own.post.id.clone();
        let page = Page { window, rows };
        system::atomic(&own.page.lock().unwrap(), page.write().as_bytes()).unwrap();
    }
    fn id(w: &Windows) -> &str {
        &w.own.as_ref().unwrap().post.id
    }

    #[test]
    fn a_page_of_long_titles_can_still_be_read() {
        let home = Home::new("waiting-long");
        let (mut a, b) = (window(&home.0), window(&home.0));
        let mut rows = vec![row("tab:1", Stand::Waits); ROWS];
        rows[0].title = "\u{1}ö".repeat(2 * MOST as usize);
        rows.iter_mut()
            .skip(1)
            .for_each(|row| row.title = "ö".repeat(5_000));
        told(&mut a, rows);
        let seen = read(&home.0, id(&b));
        assert!(seen.0[0].rows.len() == ROWS && seen.0[0].rows[0].title.chars().count() <= TITLE);
    }
    #[test]
    fn a_window_sees_the_others_as_long_as_they_are_there() {
        let home = Home::new("waiting");
        let (mut a, mut b) = (window(&home.0), window(&home.0));
        told(
            &mut a,
            vec![row("tab:1", Stand::Waits), row("tab:2", Stand::Runs)],
        );
        told(&mut b, vec![row("tab:1", Stand::Ready)]);
        let seen = read(&home.0, id(&a));
        assert_eq!(seen.0.len(), 1);
        assert_eq!((&*seen.0[0].window, seen.0[0].rows.len()), (id(&b), 1));
        let seen = read(&home.0, id(&b));
        let first = &seen.0[0].rows[0];
        assert_eq!(
            (first.stand, first.want),
            (Stand::Waits, Some(Want::Permission))
        );
        assert!(!first.title.contains('\u{202e}'), "{}", first.title);
        // One that ends takes its page along.
        drop(a);
        assert!(read(&home.0, id(&b)).0.is_empty());
        let left = fs::read_dir(home.0.join(FOLDER)).unwrap().count();
        assert_eq!(left, 1);
    }
    #[test]
    fn what_a_lost_window_has_left_is_taken_away() {
        let home = Home::new("waiting-lost");
        let a = window(&home.0);
        let lost = Page {
            window: "waiting-1-ab".into(),
            rows: vec![row("tab:1", Stand::Waits)],
        };
        let path = page_of(&home.0, &lost.window);
        fs::write(&path, lost.write()).unwrap();
        assert!(read(&home.0, id(&a)).0.is_empty() && !path.exists());
        // A page under another name, or with an odd window, is nobody's and stays untouched.
        let odd = home.0.join(FOLDER).join("a.json");
        fs::write(&odd, lost.write()).unwrap();
        assert!(read(&home.0, id(&a)).0.is_empty() && odd.exists());
        fs::write(&odd, r#"{"window":"../x","rows":[]}"#).unwrap();
        assert!(read(&home.0, id(&a)).0.is_empty() && odd.exists());
    }
    #[test]
    fn a_window_hears_which_chat_it_is_called_for() {
        let home = Home::new("waiting-call");
        let w = window(&home.0);
        let (dir, name) = (home.0.clone(), id(&w).to_owned());
        let asks = thread::spawn(move || ask(&dir, &name, "tab:7", LOOK * 10));
        let call = Post::call(&home.0, id(&w));
        let until = Instant::now() + LOOK * 10;
        let heard = loop {
            if let Some(key) = crate::post::answer(&call) {
                break key;
            }
            assert!(Instant::now() < until, "nobody called");
            thread::sleep(LOOK / 20)
        };
        assert!(heard == "tab:7" && asks.join().unwrap());
        // Nobody hears it: the word does not stay for later.
        assert!(!ask(&home.0, id(&w), "tab:7", LOOK / 8) && !call.exists());
        assert!(!ask(&home.0, "waiting-1-ab", "tab:7", LOOK / 8));
    }
}
