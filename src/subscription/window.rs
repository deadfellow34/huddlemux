//! What the tests of this module look at instead of a window.
use crate::{
    chat::Chat,
    connection::Connection,
    hud::Hud,
    mode::Mode,
    servers::{Order, Server},
    stream::{Answer, Ask, Event, Sink, Steering},
};

pub(crate) struct Window {
    hud: Hud,
    pub stopped: bool,
    /// Notices and modes in the order they came.
    pub told: Vec<String>,
    /// All events as they came.
    pub events: Vec<String>,
    /// The answer, with each remark in brackets where it came.
    pub said: String,
    /// What the user says into the turn.
    pub direction: Option<String>,
    pub steers: Vec<Steering>,
    /// The cards, and whether the user says yes to them.
    pub asked: Vec<String>,
    pub allows: bool,
    /// Which of them only the user may answer, whatever the mode is.
    pub unsure: Vec<bool>,
    /// What happens while the first of them is open.
    pub meanwhile: Option<Box<dyn FnOnce()>>,
    /// The servers as they were told last, and what the user wants of one.
    pub servers: Vec<Server>,
    pub order: Option<Order>,
}
impl Window {
    pub fn new() -> Self {
        let chat = Chat::at(Connection::Codex, "/".into(), None).unwrap();
        Self {
            hud: Hud::new(&chat, &Default::default()),
            stopped: false,
            told: vec![],
            events: vec![],
            said: String::new(),
            direction: None,
            steers: vec![],
            asked: vec![],
            allows: false,
            unsure: vec![],
            meanwhile: None,
            servers: vec![],
            order: None,
        }
    }
    pub fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.told)
    }
}
impl Sink for Window {
    fn steering(&mut self, state: Steering) {
        self.steers.push(state)
    }
    fn take_direction(&mut self) -> Option<String> {
        self.direction.take()
    }
    fn take_server(&mut self) -> Option<Order> {
        self.order.take()
    }
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        self.said.push_str(text)
    }
    fn cancelled(&self) -> bool {
        self.stopped
    }
    fn ask(&mut self, ask: &Ask, _: &mut dyn FnMut() -> bool) -> Answer {
        self.asked.push(ask.detail.clone());
        self.unsure.push(ask.unsure);
        if let Some(happens) = self.meanwhile.take() {
            happens()
        }
        match self.allows {
            true => Answer::Allow,
            false => Answer::Deny,
        }
    }
    fn event(&mut self, e: Event) {
        self.events.push(format!("{e:?}"));
        match e {
            Event::Mode(mode) => self.told.push(mode.map_or("?", Mode::name).into()),
            Event::Notice(text) => self.told.push(text),
            Event::Servers(rows) => self.servers = rows,
            Event::Remark(text) if !text.is_empty() => self.said.push_str(&format!("[{text}]")),
            _ => (),
        }
    }
}

/// One turn of Claude Code that says these lines, and what the window hears of it.
#[cfg(unix)]
pub(super) fn claude(lines: &[&str]) -> (Result<(), String>, Window) {
    let script = format!("read ask; printf '%s\\n' '{}'; read end", lines.join("' '"));
    let mut claude = super::codex_stop::tests::conn(&script);
    claude.provider = super::Provider::Claude;
    let mut window = Window::new();
    let result = claude.claude_turn("dene", r#""dene""#, &mut window);
    (result, window)
}
/// The last line of a turn that went well and has said nothing.
#[cfg(unix)]
pub(super) const DONE: &str =
    r#"{"type":"result","subtype":"success","is_error":false,"session_id":"d","result":""}"#;
