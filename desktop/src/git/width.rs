//! How wide the list beside a file is: as the window allows, or as somebody has drawn it.
use super::Call;
use crate::{
    app::{App, Drag, Msg},
    theme::Ink,
    view::El,
};
use iced::{
    Length::Fill,
    mouse,
    widget::{mouse_area, row, space},
};

/// Room for a subject of a commit, and not more than somebody can follow with the eyes.
const LEAST: f32 = 300.;
const MOST: f32 = 600.;
/// Drawn by hand it may be smaller or wider. The lines of a file keep this much.
const DRAWN: f32 = 240.;
const LINES: f32 = 420.;
/// The line between both, with the ground that can be taken with the mouse.
pub(crate) const HANDLE: f32 = 6.;

/// Width of the list in a page of this width. `drawn` is zero until somebody has drawn it.
pub(crate) fn list_width(page: f32, drawn: f32) -> f32 {
    match drawn > 0. {
        true => drawn.clamp(DRAWN, (page - LINES).max(DRAWN)),
        false => (page * 0.33).clamp(LEAST, MOST),
    }
}

impl App {
    /// The same for the Git page as it is now. A narrow one is all list.
    pub(crate) fn git_list_width(&self) -> f32 {
        let page = self.width - self.left_width();
        match self.git_wide() {
            true => list_width(page, self.prefs.git_list),
            false => page,
        }
    }
    /// The mouse has taken the line and is here now.
    pub(crate) fn draw_list(&mut self, x: f32) {
        let left = self.left_width();
        self.prefs.git_list = list_width(self.width - left, (x - left).max(1.))
    }
}
/// The line can be drawn. Two presses give the width back to the window.
pub(super) fn handle<'a>(c: Ink) -> El<'a> {
    let grab = row![
        super::view::edge(c),
        space().width(HANDLE - 1.).height(Fill)
    ];
    mouse_area(grab)
        .on_press(Msg::Drag(Drag::Git))
        .on_double_click(Call::Fit.into())
        .interaction(mouse::Interaction::ResizingHorizontally)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_grows_with_the_window_until_somebody_draws_it() {
        assert_eq!(list_width(860., 0.), 300.);
        assert!(list_width(1366., 0.) > 440.);
        assert_eq!(list_width(2560., 0.), 600.);
        assert_eq!(list_width(2560., 900.), 900.);
        // In a smaller window the lines keep their room.
        assert_eq!(list_width(1100., 900.), 680.);
        assert_eq!(list_width(500., 900.), 240.);
    }
}
