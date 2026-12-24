//! What the tests of this module look at instead of a window.
use crate::{
    chat::Chat,
    connection::Connection,
    hud::Hud,
    mode::Mode,
    stream::{Event, Sink},
};

pub(crate) struct Window {
    hud: Hud,
    pub stopped: bool,
    /// Notices and modes in the order they came.
    pub told: Vec<String>,
}
impl Window {
    pub fn new() -> Self {
        let chat = Chat::at(Connection::Codex, "/".into(), None).unwrap();
        Self {
            hud: Hud::new(&chat, &Default::default()),
            stopped: false,
            told: vec![],
        }
    }
    pub fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.told)
    }
}
impl Sink for Window {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, _: &str) {}
    fn cancelled(&self) -> bool {
        self.stopped
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::Mode(mode) => self.told.push(mode.map_or("?", Mode::name).into()),
            Event::Notice(text) => self.told.push(text),
            _ => (),
        }
    }
}
