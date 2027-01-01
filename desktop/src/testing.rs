//! A window without a screen for tests: the app's view is laid out headlessly
//! with one widget tree that is kept and diffed against each new view, the way
//! iced's UserInterface rebuilds.
use crate::app::{App, Msg};
use iced::{
    Event, Rectangle, Size,
    advanced::{
        Layout, Shell, clipboard,
        layout::Limits,
        renderer::Headless,
        widget::{
            Id, Operation, Tree,
            operation::{Outcome, Scrollable, black_box, focusable},
        },
    },
    keyboard::{
        self, Key, Modifiers,
        key::{NativeCode, Physical},
    },
    mouse,
};

pub const WINDOW: Size = Size::new(900., 600.);

/// Remove an owned test project. A recently closed Git process can leave
/// a directory handle busy for a moment on Windows.
pub(crate) fn remove_fixture(path: &std::path::Path) -> std::io::Result<()> {
    for delay in [10, 25, 50, 100, 200, 400] {
        match std::fs::remove_dir_all(path) {
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) => {
                if !path.try_exists()? || std::fs::remove_dir(path).is_ok() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    std::fs::remove_dir_all(path)
}

/// Does the work of a task, and of everything it leads to. `follows` picks
/// the messages that the app gets to see: some would write settings.
pub fn run(a: &mut App, task: iced::Task<Msg>, follows: impl Fn(&Msg) -> bool) {
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task::into_stream};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut tasks = std::collections::VecDeque::from([task]);
        while let Some(task) = tasks.pop_front() {
            let Some(mut stream) = into_stream(task) else {
                continue;
            };
            while let Some(action) = stream.next().await {
                if let Action::Output(msg) = action
                    && follows(&msg)
                {
                    tasks.push_back(a.update(msg))
                }
            }
        }
    })
}
const COMPOSER: &str = "composer";

/// Either the app or a standalone renderer can measure text first. On Windows,
/// prepare the same fallback as startup before iced can measure with its icon font.
#[cfg(windows)]
pub fn prepare_fonts() {
    static FONTS: std::sync::Once = std::sync::Once::new();
    FONTS.call_once(|| {
        let prefs = crate::platform::Prefs::default();
        crate::fonts::prepare(&prefs.face, &prefs.code_face);
    });
}

/// Measures text and draws nothing.
pub fn renderer() -> iced::Renderer {
    #[cfg(windows)]
    prepare_fonts();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let new = <iced::Renderer as Headless>::new(
        crate::theme::face(),
        iced::Pixels(14.),
        Some("tiny-skia"),
    );
    runtime.block_on(new).unwrap()
}

#[derive(Default)]
struct Texts(Vec<String>);
impl Operation for Texts {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn text(&mut self, _: Option<&Id>, _: Rectangle, text: &str) {
        self.0.push(text.to_owned())
    }
}
/// One window: a headless renderer and the widget tree iced keeps.
pub struct Window {
    r: iced::Renderer,
    tree: Option<Tree>,
    size: Size,
    /// Whether something in the window took the last event for itself.
    pub taken: bool,
    /// When the window wanted its next frame after the last event.
    pub redraw: iced::window::RedrawRequest,
}

impl Window {
    pub fn new() -> Self {
        Self::of(WINDOW)
    }
    /// The app has to hear of this size as well.
    pub fn of(size: Size) -> Self {
        Window {
            r: renderer(),
            tree: None,
            size,
            taken: false,
            redraw: iced::window::RedrawRequest::Wait,
        }
    }
    /// Builds the app's whole view, diffs the kept tree against it, lays it
    /// out and runs `op` on it.
    pub fn operate<T>(&mut self, a: &App, op: &mut dyn Operation<T>) {
        let mut el = a.view();
        let tree = match self.tree.as_mut() {
            Some(tree) => {
                tree.diff(&el);
                tree
            }
            None => self.tree.insert(Tree::new(&el)),
        };
        let node = el
            .as_widget_mut()
            .layout(tree, &self.r, &Limits::new(Size::ZERO, self.size));
        el.as_widget_mut().operate(
            tree,
            Layout::new(&node),
            &self.r,
            &mut black_box::<T, ()>(op),
        );
    }
    /// The pixels of the frame at this time, four bytes each, `scale` of them in a row.
    pub fn frame(&mut self, a: &App, now: std::time::Instant, scale: u32) -> Vec<u8> {
        let redraw = Event::Window(iced::window::Event::RedrawRequested(now));
        // The first look builds the window.
        self.texts(a);
        self.send(a, &redraw, mouse::Cursor::Unavailable);
        let c = a.ink();
        let whole = Rectangle::with_size(self.size);
        let mut el = a.view();
        let tree = self.tree.as_mut().expect("a window that was drawn");
        tree.diff(&el);
        let limits = Limits::new(Size::ZERO, self.size);
        let node = el.as_widget_mut().layout(tree, &self.r, &limits);
        iced::advanced::Renderer::reset(&mut self.r, whole);
        el.as_widget().draw(
            tree,
            &mut self.r,
            &a.theme().unwrap_or(iced::Theme::Dark),
            &iced::advanced::renderer::Style { text_color: c.fg },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &whole,
        );
        let side = |v: f32| v as u32 * scale;
        let size = Size::new(side(self.size.width), side(self.size.height));
        self.r.screenshot(size, scale as f32, c.bg)
    }
    /// The messages an event leads to with the pointer at this place.
    pub fn send(&mut self, a: &App, event: &Event, pointer: mouse::Cursor) -> Vec<Msg> {
        let mut el = a.view();
        let tree = self.tree.as_mut().expect("a window that was drawn");
        tree.diff(&el);
        let node = el
            .as_widget_mut()
            .layout(tree, &self.r, &Limits::new(Size::ZERO, self.size));
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        el.as_widget_mut().update(
            tree,
            event,
            Layout::new(&node),
            pointer,
            &self.r,
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::with_size(self.size),
        );
        self.taken = shell.is_event_captured();
        self.redraw = shell.redraw_request();
        messages
    }
    /// Draws frames until nothing in the window asks for another change.
    pub fn settle(&mut self, a: &mut App) {
        for _ in 0..20 {
            let now = std::time::Instant::now();
            let frame = Event::Window(iced::window::Event::RedrawRequested(now));
            let messages = self.send(a, &frame, mouse::Cursor::Unavailable);
            if messages.is_empty() {
                return;
            }
            for msg in messages {
                let _ = a.update(msg);
            }
        }
        panic!("the window never comes to rest")
    }
    /// The same for what a message asks of the window itself, until nothing is left of it.
    pub fn come_to_rest(&mut self, a: &mut App) {
        for _ in 0..20 {
            let now = std::time::Instant::now();
            let frame = Event::Window(iced::window::Event::RedrawRequested(now));
            let messages = self.send(a, &frame, mouse::Cursor::Unavailable);
            if messages.is_empty() {
                return;
            }
            for msg in messages {
                let task = a.update(msg);
                for msg in self.carry(a, task) {
                    let _ = a.update(msg);
                }
            }
        }
        panic!("the window never comes to rest")
    }
    /// Does what a task asks of the window itself, such as moving the keyboard, and
    /// gives the messages this leads to. The rest of the task is thrown away.
    pub fn carry(&mut self, a: &App, task: iced::Task<Msg>) -> Vec<Msg> {
        use iced::futures::{FutureExt, StreamExt};
        use iced_runtime::{Action, task::into_stream};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let _inside = runtime.enter();
        let mut messages = Vec::new();
        let Some(mut stream) = into_stream(task) else {
            return messages;
        };
        // A batch of tasks may say "later" once although one of them is ready.
        let mut later = 0;
        while later < 8 {
            let action = match stream.next().now_or_never() {
                Some(Some(action)) => action,
                Some(None) => break,
                None => {
                    later += 1;
                    continue;
                }
            };
            later = 0;
            match action {
                Action::Widget(op) => {
                    let mut next = Some(op);
                    while let Some(mut op) = next.take() {
                        self.operate(a, &mut op);
                        if let Outcome::Chain(more) = op.finish() {
                            next = Some(more)
                        }
                    }
                }
                Action::Output(msg) => messages.push(msg),
                _ => {}
            }
        }
        messages
    }
    /// Turns the wheel over the middle of the chat; up is positive.
    pub fn wheel(&mut self, a: &mut App, pixels: f32) {
        let delta = mouse::ScrollDelta::Pixels { x: 0., y: pixels };
        let turn = Event::Mouse(mouse::Event::WheelScrolled { delta });
        let over = iced::Point::new(WINDOW.width * 0.6, WINDOW.height * 0.4);
        for msg in self.send(a, &turn, mouse::Cursor::Available(over)) {
            let _ = a.update(msg);
        }
        self.settle(a)
    }
    /// Where a text is in the window, as far as its lists are scrolled now. The
    /// first one that contains the words, or better one that says nothing else.
    pub fn spot(&mut self, a: &App, part: &str) -> Option<Rectangle> {
        struct Spot<'a> {
            part: &'a str,
            moved: iced::Vector,
            inner: iced::Vector,
            found: Option<Rectangle>,
            whole: bool,
        }
        impl Operation for Spot<'_> {
            fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
                let outer = self.moved;
                self.moved = outer + std::mem::take(&mut self.inner);
                each(self);
                self.moved = outer
            }
            fn scrollable(
                &mut self,
                _: Option<&Id>,
                _: Rectangle,
                _: Rectangle,
                moved: iced::Vector,
                _: &mut dyn Scrollable,
            ) {
                self.inner = moved
            }
            fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
                let whole = text == self.part;
                let better = self.found.is_none() || whole && !self.whole;
                if better && text.contains(self.part) {
                    self.found = Some(bounds - self.moved);
                    self.whole = whole
                }
            }
        }
        let mut spot = Spot {
            part,
            moved: Default::default(),
            inner: Default::default(),
            found: None,
            whole: false,
        };
        self.operate(a, &mut spot);
        spot.found
    }
    /// Where the container with this name is. It must not be in a list.
    pub fn place(&mut self, a: &App, name: &'static str) -> Option<Rectangle> {
        struct Place(Id, Option<Rectangle>);
        impl Operation for Place {
            fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
                each(self)
            }
            fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
                if id == Some(&self.0) {
                    self.1 = Some(bounds)
                }
            }
        }
        let mut place = Place(Id::new(name), None);
        self.operate(a, &mut place);
        place.1
    }
    /// The messages of a press on a text.
    pub fn clicked(&mut self, a: &App, part: &str) -> Vec<Msg> {
        let at = self.spot(a, part).expect("a text in the window").center();
        let events = [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ];
        let over = mouse::Cursor::Available(at);
        let each = |event| self.send(a, &Event::Mouse(event), over);
        events.into_iter().flat_map(each).collect()
    }
    /// Presses the number beside a line of a diff and lets it go.
    pub fn choose(&mut self, a: &mut App, code: &str) {
        let texts = self.texts(a);
        let part = texts.iter().find(|text| text.contains(code));
        let part = part.expect("a line in the window");
        // Lines of one kind are one text.
        let above = part.split('\n').take_while(|line| !line.contains(code));
        let (above, all) = (above.count() as f32, part.split('\n').count() as f32);
        let part = self.spot(a, part).expect("its place");
        let y = part.y + part.height * (above + 0.3) / all;
        let at = iced::Point::new(part.x - 30., y);
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            for msg in self.send(a, &Event::Mouse(event), mouse::Cursor::Available(at)) {
                let task = a.update(msg);
                self.carry(a, task);
            }
        }
    }
    /// Draws a window for the first time, then clicks on a text in it.
    pub fn settle_on(&mut self, a: &mut App, part: &str) {
        self.texts(a);
        self.settle(a);
        self.click(a, part)
    }
    /// Presses the left button on a text and lets it go.
    pub fn click(&mut self, a: &mut App, part: &str) {
        for msg in self.clicked(a, part) {
            let _ = a.update(msg);
        }
        self.settle(a)
    }
    /// The messages a key without a letter leads to.
    pub fn key(&mut self, a: &App, key: keyboard::key::Named, modifiers: Modifiers) -> Vec<Msg> {
        let event = Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(key),
            modified_key: Key::Named(key),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        });
        self.send(a, &event, mouse::Cursor::Unavailable)
    }
    /// A key press the way macOS reports it, with its letter as text even
    /// when Cmd is held; the messages it leads to.
    pub fn press(&mut self, a: &App, letter: &str, modifiers: Modifiers) -> Vec<Msg> {
        let key = Key::Character(letter.into());
        let event = Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: Some(letter.into()),
            repeat: false,
        });
        self.send(a, &event, mouse::Cursor::Unavailable)
    }
    /// Every text that can be reached now. What a dialog in front of the page
    /// covers is not among them.
    pub fn texts(&mut self, a: &App) -> Vec<String> {
        let mut found = Texts::default();
        self.operate(a, &mut found);
        found.0
    }
    /// The texts of one part that is built on its own.
    pub fn read(&mut self, mut part: crate::view::El<'_>) -> Vec<String> {
        let mut tree = Tree::new(&part);
        let limits = Limits::new(Size::ZERO, WINDOW);
        let node = part.as_widget_mut().layout(&mut tree, &self.r, &limits);
        let mut found = Texts::default();
        let at = Layout::new(&node);
        part.as_widget_mut()
            .operate(&mut tree, at, &self.r, &mut found);
        found.0
    }
    /// Gives the keyboard to the next thing that takes it, as Tab does.
    pub fn next(&mut self, a: &App) {
        let mut step: Box<dyn Operation<()>> = Box::new(focusable::focus_next());
        loop {
            self.operate(a, step.as_mut());
            // First it counts what there is.
            match step.finish() {
                Outcome::Chain(next) => step = next,
                _ => return,
            }
        }
    }
    /// What Enter does at every place that Tab leads to.
    pub fn stops(&mut self, a: &App) -> Vec<Msg> {
        self.texts(a);
        let mut count = focusable::count();
        self.operate(a, &mut count);
        let Outcome::Some(count) = count.finish() else {
            return Vec::new();
        };
        let enter = |_| {
            self.next(a);
            self.key(a, keyboard::key::Named::Enter, Modifiers::empty())
        };
        (0..count.total).flat_map(enter).collect()
    }
    pub fn focus(&mut self, a: &App) {
        self.operate(a, &mut focusable::focus::<()>(Id::new(COMPOSER)));
    }
    pub fn focused(&mut self, a: &App) -> bool {
        let mut op = focusable::is_focused(Id::new(COMPOSER));
        self.operate(a, &mut op);
        matches!(op.finish(), Outcome::Some(true))
    }
}

/// Does the work of a task and gives its answers. Nobody hears them yet.
pub fn answers(task: iced::Task<crate::app::Msg>) -> Vec<crate::app::Msg> {
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task::into_stream};
    let runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = { runtime }.enable_time().build().unwrap();
    runtime.block_on(async {
        let Some(mut stream) = into_stream(task) else {
            return Vec::new();
        };
        let mut told = Vec::new();
        while let Some(action) = stream.next().await {
            if let Action::Output(msg) = action {
                told.push(msg)
            }
        }
        told
    })
}
