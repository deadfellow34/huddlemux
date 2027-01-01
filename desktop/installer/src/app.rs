//! The state of the window and what changes it.
use crate::{
    install::{self, Deed, EnvInfo, Failure, InstallSummary, LogEntry, LogLevel, Mode},
    install::{ProgressState, Stage},
    keys::{Control, Key},
    layout::{self, Frame},
    picture::{Backdrop, Canvas, Picture, Tone, Wish},
    words::{self, Line},
};
use iced::{Subscription, Task, window};
use std::{
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub struct App {
    pub mode: Mode,
    /// Folders get “Huddlemux’ta aç” in their menu.
    pub folders: bool,
    /// Huddlemux opens when all went well.
    pub opens: bool,
    /// Huddlemux has started this for an update: it begins by itself and leaves by itself.
    pub renews: bool,
    pub env: EnvInfo,
    pub probed: bool,
    /// The options are open.
    pub options: bool,
    /// The steps and the log are open.
    pub details: bool,
    pub work: Option<Work>,
    pub focus: Option<Control>,
    pub paint: Paint,
}

/// From the press of the button on until the user goes back.
pub struct Work {
    pub deed: Deed,
    /// Something was installed before.
    before: bool,
    shared: Arc<Mutex<ProgressState>>,
    began: Instant,
    pub elapsed: Duration,
    /// What the line shows. It follows `percent` softly.
    pub shown: f32,
    percent: f32,
    pub label: String,
    pub stages: Vec<Stage>,
    pub logs: Vec<LogEntry>,
    pub end: Option<Result<InstallSummary, Failure>>,
    /// Huddlemux has been started.
    pub opened: bool,
    /// It could not be started.
    stuck: bool,
    /// Somebody wanted to close the window in the middle.
    held: bool,
    pub copied: bool,
}

/// The picture behind the words, and what it is made of.
#[derive(Default)]
pub struct Paint {
    pub canvas: Canvas,
    back: Option<Arc<Backdrop>>,
    pub picture: Option<Picture>,
    /// A backdrop for another size of the window is being drawn.
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
    EnvReady(EnvInfo),
    Choose(Mode),
    Folders,
    Opens,
    Options,
    Details,
    Install,
    Tick,
    Back,
    Launch,
    Folder,
    CopyLog,
    Close,
    Key(Key),
    /// The mouse is used, so nothing has to show where the keyboard is.
    Pointer,
    Opened(iced::Size, window::Id),
    Resized(iced::Size),
    Scaled(f32),
    Drawn(Arc<Backdrop>),
}

impl Default for App {
    fn default() -> Self {
        Self {
            mode: Mode::Both,
            folders: true,
            opens: true,
            renews: false,
            env: EnvInfo::default(),
            probed: false,
            options: false,
            details: false,
            work: None,
            focus: None,
            paint: Paint::default(),
        }
    }
}

impl App {
    pub fn running(&self) -> bool {
        self.work.as_ref().is_some_and(|work| work.end.is_none())
    }
    pub fn deed(&self) -> Deed {
        match &self.work {
            Some(work) => work.deed,
            None => self.env.action(self.mode),
        }
    }
    pub fn title(&self) -> &'static str {
        match &self.work {
            None => "Huddlemux",
            Some(work) => match &work.end {
                None => words::doing(work.deed),
                Some(Ok(summary)) => summary.headline,
                Some(Err(_)) => words::failed(work.deed),
            },
        }
    }
    pub fn lines(&self) -> Vec<Line> {
        let Some(work) = &self.work else {
            return match self.probed {
                true => words::first(&self.env, self.mode),
                false => Vec::new(),
            };
        };
        match &work.end {
            None => words::now(&work.label, work.held),
            Some(Ok(_)) if work.stuck => words::stuck(),
            Some(Ok(_)) => {
                let terminal = match self.mode {
                    Mode::Both | Mode::Cli => true,
                    Mode::Gui | Mode::Remove => false,
                    Mode::Repair => self.env.has_cli,
                };
                words::done(work.deed, terminal, work.opened)
            }
            Some(Err(failure)) => {
                let needed = self.env.needed(self.mode);
                words::trouble(failure, needed, work.before, work.opened)
            }
        }
    }
    /// The one button: what it says and what it does. None while there is nothing to press.
    pub fn primary(&self) -> Option<(&'static str, Action)> {
        let Some(work) = &self.work else {
            let word = words::button(self.deed());
            return self.probed.then_some((word, Action::Install));
        };
        match work.end.as_ref()? {
            Ok(summary) if summary.can_launch && !work.opened => {
                Some(("Huddlemux’u aç", Action::Launch))
            }
            Ok(_) => Some(("Kapat", Action::Close)),
            Err(failure) if failure.left == install::Left::Files => {
                Some(("İşlemi seç", Action::Back))
            }
            Err(_) => Some(("Yeniden dene", Action::Install)),
        }
    }
    pub fn tone(&self) -> Tone {
        let ended = self
            .work
            .as_ref()
            .is_some_and(|w| matches!(w.end, Some(Ok(_))));
        match self.deed() {
            Deed::Remove if !ended => Tone::Red,
            _ => Tone::Fire,
        }
    }
    /// Where the panel lies in a window like this one.
    pub fn frame(&self, canvas: Canvas) -> Frame {
        let open = match self.work {
            Some(_) if self.details => layout::Open::Details,
            None if self.options => layout::Open::Options,
            _ => layout::Open::Nothing,
        };
        layout::frame(canvas, open, self.lines().len())
    }

    fn wish(&self, canvas: Canvas) -> Wish {
        let frame = self.frame(canvas);
        Wish {
            canvas,
            panel: frame.panel,
            button: self.primary().map(|_| (frame.button, self.tone())),
        }
    }
    /// Sees to it that the picture belongs to what the window shows. The panel is drawn at once.
    /// The scene takes longer, so that is done beside the window, one at a time, and meanwhile
    /// the picture of before is stretched.
    fn repaint(&mut self) -> Task<Action> {
        let canvas = self.paint.canvas;
        if canvas.is_empty() {
            return Task::none();
        }
        if let Some(back) = &self.paint.back {
            let wish = self.wish(back.canvas);
            if self.paint.picture.as_ref().is_none_or(|p| p.wish != wish) {
                self.paint.picture = Some(back.with(wish));
            }
            if back.canvas == canvas {
                return Task::none();
            }
        }
        if std::mem::replace(&mut self.paint.busy, true) {
            return Task::none();
        }
        let draw = async move { Arc::new(Backdrop::new(canvas)) };
        Task::perform(draw, Action::Drawn)
    }

    fn begin(&mut self) {
        let mode = self.mode;
        let shown = self.env.clone();
        let folders = self.folders;
        let state = ProgressState::new(mode);
        let (label, stages) = (state.current_label.clone(), state.stages.clone());
        let shared = Arc::new(Mutex::new(state));
        self.work = Some(Work {
            deed: self.env.action(mode),
            before: self.env.has_gui || self.env.has_cli,
            shared: shared.clone(),
            began: Instant::now(),
            elapsed: Duration::ZERO,
            shown: 0.0,
            percent: 0.0,
            label,
            stages,
            logs: Vec::new(),
            end: None,
            opened: false,
            stuck: false,
            held: false,
            copied: false,
        });
        self.details = false;
        self.focus = None;
        std::thread::spawn(move || {
            // An open Huddlemux of this installation is asked to close, and no other.
            let outcome = install::run_live(mode, folders, true, &shown, shared.clone());
            if let Ok(mut state) = shared.lock() {
                state.finished = Some(outcome);
            }
        });
    }

    fn ended(&mut self, outcome: Result<InstallSummary, Failure>) -> Task<Action> {
        if matches!(&outcome, Err(failure) if failure.phase == install::CHANGED) {
            self.work = None;
            self.renews = false;
            self.probed = false;
            return Task::perform(async { install::probe_env() }, Action::EnvReady);
        }
        let Some(work) = &mut self.work else {
            return Task::none();
        };
        let launch = self.opens && outcome.as_ref().is_ok_and(|summary| summary.can_launch);
        match &outcome {
            Ok(summary) => (work.elapsed, work.shown, work.percent) = (summary.elapsed, 1.0, 1.0),
            // Whoever looks at an error needs the log.
            Err(_) => self.details = true,
        }
        let worked = outcome.is_ok();
        let can_reopen = !matches!(&outcome, Err(f) if f.left == install::Left::Files);
        work.end = Some(outcome);
        // Only reopen the old version if its files were restored.
        let renews = std::mem::take(&mut self.renews);
        if (launch || renews && can_reopen) && spawn_gui().is_ok() {
            work.opened = true;
            if renews && worked {
                return iced::exit();
            }
        }
        Task::perform(async { install::probe_env() }, Action::EnvReady)
    }
}

impl Work {
    /// Takes over what the worker has told. The end, once it is there.
    fn look(&mut self) -> Option<Result<InstallSummary, Failure>> {
        let mut state = self.shared.lock().ok()?;
        self.percent = state.percent;
        self.label.clone_from(&state.current_label);
        self.stages.clone_from(&state.stages);
        if self.logs.len() != state.logs.len() {
            self.logs.clone_from(&state.logs);
        }
        self.elapsed = self.began.elapsed();
        state.finished.take()
    }
    fn glide(&mut self) {
        let rest = self.percent - self.shown;
        self.shown = match rest.abs() > 0.002 {
            true => (self.shown + rest * 0.28).clamp(0.0, 1.0),
            false => self.percent,
        };
    }
}

fn spawn_gui() -> std::io::Result<()> {
    let root = install::root()?;
    // Not in the folder of the setup: that one could not be removed as long as Huddlemux runs.
    let gui = install::gui(&root);
    let folder = gui.parent().unwrap_or(&root);
    Command::new(&gui).current_dir(folder).spawn().map(|_| ())
}
fn show_folder() {
    if let Ok(root) = install::root()
        && let Some(base) = std::env::var_os("SystemRoot")
    {
        let explorer = std::path::Path::new(&base).join("explorer.exe");
        let _ = Command::new(explorer).arg(root).spawn();
    }
}

pub fn update(app: &mut App, action: Action) -> Task<Action> {
    let task = act(app, action);
    Task::batch([task, app.repaint()])
}

fn act(app: &mut App, action: Action) -> Task<Action> {
    let running = app.running();
    match action {
        Action::EnvReady(env) => {
            // A retry has to show a newly discovered downgrade first. An incomplete
            // rollback has no direct retry: keep the backup paths on screen.
            if app
                .work
                .as_ref()
                .is_some_and(|w| matches!(&w.end, Some(Err(f)) if f.left != install::Left::Files))
                && !app.env.same_install(&env, app.mode)
            {
                app.work = None;
                app.renews = false;
            }
            app.env = env;
            app.probed = true;
            if app.renews && app.work.is_none() {
                match app.env.renewal() {
                    Some(mode) => {
                        (app.mode, app.folders) = (mode, install::in_menu());
                        app.begin();
                    }
                    None => app.renews = false,
                }
            }
        }
        Action::Choose(mode) if app.work.is_none() => app.mode = mode,
        Action::Folders if app.work.is_none() => app.folders ^= true,
        Action::Opens if app.work.is_none() => app.opens ^= true,
        Action::Options if app.work.is_none() => app.options ^= true,
        Action::Details if app.work.is_some() => app.details ^= true,
        Action::Install if matches!(app.primary(), Some((_, Action::Install))) => app.begin(),
        Action::Tick => {
            if let Some(work) = &mut app.work {
                let end = work.end.is_none().then(|| work.look()).flatten();
                work.glide();
                if let Some(end) = end {
                    return app.ended(end);
                }
            }
        }
        Action::Back if !running => {
            app.work = None;
            app.focus = None;
            app.options = true;
        }
        Action::Launch => launch(app),
        Action::Folder => show_folder(),
        Action::CopyLog => return copy(app),
        Action::Close if !running => return iced::exit(),
        Action::Close => {
            if let Some(work) = &mut app.work {
                work.held = true
            }
        }
        Action::Key(key) => return crate::keys::press(app, key),
        other => return surface(app, other),
    }
    Task::none()
}

/// What the window itself tells, and the picture for it.
fn surface(app: &mut App, action: Action) -> Task<Action> {
    let paint = &mut app.paint;
    match action {
        Action::Pointer => app.focus = None,
        Action::Opened(size, id) => {
            paint.canvas = paint.canvas.resized(size);
            return window::scale_factor(id).map(Action::Scaled);
        }
        Action::Resized(size) => paint.canvas = paint.canvas.resized(size),
        Action::Scaled(scale) => paint.canvas = paint.canvas.scaled(scale),
        Action::Drawn(back) => {
            paint.busy = false;
            paint.back = Some(back);
        }
        _ => {}
    }
    Task::none()
}

/// `act` for the keys: they press what the mouse presses.
pub(crate) fn pressed(app: &mut App, action: Action) -> Task<Action> {
    act(app, action)
}

fn launch(app: &mut App) {
    let Some(work) = &mut app.work else {
        return;
    };
    match spawn_gui() {
        Ok(()) => (work.opened, work.stuck) = (true, false),
        Err(error) => {
            work.stuck = true;
            work.logs.push(LogEntry {
                elapsed: String::new(),
                level: LogLevel::Err,
                text: format!("Huddlemux açılamadı: {error}"),
            });
        }
    }
}
fn copy(app: &mut App) -> Task<Action> {
    let Some(work) = &mut app.work else {
        return Task::none();
    };
    let text = match work.shared.lock() {
        Ok(state) if !state.logs.is_empty() => state.full_log_text(),
        _ => match &work.end {
            Some(Err(failure)) => failure.text.clone(),
            _ => return Task::none(),
        },
    };
    work.copied = true;
    iced::clipboard::write(text)
}

pub fn subscription(app: &App) -> Subscription<Action> {
    let moves = app
        .work
        .as_ref()
        .is_some_and(|work| work.end.is_none() || work.shown != work.percent);
    let tick = match moves {
        true => iced::time::every(Duration::from_millis(40)).map(|_| Action::Tick),
        false => Subscription::none(),
    };
    Subscription::batch([iced::event::listen_with(heard), tick])
}
fn heard(event: iced::Event, _: iced::event::Status, id: window::Id) -> Option<Action> {
    use iced::{Event, keyboard, mouse};
    match event {
        Event::Window(window::Event::CloseRequested) => Some(Action::Close),
        Event::Window(window::Event::Opened { size, .. }) => Some(Action::Opened(size, id)),
        Event::Window(window::Event::Resized(size)) => Some(Action::Resized(size)),
        Event::Window(window::Event::Rescaled(scale)) => Some(Action::Scaled(scale)),
        Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Action::Pointer),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        }) => Key::read(&key, modifiers, repeat).map(Action::Key),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
