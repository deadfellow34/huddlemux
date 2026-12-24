//! Beside the chat and over the whole page a tab is built in two ways, and its lists would
//! begin at their top again. So their places are read first, and given back after it.
use crate::{app::Msg, git, reader};
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{self, Outcome},
    },
    widget::scrollable::AbsoluteOffset,
};

const KEPT: [&str; 4] = [git::PATCH, git::CHANGED, reader::TREE, reader::PAGE];

/// How far the lists of the tabs are scrolled.
pub(super) fn places() -> Task<Vec<(&'static str, f32)>> {
    struct Look(Vec<(&'static str, f32)>);
    impl Operation<Vec<(&'static str, f32)>> for Look {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Vec<(&'static str, f32)>>)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            _: Rectangle,
            _: Rectangle,
            moved: Vector,
            _: &mut dyn operation::Scrollable,
        ) {
            let own = KEPT.into_iter().find(|name| id == Some(&Id::new(name)));
            self.0.extend(own.map(|name| (name, moved.y)))
        }
        fn finish(&self) -> Outcome<Vec<(&'static str, f32)>> {
            Outcome::Some(self.0.clone())
        }
    }
    operate(Look(Vec::new()))
}
pub(super) fn back(places: Vec<(&'static str, f32)>) -> Task<Msg> {
    let to = |(list, y)| iced::widget::operation::scroll_to(list, AbsoluteOffset { x: 0., y });
    Task::batch(places.into_iter().map(to))
}
