//! What a run of Ortak was started for: a folder of the Explorer. When a window is open
//! already it gets that, so a folder never brings a second one. A folder that is dropped
//! on the page of a new chat does the same.
//!
//! The window of another computer (ssh/window.rs) has no part in this.
use crate::{
    app::{App, Msg},
    keep,
    post::{LOOK, Post, leave, waits},
    toast::Toast,
    view::cut,
};
use huddlemux_core::{stream::visible, system};
use iced::Task;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// The window that is called. More of them can be open; the first one has the place.
const USUAL: &str = "usual";
/// Held while that window is out of sight.
const AWAY: &str = "usual-away";
/// Windows starts Ortak with the session.
pub(crate) const STARTUP: &str = "--startup";
/// A window that is just being opened hears nothing for a while.
const PATIENCE: Duration = Duration::from_secs(8);
/// Letters of a path in a message.
const PATH: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub enum Errand {
    /// Only the window.
    Show,
    /// A new chat, wherever the button for it would begin one.
    New,
    /// A new chat in this folder. It is there, and on this computer.
    Folder(PathBuf),
    /// Why there is none.
    Odd(String),
}
impl Errand {
    /// `words` are those of `asked`, from this run or from another one. Looks at the disk.
    fn read(words: &str) -> Self {
        let words: Value = serde_json::from_str(words).unwrap_or_default();
        match words["folder"].as_str() {
            Some(dir) => local(dir).map_or_else(Self::Odd, Self::Folder),
            None if words["new"] == true => Self::New,
            None => Self::Show,
        }
    }
}
/// What the first argument asks for, in words that another window understands.
fn asked(first: Option<&str>) -> Option<String> {
    if first == Some("--new") {
        return Some(json!({"new": true}).to_string());
    }
    let word = first.filter(|word| !word.is_empty() && !word.starts_with('-'))?;
    // The Explorer quotes a whole drive as "C:\", and that reaches a program as C:".
    let word = match word.strip_suffix('"') {
        Some(drive) => format!("{drive}\\"),
        None => word.into(),
    };
    // Without a look at the disk.
    let dir = std::path::absolute(&word).unwrap_or(word.into());
    Some(json!({"folder": dir.to_string_lossy()}).to_string())
}
/// A folder of this computer. Nobody asks for one of the network before that is known:
/// a look at it would already tell another computer who the user is.
fn local(word: &str) -> Result<PathBuf, String> {
    // The long way to write a path of a drive.
    let short = word.strip_prefix(r"\\?\").filter(|rest| {
        let mut rest = rest.chars();
        rest.next().is_some_and(|c| c.is_ascii_alphabetic()) && rest.next() == Some(':')
    });
    let word = short.unwrap_or(word);
    let path: PathBuf = Path::new(word).components().collect();
    let name = cut(&visible(word), PATH);
    if !near(word) {
        return Err(format!(
            "{name} ağda duruyor. Bu yoldan yalnız bu bilgisayardaki klasörler açılır, onu Huddlemux’ta “Klasör aç…” ile seç."
        ));
    }
    match fs::metadata(&path) {
        _ if !path.is_absolute() => Err(format!("{name} bulunamadı.")),
        Ok(there) if there.is_dir() => Ok(path),
        Ok(_) => Err(format!("{name} bir klasör değil.")),
        Err(_) => Err(format!("{name} bulunamadı.")),
    }
}
/// Not in the network, as far as the name tells. Asks nobody.
pub(crate) fn near(word: &str) -> bool {
    let slashes = word.chars().take_while(|c| matches!(c, '/' | '\\'));
    slashes.count() < 2 && !far_drive(Path::new(word))
}
/// A drive letter can stand for a folder of another computer.
#[cfg(windows)]
fn far_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const REMOTE: u32 = 4;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        // A device or a place without a letter is no folder of the user.
        return true;
    };
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: the text ends with NUL and lives through the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == REMOTE }
}
#[cfg(not(windows))]
fn far_drive(_: &Path) -> bool {
    false
}

/// The place of a window among those of this computer.
#[derive(Default)]
pub(crate) struct Place {
    /// None in tests and pictures, where nobody looks for a window.
    home: Option<PathBuf>,
    /// Other runs find this window. None while they find another one.
    post: Option<Post>,
    /// What waits until the settings were read.
    wants: Vec<Errand>,
    /// Nobody asked for the window: Windows has started Ortak.
    quiet: bool,
    away: Option<Post>,
}
impl Place {
    /// For a window that is there beside the others.
    pub fn beside() -> Self {
        Self {
            home: system::own().ok().filter(|_| keep::real()),
            ..Self::default()
        }
    }
    /// Others find this window.
    pub fn first(&self) -> bool {
        self.post.is_some()
    }
    pub fn quiet(&self) -> bool {
        self.quiet
    }
    /// The window is out of sight. Whoever starts Ortak again wants it back.
    pub fn set_away(&mut self, away: bool) {
        let home = self.home.as_ref().filter(|_| away && self.first());
        self.away = home.and_then(|home| Post::take(home, AWAY))
    }
}
/// The place of the window that this run opens. None: a window is there and has heard
/// what is wanted.
pub(crate) fn arrive(first: Option<&str>) -> Option<Place> {
    let words = asked(first);
    if words.is_some() {
        step_out()
    }
    let home = system::own().ok().filter(|_| keep::real());
    let home = home.filter(|home| system::private(&home.join("locks")).is_ok());
    let quiet = first == Some(STARTUP);
    match home {
        Some(home) => {
            let place = enter(home, words, quiet, PATIENCE)?;
            Some(Place { quiet, ..place })
        }
        None => Some(Place {
            wants: words.iter().map(|words| Errand::read(words)).collect(),
            ..Place::default()
        }),
    }
}
/// The Explorer starts a program in the folder. That could not be renamed any more, and
/// Windows looks for programs in the current folder first.
fn step_out() {
    if let Ok(program) = env::current_exe()
        && let Some(dir) = program.parent()
    {
        let _ = env::set_current_dir(dir);
    }
}
fn enter(home: PathBuf, words: Option<String>, quiet: bool, wait: Duration) -> Option<Place> {
    let place = |post, words: Option<&str>| Place {
        post,
        wants: words.map(Errand::read).into_iter().collect(),
        home: Some(home.clone()),
        ..Place::default()
    };
    let words = match words {
        Some(words) => words,
        None => match Post::take(&home, USUAL) {
            Some(post) => return Some(place(Some(post), None)),
            // Ortak runs already, and nobody has asked for it.
            None if quiet => return None,
            None if Post::take(&home, AWAY).is_some() => return Some(place(None, None)),
            // The window that is out of sight comes back, instead of a second one.
            None => json!({}).to_string(),
        },
    };
    let call = Post::call(&home, USUAL);
    let until = Instant::now() + wait;
    let mut left = false;
    loop {
        if left && !waits(&call, &words) {
            return None;
        }
        // It may be free in a moment, when that window is just being closed.
        if let Some(post) = Post::take(&home, USUAL) {
            return Some(place(Some(post), Some(&words)));
        }
        left = left || leave(&call, &words);
        if Instant::now() >= until {
            break;
        }
        thread::sleep(LOOK / 8)
    }
    // That window does not answer.
    if left {
        let _ = fs::remove_file(&call);
    }
    Some(place(None, Some(&words)))
}

/// What is dragged over the window. Windows names each file for itself, all of them as
/// soon as they are over it and again when they are dropped.
#[derive(Default)]
pub(crate) struct Load {
    files: usize,
    dropped: bool,
}
impl Load {
    pub fn moves(&mut self, over: bool) {
        self.files = match over {
            true if self.dropped => 1,
            true => self.files + 1,
            false => 0,
        };
        self.dropped = false
    }
    pub fn fall(&mut self) {
        self.dropped = true
    }
}

impl App {
    /// The first thing that a usual window does.
    pub(crate) fn settle_place(&mut self, place: Place) -> Task<Msg> {
        self.place = place;
        Task::batch([self.hear_calls(), self.open_shell()])
    }
    fn hear_calls(&mut self) -> Task<Msg> {
        let hears = |words: String| Msg::Arrive(Errand::read(&words));
        let post = self.place.post.as_mut();
        post.map_or_else(Task::none, |post| post.listen(hears))
    }
    /// The window that others were sent to may be gone. Then it is this one.
    pub(crate) fn take_place(&mut self) -> Task<Msg> {
        let look = self.look_at_start();
        let place = &mut self.place;
        let Some(home) = place.home.as_ref().filter(|_| place.post.is_none()) else {
            return look;
        };
        place.post = Post::take(home, USUAL);
        Task::batch([look, self.hear_calls()])
    }
    /// The window closes.
    pub(crate) fn leave_place(&mut self) {
        self.alone_leave();
        if let Some(post) = &mut self.place.post {
            post.hush()
        }
    }
    /// The settings are there, so what this run was started for can be done.
    pub(crate) fn arrived(&mut self) -> Task<Msg> {
        let wants = std::mem::take(&mut self.place.wants);
        // A second launch can reach a hidden startup window before it is ready.
        let show = !wants.is_empty() && self.away();
        let tasks = Task::batch(wants.into_iter().map(|errand| self.run_errand(errand)));
        if show {
            Task::batch([tasks, self.come_forward()])
        } else {
            tasks
        }
    }
    /// Another run was started, and this is the window for it.
    pub(crate) fn called(&mut self, errand: Errand) -> Task<Msg> {
        if !self.ready {
            self.place.wants.push(errand);
            return Task::none();
        }
        Task::batch([self.run_errand(errand), self.come_forward()])
    }
    fn run_errand(&mut self, errand: Errand) -> Task<Msg> {
        let greet = match errand {
            Errand::New | Errand::Folder(_) => self.welcome_yields(),
            _ => Task::none(),
        };
        let task = match errand {
            Errand::Show => Task::none(),
            Errand::New => self.begin_anew(),
            Errand::Folder(dir) => self.begin_at(dir),
            Errand::Odd(why) => self.toast(Toast::error(why)),
        };
        Task::batch([greet, task])
    }
    pub(crate) fn begin_anew(&mut self) -> Task<Msg> {
        let here = self.back_here();
        let connection = self.new_partner();
        Task::batch([here, self.update(Msg::New(connection))])
    }
    /// From a chat of another computer to this one.
    fn back_here(&mut self) -> Task<Msg> {
        match self.current().ssh.is_some() {
            true => self.ssh_event(crate::ssh::Ui::Local),
            false => Task::none(),
        }
    }
    /// A new chat in this folder. What is written for another project stays there.
    fn begin_at(&mut self, dir: PathBuf) -> Task<Msg> {
        let mut tasks = vec![self.back_here()];
        let t = self.current();
        if t.welcome() && !t.homeless() && !t.blank() {
            let chat = self.fresh_chat(t.chat.connection, dir.clone());
            tasks.push(self.new_tab(chat, "Yeni sohbet".into()))
        }
        tasks.push(self.update(Msg::Project(Some(dir))));
        Task::batch(tasks)
    }
    /// A folder that is dropped now becomes the project of the chat in view. One among
    /// others is a file like them.
    pub(crate) fn takes_folder(&self) -> bool {
        let t = self.current();
        self.load.files < 2 && self.starts() && t.ssh.is_none() && (t.homeless() || t.blank())
    }
    pub(crate) fn dropped(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        if self.current().followups.editing.is_some() {
            self.held = false;
            return if self.takes_files() && !paths.is_empty() {
                self.queue_files(paths)
            } else {
                Task::none()
            };
        }
        if let [dir] = &paths[..]
            && self.takes_folder()
            && self.takes_files()
            && dir.is_dir()
        {
            return self.update(Msg::Project(Some(dir.clone())));
        }
        self.drop_files(&paths)
    }
}
impl crate::app::Tab {
    /// Nothing is written for a message.
    pub(crate) fn blank(&self) -> bool {
        self.draft.text().trim().is_empty() && !self.laden()
    }
}

#[cfg(test)]
pub(crate) mod tests;
