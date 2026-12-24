//! While an answer is read further up, the message that it belongs to has gone above the
//! view. It stands there in one line, and a press goes to it. When it comes into view by
//! itself, the one before it takes its place.
use crate::{
    app::{App, Msg, Tab},
    busy_line::list_bottom,
    fit::fit,
    kit::floating,
    steady,
    theme::Ink,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    mouse::ScrollDelta,
    widget::{button, container, mouse_area, operation, row, scrollable::AbsoluteOffset},
};
#[cfg(test)]
mod tests;

/// Height of the line, and its way to the upper edge.
const LINE: f32 = 34.;
const TOP: f32 = 8.;
/// A question that comes so near to the edge would be covered. The line gives way to it.
const ZONE: f32 = TOP + LINE + 6.;
/// What one step of a wheel moves a list, as everywhere else.
const STEP: f32 = 60.;

#[derive(Clone, Copy, Debug)]
pub enum Act {
    /// To the message with this key.
    Go(u64),
    /// The wheel was turned over the line. The list goes on as if it were not there.
    Wheel(f32),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Above(act)
    }
}
impl Tab {
    /// The last message of the user that ends above the view.
    pub(crate) fn asked_above(&self) -> Option<usize> {
        if self.follow || self.docs.is_empty() || self.viewport <= 0. {
            return None;
        }
        // All counted from the end of the last message.
        let top = self.scroll + self.viewport - list_bottom(self.live().is_some());
        let first = self.heights.first(top - self.viewport, self.viewport);
        let last = first.min(self.docs.len() - 1);
        let gone = |&i: &usize| self.docs[i].asked() && self.heights.after(i) >= top;
        let above = (0..=last).rev().find(gone)?;
        let near = |&i: &usize| self.heights.after(i - 1) - self.gap(i) > top - ZONE;
        let mut next = (above + 1..self.docs.len()).take_while(near);
        let covers = next.any(|i| self.docs[i].asked());
        (!covers).then_some(above)
    }
}
impl App {
    pub(crate) fn above_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Go(key) => {
                let t = self.tab();
                let place = t.docs.iter().position(|doc| doc.key == key);
                place.map_or_else(Task::none, |i| t.show(i))
            }
            // The list counts from its end.
            Act::Wheel(y) => operation::scroll_by(steady::LIST, AbsoluteOffset { x: 0., y }),
        }
    }
    pub(crate) fn asked_line(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        // The bar for finding words stands in the same place.
        let doc = t.asked_above().filter(|_| t.find.is_none())?;
        let doc = &t.docs[doc];
        let words = doc.raw.lines().map(str::trim).find(|line| !line.is_empty());
        let words = fit(words.unwrap_or("Görsel")).size(13.5).color(c.fg);
        let at = doc.at.filter(|_| self.prefs.clock);
        let at = at.map(|at| small(huddlemux_core::time::clock(at), c.muted));
        let line = row![glyph("up", c.muted, 14.), words.width(Fill), at];
        let msg = Msg::from(Act::Go(doc.key));
        let line = button(line.spacing(9).align_y(Center).height(Fill))
            .padding([0, 13])
            .width(Fill)
            .height(LINE)
            .style(floating(10., c))
            .on_press(msg.clone());
        let line = mouse_area(crate::layer::focusable(line.into(), msg)).on_scroll(|delta| {
            let y = match delta {
                ScrollDelta::Lines { y, .. } => y * STEP,
                ScrollDelta::Pixels { y, .. } => y,
            };
            Act::Wheel(y).into()
        });
        let line = container(line).width(self.chat_width());
        let line = container(line).center_x(Fill);
        Some(line.padding(Padding::ZERO.top(TOP)).into())
    }
}
