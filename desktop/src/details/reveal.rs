//! Brings one part of the details into view, for a button elsewhere that leads to it.
use crate::app::Msg;
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Outcome, Scrollable, scrollable},
    },
    widget::scrollable::AbsoluteOffset,
};

/// The name of what scrolls.
pub(super) const PANEL: &str = "details";
pub(super) fn name(part: &str) -> Id {
    Id::from(format!("details-{part}"))
}

struct Reveal {
    part: Id,
    panel: Option<(Rectangle, Vector)>,
    place: Option<Rectangle>,
}
impl Reveal {
    /// How far to scroll, when the part does not begin in view.
    fn way(&self) -> Option<f32> {
        let ((view, moved), place) = self.panel.zip(self.place)?;
        let top = place.y - view.y;
        let seen =
            top >= moved.y && top + place.height.min(view.height * 0.5) <= moved.y + view.height;
        // The edge of the card above it shows that there is more.
        (!seen).then(|| (top - 14.).max(0.))
    }
}
impl Operation<Msg> for Reveal {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
        each(self)
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.part) {
            self.place = Some(bounds)
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        view: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(PANEL)) {
            self.panel = Some((view, moved))
        }
    }
    fn finish(&self) -> Outcome<Msg> {
        let to = self.way().map(|y| AbsoluteOffset {
            x: None,
            y: Some(y),
        });
        to.map_or(Outcome::None, |to| {
            Outcome::Chain(Box::new(scrollable::scroll_to(Id::new(PANEL), to)))
        })
    }
}
pub(super) fn reveal(part: &str) -> Task<Msg> {
    operate(Reveal {
        part: name(part),
        panel: None,
        place: None,
    })
}
