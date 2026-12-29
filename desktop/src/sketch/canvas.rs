//! The picture that somebody draws on, and the keys for it.
use super::{
    Act,
    raster::Look,
    shape::{Dot, Tool},
};
use crate::{
    app::Msg,
    mosaic::{Area, Mosaic},
    theme::{Ink, colors},
    view::El,
};
use iced::{
    Color, Event, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse,
        renderer::{self, Quad},
        widget::{Tree, tree},
    },
    keyboard::{self, Key, Modifiers, key::Named},
};

pub struct Canvas {
    pub mosaic: Mosaic,
    pub look: Look,
    /// Pixels of the screen for one point of the window.
    pub scale: f32,
    pub tool: Tool,
    /// The part that would stay after a crop.
    pub crop: Option<Area>,
    /// A field takes the letters now.
    pub writes: bool,
}
#[derive(Default)]
struct State {
    draws: bool,
}
/// What a key does here.
fn meant(key: &Key, m: Modifiers) -> Option<Act> {
    let command = m.command() && !m.alt();
    match key.as_ref() {
        Key::Named(Named::Enter) => Some(Act::Done),
        Key::Named(Named::Delete | Named::Backspace) if m.is_empty() => Some(Act::Undo),
        Key::Character("z" | "Z") if command && m.shift() => Some(Act::Redo),
        Key::Character("z" | "Z") if command => Some(Act::Undo),
        Key::Character("y" | "Y") if command => Some(Act::Redo),
        Key::Character(sign) if m.is_empty() => {
            let at = sign.parse::<usize>().ok()?.checked_sub(1)?;
            Tool::ALL.get(at).copied().map(Act::Tool)
        }
        _ => None,
    }
}
impl Canvas {
    /// In the middle, on the grid of the screen.
    fn place(&self, bounds: Rectangle) -> Rectangle {
        let (w, h) = self.look.size();
        let size = Size::new(w as f32 / self.scale, h as f32 / self.scale);
        let grid = |v: f32| (v * self.scale).round() / self.scale;
        let corner = Point::new(
            grid(bounds.x + (bounds.width - size.width) / 2.),
            grid(bounds.y + (bounds.height - size.height) / 2.),
        );
        Rectangle::new(corner, size)
    }
    fn dot(&self, at: Point, place: Rectangle) -> Dot {
        let by = self.scale / self.look.scale;
        let Area { x, y, w, h } = self.look.crop;
        Dot {
            x: x as f32 + ((at.x - place.x) * by).clamp(0., w as f32),
            y: y as f32 + ((at.y - place.y) * by).clamp(0., h as f32),
        }
    }
    /// What would go is dark, and what stays has a frame.
    fn veil(&self, r: &mut Renderer, place: Rectangle, crop: Area, c: Ink) {
        let by = self.look.scale / self.scale;
        let from = self.look.crop;
        let own = Rectangle {
            x: place.x + (crop.x as f32 - from.x as f32) * by,
            y: place.y + (crop.y as f32 - from.y as f32) * by,
            width: crop.w as f32 * by,
            height: crop.h as f32 * by,
        };
        let (right, low) = (own.x + own.width, own.y + own.height);
        let parts = [
            (place.x, place.y, place.width, own.y - place.y),
            (place.x, low, place.width, place.y + place.height - low),
            (place.x, own.y, own.x - place.x, own.height),
            (right, own.y, place.x + place.width - right, own.height),
        ];
        for (x, y, width, height) in parts {
            if width > 0. && height > 0. {
                let bounds = Rectangle {
                    x,
                    y,
                    width,
                    height,
                };
                let part = Quad {
                    bounds,
                    ..Quad::default()
                };
                r.fill_quad(part, Color::BLACK.scale_alpha(0.55))
            }
        }
        let frame = Quad {
            bounds: own,
            border: iced::Border::default().width(1.5).color(c.send),
            ..Quad::default()
        };
        r.fill_quad(frame, Color::TRANSPARENT)
    }
}
impl Widget<Msg, Theme, Renderer> for Canvas {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        if shell.is_event_captured() {
            return;
        }
        let state = tree.state.downcast_mut::<State>();
        let place = self.place(layout.bounds());
        let mut act = |act: Act| {
            shell.publish(act.into());
            shell.capture_event()
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                // A little beside the edge still means the edge.
                if let Some(at) = cursor.position_over(place.expand(10.)) {
                    state.draws = true;
                    act(Act::Down(self.dot(at, place)))
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.draws => {
                if let Some(at) = cursor.position() {
                    act(Act::Move(self.dot(at, place)))
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.draws => {
                state.draws = false;
                act(Act::Up)
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if !self.writes && !state.draws =>
            {
                if let Some(own) = meant(key, *modifiers) {
                    act(own)
                }
            }
            _ => {}
        }
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        match cursor.is_over(self.place(layout.bounds())) {
            true if self.tool == Tool::Words => mouse::Interaction::Text,
            true => mouse::Interaction::Crosshair,
            false => mouse::Interaction::None,
        }
    }
    fn draw(
        &self,
        _: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let c = colors(theme);
        let place = self.place(layout.bounds());
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        self.mosaic.draw(r, place, clip);
        r.with_layer(clip, |r| {
            let edge = Quad {
                bounds: place.expand(1.),
                border: iced::Border::default().width(1).color(c.edge),
                ..Quad::default()
            };
            r.fill_quad(edge, Color::TRANSPARENT);
            if let Some(crop) = self.crop {
                self.veil(r, place, crop, c)
            }
        })
    }
}
impl<'a> From<Canvas> for El<'a> {
    fn from(canvas: Canvas) -> Self {
        El::new(canvas)
    }
}
