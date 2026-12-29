//! Single settings in the palette. A row says its name and what it does by itself, so
//! the list is made from the pages and no new row can be missed. One that was chosen
//! there is scrolled into view and stands out for a moment.
use super::{Leaf, PAGES, PREFERENCES};
use crate::{
    app::{App, Msg, SettingsTab},
    seek::plain,
    theme::{RADIUS, colors, surface},
    view::El,
};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree, operate,
            operation::{Outcome, Scrollable, scrollable},
            tree,
        },
    },
    widget::scrollable::AbsoluteOffset,
    window,
};
use std::{
    any::Any,
    time::{Duration, Instant},
};

/// So long a chosen row stands out, and so long that takes to go.
const SHOWN: Duration = Duration::from_millis(1800);
const GOES: Duration = Duration::from_millis(500);
/// How far the mark reaches over the words, sideways and upwards.
const AROUND: [f32; 2] = [8., 6.];

/// A row, to go there.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub tab: SettingsTab,
    pub title: String,
}
/// A row as the palette lists it.
pub(crate) struct Row {
    pub page: &'static Leaf,
    pub title: String,
    /// What it says besides its name.
    pub words: String,
}

impl Row {
    /// What it is found by, here and in the palette, each with its weight: its name, what
    /// it does and its page, in both languages, and what else people call it.
    pub(crate) fn names(&self) -> Vec<(String, f32)> {
        let english = |words: &str| crate::lang::table_of(words).unwrap_or_default();
        let names = [
            (&*self.title, 0.8),
            (english(&self.title), 0.7),
            (&self.words, 0.4),
            (english(&self.words), 0.35),
            (self.page.title, 0.3),
        ];
        let names = names.map(|(name, weight)| (plain(name), weight));
        let other = (super::search::other_words(&self.title), 0.5);
        let all = names.into_iter().chain([other]);
        all.filter(|(name, _)| !name.is_empty()).collect()
    }
}
impl Leaf {
    /// The same for the page itself.
    pub(super) fn names(&self) -> Vec<(String, f32)> {
        let english = crate::lang::table_of(self.title).unwrap_or_default();
        let names = [(self.title, 0.85), (english, 0.75), (self.words, 0.45)];
        names.map(|(name, weight)| (plain(name), weight)).into()
    }
}

/// What a row says, and how strongly it stands out.
struct Spot {
    title: String,
    words: String,
    lit: bool,
    since: Option<Instant>,
    part: f32,
}
impl Spot {
    fn light(&mut self, on: bool) {
        (self.lit, self.since) = (on, None);
        self.part = if on { 1. } else { 0. }
    }
}
struct Named<'a> {
    title: String,
    words: String,
    content: El<'a>,
}
/// A row of the settings with the name and the words it is found by.
pub(crate) fn named<'a>(
    title: impl Into<String>,
    words: impl Into<String>,
    content: impl Into<El<'a>>,
) -> El<'a> {
    El::new(Named {
        title: title.into(),
        words: words.into(),
        content: content.into(),
    })
}
fn part(passed: Duration) -> f32 {
    let going = passed.saturating_sub(SHOWN);
    (1. - going.as_secs_f32() / GOES.as_secs_f32()).max(0.)
}
/// The rows of a page that nobody has drawn yet.
fn collect(tree: &Tree, page: &'static Leaf, rows: &mut Vec<Row>) {
    if tree.tag == tree::Tag::of::<Spot>() {
        let spot = tree.state.downcast_ref::<Spot>();
        rows.push(Row {
            page,
            title: spot.title.clone(),
            words: spot.words.clone(),
        });
        return;
    }
    tree.children
        .iter()
        .for_each(|child| collect(child, page, rows))
}

impl App {
    /// The rows of the pages that hold settings, as they are there now. The other pages
    /// are about programs, computers and numbers.
    pub(crate) fn setting_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for page in PAGES.iter().filter(|leaf| leaf.tab.is_some()) {
            let content = self.settings_page(page, false, self.ink());
            collect(&Tree::new(&content), page, &mut rows)
        }
        rows
    }
    pub(crate) fn show_setting(&mut self, goal: Goal) -> Task<Msg> {
        let open = self.apply(Msg::Preferences(goal.tab));
        let seek = Seek {
            title: goal.title,
            page: None,
            row: None,
        };
        Task::batch([open, operate(seek).discard()])
    }
}
/// Finds a row on the open page, lights it and scrolls to it.
struct Seek {
    title: String,
    page: Option<(Rectangle, Vector)>,
    row: Option<Rectangle>,
}
impl Seek {
    /// How far to scroll, when the row is not whole in view.
    fn way(&self) -> Option<f32> {
        let ((view, moved), row) = self.page.zip(self.row)?;
        let (top, end) = (row.y - view.y, row.y - view.y + row.height);
        let seen = top >= moved.y + AROUND[1] && end + AROUND[1] <= moved.y + view.height;
        // With some of the page above it, so that one sees where it belongs.
        (!seen).then(|| (top - view.height * 0.3).max(0.))
    }
}
impl Operation for Seek {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        view: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(PREFERENCES)) {
            self.page = Some((view, moved))
        }
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(spot) = state.downcast_mut::<Spot>() {
            let this = spot.title == self.title;
            spot.light(this);
            if this {
                self.row = Some(bounds)
            }
        }
    }
    fn finish(&self) -> Outcome<()> {
        let to = self.way().map(|y| AbsoluteOffset {
            x: None,
            y: Some(y),
        });
        to.map_or(Outcome::None, |to| {
            Outcome::Chain(Box::new(scrollable::scroll_to(Id::new(PREFERENCES), to)))
        })
    }
}

impl Widget<Msg, Theme, Renderer> for Named<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Spot>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Spot {
            title: self.title.clone(),
            words: self.words.clone(),
            lit: false,
            since: None,
            part: 0.,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let spot = tree.state.downcast_mut::<Spot>();
        if spot.title != self.title {
            // Another row stands at this place now.
            spot.title.clone_from(&self.title);
            spot.light(false)
        }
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
        let part = tree.state.downcast_ref::<Spot>().part;
        if part > 0. {
            let c = colors(theme);
            let [side, over] = AROUND;
            let look = surface(c.mint, c.mint, RADIUS);
            let quad = renderer::Quad {
                bounds: layout.bounds().expand(iced::Padding::from([over, side])),
                border: look.border.color(c.mint.scale_alpha(0.55 * part)),
                ..Default::default()
            };
            r.fill_quad(quad, c.mint.scale_alpha(0.12 * part))
        }
        let content = self.content.as_widget();
        content.draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        op.custom(None, layout.bounds(), tree.state.downcast_mut::<Spot>());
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
        let spot = tree.state.downcast_mut::<Spot>();
        // A picture is taken of one frame.
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && spot.lit
            && !cfg!(feature = "visual-test")
        {
            let since = *spot.since.get_or_insert(*now);
            let passed = now.saturating_duration_since(since);
            spot.part = part(passed);
            spot.lit = spot.part > 0.;
            if passed < SHOWN {
                shell.request_redraw_at(since + SHOWN)
            } else if spot.lit {
                shell.request_redraw()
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
mod tests;
