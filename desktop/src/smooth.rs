//! Silky-smooth, frame-rate-independent wheel scrolling for iced `Scrollable` widgets.
//! Windows mouse wheels emit discrete `ScrollDelta::Lines` jumps; this wrapper converts
//! them into smooth exponential-decay pixel velocity while passing precision trackpad
//! `ScrollDelta::Pixels` straight through at 1:1 fidelity.
use crate::{app::Msg, view::El};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    window,
};
use std::time::Instant;

/// Pixels scrolled per discrete wheel line notch (matches modern browsers/editors).
const LINE_PX: f32 = 44.0;
/// Exponential smoothing speed (higher = snappier, lower = floatier; 18 feels silky at 60–240Hz).
const DECAY: f32 = 18.0;
/// Cap accumulated momentum so very rapid wheel spins stay controllable.
const MAX_PENDING: f32 = 900.0;
/// Snap remaining delta to zero below this threshold to avoid endless micro-redraws.
const EPSILON: f32 = 0.35;

#[derive(Default)]
struct State {
    pending_x: f32,
    pending_y: f32,
    last: Option<Instant>,
    shift: bool,
}

impl State {
    fn active(&self) -> bool {
        self.pending_x.abs() > 0.0 || self.pending_y.abs() > 0.0
    }
    fn reset(&mut self) {
        self.pending_x = 0.0;
        self.pending_y = 0.0;
        self.last = None;
    }
    /// With Shift the wheel goes sideways. A Mac turns the lines itself.
    fn turned(&self, x: f32, y: f32) -> (f32, f32) {
        match self.shift && !cfg!(target_os = "macos") {
            true => (y, x),
            false => (x, y),
        }
    }
    fn add_lines(&mut self, x: f32, y: f32) {
        // Flipping scroll direction cancels opposite momentum immediately for snappy feel.
        if (self.pending_y > 0.0 && y < 0.0) || (self.pending_y < 0.0 && y > 0.0) {
            self.pending_y = 0.0;
        }
        if (self.pending_x > 0.0 && x < 0.0) || (self.pending_x < 0.0 && x > 0.0) {
            self.pending_x = 0.0;
        }
        self.pending_x = (self.pending_x + x * LINE_PX).clamp(-MAX_PENDING, MAX_PENDING);
        self.pending_y = (self.pending_y + y * LINE_PX).clamp(-MAX_PENDING, MAX_PENDING);
    }
    fn step(&mut self, now: Instant) -> (f32, f32) {
        let dt = self.last.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev)
                .as_secs_f32()
                .clamp(0.001, 0.05)
        });
        self.last = Some(now);
        let alpha = 1.0 - (-dt * DECAY).exp();
        let take = |pending: &mut f32| -> f32 {
            if pending.abs() <= EPSILON {
                let rem = *pending;
                *pending = 0.0;
                rem
            } else {
                let d = *pending * alpha;
                *pending -= d;
                if pending.abs() <= EPSILON {
                    let rem = *pending;
                    *pending = 0.0;
                    d + rem
                } else {
                    d
                }
            }
        };
        let dx = take(&mut self.pending_x);
        let dy = take(&mut self.pending_y);
        if !self.active() {
            self.last = None;
        }
        (dx, dy)
    }
}

struct Smooth<'a> {
    content: El<'a>,
    enabled: bool,
    /// Hears at once that the wheel turns, and whether upwards.
    turns: Option<fn(bool) -> Msg>,
}

/// Wraps a scrollable element with smooth momentum wheel scrolling when `enabled` is true.
pub fn smooth<'a>(content: impl Into<El<'a>>, enabled: bool) -> El<'a> {
    turning(content, enabled, None)
}
/// The same, and says at the first turn of the wheel where it goes: the way itself is covered
/// a little later, and what grows meanwhile would take the reader back.
pub fn turning<'a>(
    content: impl Into<El<'a>>,
    enabled: bool,
    turns: Option<fn(bool) -> Msg>,
) -> El<'a> {
    let content = content.into();
    if !enabled {
        return content;
    }
    El::new(Smooth {
        content,
        enabled,
        turns,
    })
}

impl Widget<Msg, Theme, Renderer> for Smooth<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, r, op)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if self.enabled {
            match event {
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x, y },
                }) if cursor.is_over(layout.bounds()) => {
                    let (x, y) = state.turned(*x, *y);
                    state.add_lines(x, y);
                    if let Some(turns) = self.turns.filter(|_| y != 0.0) {
                        shell.publish(turns(y > 0.0))
                    }
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                    state.reset();
                }
                Event::Keyboard(iced::keyboard::Event::ModifiersChanged(held)) => {
                    state.shift = held.shift()
                }
                Event::Window(window::Event::RedrawRequested(now)) if state.active() => {
                    let (dx, dy) = state.step(*now);
                    if dx != 0.0 || dy != 0.0 {
                        let synthetic = Event::Mouse(mouse::Event::WheelScrolled {
                            delta: mouse::ScrollDelta::Pixels { x: dx, y: dy },
                        });
                        // Ensure child scrollable treats cursor as inside bounds while gliding.
                        let glide_cursor = if cursor.is_over(layout.bounds()) {
                            cursor
                        } else {
                            mouse::Cursor::Available(layout.bounds().center())
                        };
                        self.content.as_widget_mut().update(
                            &mut tree.children[0],
                            &synthetic,
                            layout,
                            glide_cursor,
                            r,
                            clipboard,
                            shell,
                            viewport,
                        );
                    }
                    if state.active() {
                        shell.request_redraw();
                    }
                }
                _ => {}
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, r, viewport, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn smooth_scroll_decays_to_exact_target_and_reverses_snappily() {
        let mut s = State::default();
        s.add_lines(0.0, -3.0);
        let mut now = Instant::now();
        let mut moved = 0.0f32;
        for _ in 0..80 {
            if !s.active() {
                break;
            }
            now += Duration::from_millis(16);
            moved += s.step(now).1;
        }
        assert!((moved - (-3.0 * LINE_PX)).abs() < 0.01, "moved={moved}");
        assert!(!s.active());
        // Reversing cancels opposite momentum immediately.
        s.add_lines(0.0, -3.0);
        s.add_lines(0.0, 1.0);
        assert!(s.pending_y > 0.0);
        s.shift = true;
        let sideways = !cfg!(target_os = "macos");
        assert_eq!(s.turned(0.0, 2.0) == (2.0, 0.0), sideways);
    }
}
