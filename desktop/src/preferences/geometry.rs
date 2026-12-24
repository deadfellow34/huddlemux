//! Measures the laid-out settings dialog: the headless layout test and the
//! settings-size visual case share it. Never compiled into the shipped app.
use super::{BODY, DIALOG, PREFERENCES, SCROLL_GAP, SCROLLBAR, USAGE, body_width, dialog_size};
use iced::{
    Rectangle, Size, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{Outcome, Scrollable},
    },
};

/// Layout rounding a measurement may differ by, in logical pixels.
const SLACK: f32 = 0.5;

/// One scrollable inside the dialog: its viewport and its content.
#[derive(Clone, Debug)]
pub(crate) struct Scroll {
    pub(crate) id: Option<Id>,
    pub(crate) bounds: Rectangle,
    pub(crate) content: Rectangle,
}
impl Scroll {
    pub(crate) fn overflows(&self) -> bool {
        self.content.height > self.bounds.height + SLACK
    }
    /// The bar is drawn in the rightmost SCROLLBAR px of the viewport. It only stays off
    /// the content when the content leaves a lane for it. A page keeps this lane also
    /// while nothing scrolls.
    fn bar_over_content(&self) -> bool {
        self.overflows() && self.bounds.width - self.content.width < SCROLLBAR + SCROLL_GAP - SLACK
    }
    fn is_page_body(&self) -> bool {
        [PREFERENCES, USAGE]
            .into_iter()
            .any(|name| self.id.as_ref() == Some(&Id::new(name)))
    }
}

/// Every settings dialog container and scrollable in the visited tree.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub(crate) dialogs: Vec<Rectangle>,
    pub(crate) scrolls: Vec<Scroll>,
}
impl Operation<Geometry> for Geometry {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Geometry>)) {
        operate(self)
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&DIALOG) {
            self.dialogs.push(bounds)
        }
        // It is the first thing in its scroller.
        if id == Some(&BODY)
            && let Some(scroll) = self.scrolls.last_mut()
        {
            scroll.content.width = bounds.width
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.scrolls.push(Scroll {
            id: id.cloned(),
            bounds,
            content,
        })
    }
    fn finish(&self) -> Outcome<Geometry> {
        Outcome::Some(self.clone())
    }
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= SLACK
}
impl Geometry {
    /// Outer size of the one dialog, if exactly one was found.
    pub(crate) fn dialog(&self) -> Option<Size> {
        match self.dialogs[..] {
            [d] => Some(d.size()),
            _ => None,
        }
    }
    /// Everything that differs from the intended layout for this window.
    pub(crate) fn problems(&self, window: Size) -> Vec<String> {
        let [d] = self.dialogs[..] else {
            return vec![format!("{} dialogs", self.dialogs.len())];
        };
        let want = dialog_size(window);
        let mut out = vec![];
        if !near(d.width, want.width) || !near(d.height, want.height) {
            out.push(format!(
                "dialog {}x{}, expected {}x{}",
                d.width, d.height, want.width, want.height
            ))
        }
        if !near(2. * d.x + d.width, window.width) || !near(2. * d.y + d.height, window.height) {
            out.push(format!("dialog at {},{} is not centred", d.x, d.y))
        }
        for s in &self.scrolls {
            if s.bar_over_content() {
                out.push(format!("{:?}: scrollbar over content", s.id))
            }
            if s.is_page_body() && !near(s.bounds.width, body_width(window)) {
                out.push(format!(
                    "{:?}: body {} wide, expected {}",
                    s.id,
                    s.bounds.width,
                    body_width(window)
                ))
            }
        }
        out
    }
}
