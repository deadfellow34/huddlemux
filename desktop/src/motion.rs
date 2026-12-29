//! What appears slides the last bit of its way and gets clear on it, so the eye sees where
//! it comes from. Only the drawing moves: a press hits the right place at once. Whoever
//! has asked the system for less motion sees everything in its place.
use crate::{
    app::{App, Msg, blocking},
    theme::Ink,
    view::El,
};
use iced::{
    Border, Color, Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    window,
};
use std::time::{Duration, Instant};

mod gleam;
mod turned;
pub(crate) use gleam::gleam;
pub(crate) use turned::Turned;

const TIME: Duration = Duration::from_millis(280);

/// When it was drawn first, and how much of the way is left.
struct Way {
    since: Option<Instant>,
    left: f32,
}
/// What lies over something that is not all there yet: the colour behind its words, and how
/// round its corners are.
#[derive(Clone, Copy)]
pub(crate) struct Veil(pub Color, pub f32);
impl Veil {
    /// For a card over the page, see `navigation::card`.
    pub fn card(c: Ink) -> Self {
        Self(c.layer, 16.)
    }
}
struct Arrives<'a> {
    content: El<'a>,
    from: f32,
    veil: Veil,
    since: Option<Instant>,
    /// Without a time it stands in its place.
    rests: bool,
}
/// Silky cubic ease-out: snappy start, feather-soft settle.
fn left(passed: Duration) -> f32 {
    let gone = (passed.as_secs_f32() / TIME.as_secs_f32()).min(1.);
    (1. - gone).powi(3)
}

impl App {
    pub(crate) fn moves(&self) -> bool {
        // A picture is taken of one frame.
        self.prefs.motion && !self.calm && !cfg!(feature = "visual-test")
    }
    /// It comes from so far below its place, or from above with a negative number.
    pub(crate) fn arrives<'a>(&self, content: impl Into<El<'a>>, from: f32, veil: Veil) -> El<'a> {
        self.arrives_at(content, from, veil, None)
    }
    /// The same for something that is drawn anew whenever it scrolls into view.
    pub(crate) fn arrives_at<'a>(
        &self,
        content: impl Into<El<'a>>,
        from: f32,
        veil: Veil,
        since: Option<Instant>,
    ) -> El<'a> {
        let content = content.into();
        if !self.moves() {
            return content;
        }
        El::new(Arrives {
            content,
            from,
            veil,
            since,
            rests: false,
        })
    }
    /// The same for something that is there also without a time. It is wrapped in any case, so
    /// that nothing in it loses its state when it has come or when the motion is switched.
    pub(crate) fn settles<'a>(
        &self,
        content: impl Into<El<'a>>,
        from: f32,
        veil: Veil,
        since: Option<Instant>,
    ) -> El<'a> {
        El::new(Arrives {
            content: content.into(),
            from,
            veil,
            since: since.filter(|_| self.moves()),
            rests: true,
        })
    }
}

/// Asks the system whether it should show less motion.
pub(crate) fn ask() -> Task<Msg> {
    if cfg!(test) {
        Task::none()
    } else if cfg!(any(windows, target_os = "macos")) {
        Task::done(Msg::Calm(calm()))
    } else {
        blocking(calm, Msg::Calm)
    }
}
#[cfg(target_os = "macos")]
fn calm() -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    let Some(class) = AnyClass::get(c"NSWorkspace") else {
        return false;
    };
    // SAFETY: plain getters of AppKit with these types, on the main thread.
    unsafe {
        let space: *mut AnyObject = msg_send![class, sharedWorkspace];
        !space.is_null() && msg_send![space, accessibilityDisplayShouldReduceMotion]
    }
}
#[cfg(windows)]
fn calm() -> bool {
    use windows::Win32::{
        Foundation::TRUE,
        UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
    };
    let mut shown = TRUE;
    let place = (&raw mut shown).cast();
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: this question writes one BOOL to the place it is given.
    let told = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(place), flags) };
    told.is_ok() && !shown.as_bool()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn calm() -> bool {
    let what = ["get", "org.gnome.desktop.interface", "enable-animations"];
    let told = std::process::Command::new("gsettings")
        .args(what)
        .stdin(std::process::Stdio::null())
        .output();
    told.is_ok_and(|told| told.stdout.trim_ascii() == b"false")
}

impl Widget<Msg, Theme, Renderer> for Arrives<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Way>()
    }
    fn state(&self) -> tree::State {
        let there = self.since.map_or(self.rests, |at| at.elapsed() >= TIME);
        tree::State::new(Way {
            since: self.since,
            left: if there { 0. } else { 1. },
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content])
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], r, limits)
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
        let content = self.content.as_widget();
        let tree_ = &tree.children[0];
        let left = tree.state.downcast_ref::<Way>().left;
        if left == 0. {
            return content.draw(tree_, r, theme, style, layout, cursor, viewport);
        }
        // Sub-pixel 0.25px quantization avoids harsh 1px stepping on HiDPI/120Hz displays.
        let way = (self.from * left * 4.).round() / 4.;
        let (Veil(color, round), bounds) = (self.veil, layout.bounds());
        r.with_translation(Vector::new(0., way), |r| {
            content.draw(tree_, r, theme, style, layout, cursor, viewport);
            // The frame around it does not move along.
            let frame = *viewport + Vector::new(0., -way);
            let Some(seen) = bounds.intersection(&frame) else {
                return;
            };
            let veil = renderer::Quad {
                bounds,
                border: Border::default().rounded(round),
                ..Default::default()
            };
            r.with_layer(seen, |r| r.fill_quad(veil, color.scale_alpha(left)))
        })
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, r, op)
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let way = tree.state.downcast_mut::<Way>();
            if self.since.is_some() && way.since != self.since {
                // Another message stands at this place of the list now.
                way.since = self.since;
                way.left = 1.
            }
            if way.left > 0. {
                let since = *way.since.get_or_insert(*now);
                way.left = left(now.saturating_duration_since(since));
                if way.left > 0. {
                    shell.request_redraw()
                }
            }
        }
        let content = self.content.as_widget_mut();
        let tree = &mut tree.children[0];
        content.update(tree, event, layout, cursor, r, clipboard, shell, viewport)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(&mut tree.children[0], layout, r, viewport, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_slows_down_and_stands_still() {
        let at = |ms| left(Duration::from_millis(ms));
        assert_eq!((at(0), at(TIME.as_millis() as u64), at(5000)), (1., 0., 0.));
        assert!(at(40) - at(80) > at(80) - at(120));
    }
    #[test]
    fn whoever_wants_less_motion_gets_none() {
        let mut a = App::new().0;
        let wraps = |a: &App| {
            let card = a.arrives(iced::widget::space(), 8., Veil(Color::BLACK, 0.));
            card.as_widget().tag() == tree::Tag::of::<Way>()
        };
        assert_eq!(wraps(&a), !cfg!(feature = "visual-test"));
        let _ = a.update(Msg::Calm(true));
        assert!(!wraps(&a));
        let _ = a.update(Msg::Calm(false));
        let _ = a.update(crate::preferences::Set::Motion(false).into());
        assert!(!wraps(&a));
    }
}
