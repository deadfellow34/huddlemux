//! The pointer and the keyboard of the window, handed on to the page. While the page is
//! busy only the newest place of the pointer is kept, so nothing lags behind for long.
use super::{Page, Wait};
use crate::preview::{
    engine::{Button, News, Order, Port, Press, Spot},
    keys::Key,
};
use serde_json::{Value, json};

/// The marked words of the page or of its field. A password is not told.
pub const MARKED: &str = "(() => { const a = document.activeElement; if (a && (a.tagName === 'TEXTAREA' || a.tagName === 'INPUT' && a.type !== 'password') && a.selectionStart != null && a.selectionEnd > a.selectionStart) return a.value.slice(a.selectionStart, a.selectionEnd).slice(0, 1000000); return String(getSelection() || '').slice(0, 1000000) })()";

/// One of a kind is on its way, and the newest one waits.
#[derive(Debug, Default)]
pub struct Flow<T> {
    busy: bool,
    next: Option<T>,
}
impl<T> Flow<T> {
    /// The one to send now, if the last one has arrived.
    pub fn offer(&mut self, one: T) -> Option<T> {
        if std::mem::replace(&mut self.busy, true) {
            self.next = Some(one);
            return None;
        }
        Some(one)
    }
    /// The last one has arrived. The one to send after it.
    pub fn done(&mut self) -> Option<T> {
        let next = self.next.take();
        self.busy = next.is_some();
        next
    }
}
/// How the page wants the pointer to look, as far as the window has such a look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hand {
    #[default]
    Arrow,
    Link,
    Text,
}
impl Hand {
    pub fn read(name: &Value) -> Self {
        match name.as_str() {
            Some("pointer") => Self::Link,
            Some("text" | "vertical-text") => Self::Text,
            _ => Self::Arrow,
        }
    }
    /// "auto" is a line over words that can be marked.
    fn ask(x: f32, y: f32) -> String {
        format!(
            "((x, y) => {{ const e = document.elementFromPoint(x, y); if (!e) return ''; const c = getComputedStyle(e).cursor; if (c !== 'auto') return c; if (e.closest('a[href]')) return 'pointer'; if (/^(TEXTAREA|INPUT)$/.test(e.tagName)) return /^(button|submit|reset|checkbox|radio|range|color|file|image)$/.test(e.type) ? '' : 'text'; const p = document.caretRangeFromPoint(x, y); const n = p && p.startContainer; if (!n || n.nodeType !== 3 || getComputedStyle(e).userSelect === 'none') return ''; const r = document.createRange(); r.selectNodeContents(n); return [...r.getClientRects()].some(b => x >= b.left && x <= b.right && y >= b.top && y <= b.bottom) ? 'text' : '' }})({x:.1},{y:.1})"
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Move,
    Wheel,
}
#[derive(Default)]
pub struct Input {
    moves: Flow<Spot>,
    wheel: Flow<(Spot, f32, f32)>,
    pub look: Flow<(f32, f32)>,
    hover: Flow<(f32, f32)>,
    hand: Hand,
}
fn mouse(kind: &str, at: Spot) -> Value {
    json!({
        "type": kind, "x": at.x, "y": at.y, "modifiers": at.held, "pointerType": "mouse",
        "buttons": u8::from(at.drags), "button": if at.drags { "left" } else { "none" },
    })
}
impl<P: Port> Page<P> {
    fn mouse(&mut self, ask: Value, wait: Wait) {
        self.ask("Input.dispatchMouseEvent", ask, wait)
    }
    fn moves(&mut self, at: Spot) {
        self.mouse(mouse("mouseMoved", at), Wait::Input(Kind::Move))
    }
    fn hover(&mut self, (x, y): (f32, f32)) {
        let ask = self.own_script(&Hand::ask(x, y));
        self.ask("Runtime.evaluate", ask, Wait::Hand)
    }
    /// The page has said how the pointer looks at the last place.
    pub(super) fn points(&mut self, hand: Hand) {
        if std::mem::replace(&mut self.input.hand, hand) != hand {
            self.port.tell(News::Hand(hand))
        }
        if let Some(at) = self.input.hover.done() {
            self.hover(at)
        }
    }
    fn wheels(&mut self, (at, x, y): (Spot, f32, f32)) {
        let mut ask = mouse("mouseWheel", at);
        (ask["deltaX"], ask["deltaY"]) = (x.into(), y.into());
        self.mouse(ask, Wait::Input(Kind::Wheel))
    }
    pub(super) fn input_done(&mut self, kind: Kind) {
        match kind {
            Kind::Move => {
                if let Some(at) = self.input.moves.done() {
                    self.moves(at)
                }
            }
            Kind::Wheel => {
                if let Some(turn) = self.input.wheel.done() {
                    self.wheels(turn)
                }
            }
        }
    }
    pub(super) fn touch(&mut self, order: Order) {
        // Without a page there is nobody who would ever say that it has arrived.
        if self.session.is_none() {
            return;
        }
        match order {
            Order::Move(at) => {
                if !at.drags
                    && let Some(at) = self.input.hover.offer((at.x, at.y))
                {
                    self.hover(at)
                }
                if let Some(at) = self.input.moves.offer(at) {
                    self.moves(at)
                }
            }
            Order::Press(press, button, clicks, at) => {
                // The page sees the pointer arrive before it is pressed.
                if let Some(last) = self.input.moves.next.take() {
                    self.mouse(mouse("mouseMoved", last), Wait::Nothing)
                }
                let mut ask = mouse(
                    match press {
                        Press::Down => "mousePressed",
                        Press::Up => "mouseReleased",
                    },
                    at,
                );
                let (name, bit) = match button {
                    Button::Left => ("left", 1),
                    Button::Right => ("right", 2),
                    Button::Middle => ("middle", 4),
                };
                ask["button"] = name.into();
                ask["buttons"] = if press == Press::Down { bit } else { 0 }.into();
                ask["clickCount"] = clicks.into();
                self.mouse(ask, Wait::Nothing)
            }
            Order::Wheel(at, x, y) => {
                let (ox, oy) = self.input.wheel.next.map_or((0., 0.), |(_, x, y)| (x, y));
                if let Some(turn) = self.input.wheel.offer((at, x + ox, y + oy)) {
                    self.wheels(turn)
                }
            }
            Order::Key(key) => self.key(&key, &[]),
            Order::Type(text) => self.call("Input.insertText", json!({"text": text})),
            _ => {}
        }
    }
    fn key(&mut self, key: &Key, commands: &[&str]) {
        let kind = match (key.down, &key.text) {
            (false, _) => "keyUp",
            (true, Some(_)) => "keyDown",
            (true, None) => "rawKeyDown",
        };
        let mut ask = json!({
            "type": kind, "key": key.key, "code": key.code, "modifiers": key.held,
            "windowsVirtualKeyCode": key.number, "autoRepeat": key.repeat,
        });
        if let Some(text) = &key.text {
            ask["text"] = text.as_str().into()
        }
        if !commands.is_empty() {
            ask["commands"] = json!(commands)
        }
        self.call("Input.dispatchKeyEvent", ask)
    }
    /// The words are in the clipboard of the window. The page takes them out.
    pub(super) fn cut(&mut self) {
        let mut key = Key {
            down: true,
            key: "x".into(),
            code: "KeyX".into(),
            number: 88,
            held: 2,
            ..Key::default()
        };
        self.key(&key, &["cut"]);
        key.down = false;
        self.key(&key, &[])
    }
}
