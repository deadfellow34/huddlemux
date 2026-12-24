//! Marks words for a picture. Never compiled into the shipped app.
use super::part::{Catch, NAME};
use crate::{
    app::{Doc, Msg},
    visual::{
        desk::home,
        showcase::{Scene, scene},
    },
};
use iced::{
    Event, Rectangle, Renderer, Task, Theme,
    advanced::{
        Layout, Shell, Widget,
        widget::{Id, Operation, Tree, operate, operation::Outcome},
    },
    mouse::{self, Button, Cursor},
};
use std::any::Any;

const ANSWER: &str = "Bağlantı havuzu iki yerde kullanılıyor artık.

Boş takip numarası sorgudan önce eleniyor ve `ValueError` ile dönüyor. Eskiden bu durumda bütün liste okunuyordu, bu da havuzu gereksiz yere dolduruyordu.

- `getir` bağlantıyı havuzdan alıyor.
- `listele` aynı havuzu kullanıyor.

Testler geçti. Yavaş sunucu için ayrı bir test ekledim.";

/// Which texts of the chat are to be marked, and what the window says to it.
#[derive(Default)]
pub(super) struct Wish {
    texts: Option<(usize, usize)>,
    said: Vec<Msg>,
}
/// Marks from the beginning of one text to the end of another one; both are counted
/// from the end of the chat.
fn mark(first: usize, last: usize) -> Task<Msg> {
    struct Mark(Wish);
    impl Operation<Msg> for Mark {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            each(self)
        }
        fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Any) {
            if let Some(wish) = state.downcast_mut::<Wish>() {
                std::mem::swap(wish, &mut self.0)
            }
        }
        fn finish(&self) -> Outcome<Msg> {
            match self.0.said.last() {
                Some(msg) => Outcome::Some(msg.clone()),
                None => Outcome::None,
            }
        }
    }
    let texts = Some((first, last));
    operate(Mark(Wish {
        texts,
        said: Vec::new(),
    }))
}
/// What the pointer would do.
pub(super) fn act(
    hold: &mut dyn Widget<Msg, Theme, Renderer>,
    tree: &mut Tree,
    layout: Layout<'_>,
    r: &Renderer,
    op: &mut dyn Operation,
) {
    struct Parts(Vec<Rectangle>);
    impl Operation for Parts {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn container(&mut self, name: Option<&Id>, bounds: Rectangle) {
            if name == Some(&Id::new(NAME)) {
                self.0.push(bounds)
            }
        }
    }
    let mut wish = Wish::default();
    op.custom(None, layout.bounds(), &mut wish);
    let Some((first, last)) = wish.texts.take() else {
        return;
    };
    let mut parts = Parts(Vec::new());
    hold.operate(tree, layout, r, &mut parts);
    let at = |back: usize| parts.0[parts.0.len().saturating_sub(back)];
    let (from, to) = (at(first), at(last));
    let from = from.position() + iced::Vector::new(1., 4.);
    let to = iced::Point::new(to.x + to.width - 1., to.y + to.height - 4.);
    let mut said = Vec::new();
    for (event, at) in [
        (mouse::Event::ButtonPressed(Button::Left), from),
        (mouse::Event::CursorMoved { position: to }, to),
        (mouse::Event::ButtonReleased(Button::Left), to),
    ] {
        hold.update(
            tree,
            &Event::Mouse(event),
            layout,
            Cursor::Available(at),
            r,
            &mut Catch::default(),
            &mut Shell::new(&mut said),
            &layout.bounds(),
        )
    }
    let mut wish = Wish { texts: None, said };
    op.custom(None, layout.bounds(), &mut wish)
}

pub(crate) const SCENES: &[Scene] = &[
    Scene {
        ready: |app| app.marked().is_some(),
        ..scene("show-marks", |app| {
            // A dialog of the scene before it would cover the chat.
            app.apart.setup = None;
            home(app);
            (app.menu, app.toast, app.popup) = (None, None, None);
            let t = app.tab();
            t.draft = Default::default();
            t.add_doc(Doc::new(true, "Havuzda ne değişti?".into()));
            t.add_doc(Doc::new(false, ANSWER.into()));
            Task::batch([app.update(Msg::Latest), mark(4, 3)])
        })
    },
    scene("show-marks-quoted", |app| {
        app.update(super::Act::Add.into())
    }),
];
