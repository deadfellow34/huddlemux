//! A light goes over the words of what is running, so that the eye sees that something
//! happens there. It is the colour of the ground that passes over them.
use crate::{app::Msg, theme::Ink, view::El};
use iced::{
    Background, Color, Event, Length, Radians, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    gradient::Linear,
    window,
};
use std::{
    f32::consts::FRAC_PI_2,
    sync::LazyLock,
    time::{Duration, Instant},
};

/// From one light to the next. All of them go together.
const ROUND: Duration = Duration::from_millis(2200);
/// How long it is on its way. The rest of the round costs nothing.
const WAY: Duration = Duration::from_millis(1300);
/// So smooth is enough for something so soft.
const FRAME: Duration = Duration::from_millis(33);
const WIDTH: f32 = 72.;
const DEPTH: f32 = 0.72;

/// How long the lights of this window go already.
fn since(now: Instant) -> Duration {
    static BEGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    now.saturating_duration_since(*BEGIN)
}
/// How far the light has come, from 0 to 1. None between two of them.
fn way(since: Duration) -> Option<f32> {
    let now = since.as_millis() % ROUND.as_millis();
    let part = now as f32 / WAY.as_millis() as f32;
    (part < 1.).then_some(part)
}
/// How long until something looks different.
fn next(since: Duration) -> Duration {
    match way(since) {
        Some(_) => FRAME,
        None => ROUND - Duration::from_millis((since.as_millis() % ROUND.as_millis()) as u64),
    }
}

/// Where the light stands now.
struct Light(Option<f32>);
struct Gleam<'a> {
    content: El<'a>,
    ground: Color,
}
/// `on`: whether it moves at all. `ground` is what stands behind the words.
pub(crate) fn gleam<'a>(content: impl Into<El<'a>>, on: bool, ground: Color) -> El<'a> {
    let content = content.into();
    match on {
        true => El::new(Gleam { content, ground }),
        false => content,
    }
}
impl crate::app::App {
    /// Something that runs has a light.
    pub(crate) fn gleams<'a>(&self, content: impl Into<El<'a>>, runs: bool, c: Ink) -> El<'a> {
        gleam(content, runs && self.lit(), c.bg)
    }
    /// A window that nobody looks at rests, and so does a chat that waits for the user.
    pub(crate) fn lit(&self) -> bool {
        self.focused && self.moves() && self.current().wants().is_none()
    }
}

impl Widget<Msg, Theme, Renderer> for Gleam<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Light>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Light(None))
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
        let below = &tree.children[0];
        content.draw(below, r, theme, style, layout, cursor, viewport);
        let bounds = layout.bounds();
        let Light(Some(way)) = *tree.state.downcast_ref::<Light>() else {
            return;
        };
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let band = Rectangle {
            x: bounds.x - WIDTH + (bounds.width + WIDTH) * way,
            width: WIDTH,
            ..bounds
        };
        let clear = self.ground.scale_alpha(0.);
        let light = Linear::new(Radians(FRAC_PI_2))
            .add_stop(0., clear)
            .add_stop(0.5, self.ground.scale_alpha(DEPTH))
            .add_stop(1., clear);
        let quad = renderer::Quad {
            bounds: band,
            ..Default::default()
        };
        r.with_layer(seen, |r| {
            r.fill_quad(quad, Background::Gradient(light.into()))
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && layout.bounds().intersects(viewport)
        {
            let since = since(*now);
            *tree.state.downcast_mut::<Light>() = Light(way(since));
            shell.request_redraw_at(*now + next(since))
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
    use crate::{app::App, testing::Window};

    #[test]
    fn a_light_goes_over_once_and_then_the_window_rests() {
        let ms = Duration::from_millis;
        assert_eq!(way(ms(0)), Some(0.));
        assert!(way(ms(650)).is_some_and(|part| (part - 0.5).abs() < 0.01));
        assert_eq!((way(WAY), next(WAY)), (None, ROUND - WAY));
        assert_eq!((next(ms(5)), way(ROUND)), (FRAME, Some(0.)));
        assert_eq!(next(ROUND * 3 + WAY + ms(100)), ROUND - WAY - ms(100));
    }
    #[test]
    fn only_what_runs_in_a_window_with_focus_has_a_light() {
        let mut a = App::new().0;
        let lit = |a: &App, runs| {
            let words = a.gleams(iced::widget::space(), runs, a.ink());
            words.as_widget().tag() == tree::Tag::of::<Light>()
        };
        let moves = !cfg!(feature = "visual-test");
        assert_eq!((lit(&a, true), lit(&a, false)), (moves, false));
        a.focused = false;
        assert!(!lit(&a, true));
        a.focused = true;
        let id = a.current().id;
        let ask =
            crate::worker::Request::new(id, 0, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
        a.tab().pending.push(ask);
        assert!(!lit(&a, true), "the chat waits for the user");
        a.tab().pending.clear();
        assert_eq!(lit(&a, true), moves);
        let _ = a.update(Msg::Calm(true));
        assert!(!lit(&a, true));
    }
    #[test]
    fn the_light_dims_the_words_that_it_passes_and_nothing_else() {
        if cfg!(feature = "visual-test") {
            return;
        }
        let mut a = App::new().0;
        a.left = false;
        a.tab().begin_attempt("Paketleri incele.".into(), None);
        a.tab().busy = true;
        let mut w = Window::new();
        w.texts(&a);
        // A round long after everything has come to its place.
        let start = Instant::now();
        let round =
            start + ROUND * 4 - (since(start).as_millis() % 2200) as u32 * Duration::from_millis(1);
        let mut frame = |ms| w.frame(&a, round + Duration::from_millis(ms), 1);
        // The clock of the answer goes on, so a second can pass between two looks.
        let still = (0..5).any(|_| frame(1500) == frame(1600));
        assert!(still, "between two lights nothing moves");
        let (rest, half) = (frame(1500), frame(650));
        let other =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
        let dimmed = other(&rest, &half);
        assert!((20..6000).contains(&dimmed), "{dimmed} pixels");
    }
    #[test]
    fn a_light_goes_on_behind_a_menu() {
        if cfg!(feature = "visual-test") {
            return;
        }
        use iced::window::RedrawRequest;
        let mut a = App::new().0;
        a.tab().begin_attempt("Paketleri incele.".into(), None);
        a.tab().busy = true;
        let _ = a.update(Msg::Menu(crate::app::Menu::Providers));
        let mut w = Window::new();
        // The menu itself has come to its place.
        let now = Instant::now();
        w.frame(&a, now, 1);
        w.frame(&a, now + ROUND, 1);
        w.frame(&a, now + ROUND * 2, 1);
        assert!(matches!(w.redraw, RedrawRequest::At(_)), "{:?}", w.redraw);
        a.focused = false;
        w.frame(&a, now + ROUND * 3, 1);
        assert_ne!(w.redraw, RedrawRequest::NextFrame);
    }
}
