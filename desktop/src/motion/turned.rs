//! A new page, another chat or another part of a page gets clear out of the ground, so that
//! the eye sees that something else stands there now.
use super::Veil;
use crate::{
    app::{App, Page, SettingsTab},
    git::Pane,
    theme::Ink,
    view::El,
};
use std::time::Instant;

/// The last place, and since when it is another one.
struct Since<T> {
    place: Option<T>,
    at: Option<Instant>,
}
impl<T> Default for Since<T> {
    fn default() -> Self {
        Self {
            place: None,
            at: None,
        }
    }
}
impl<T: PartialEq> Since<T> {
    fn see(&mut self, place: T) {
        let known = self.place.as_ref();
        if known == Some(&place) {
            return;
        }
        // The first place is where the window opened.
        self.at = known.map(|_| Instant::now());
        self.place = Some(place)
    }
}
#[derive(Default)]
pub(crate) struct Turned {
    page: Since<(bool, u64)>,
    settings: Since<(Page, SettingsTab)>,
    pane: Since<Option<Pane>>,
}

impl App {
    /// Looks where the window is now.
    pub(crate) fn sees_place(&mut self) {
        let page = (self.git_there(), self.current().id);
        let pane = self.shown_pane();
        self.turned.page.see(page);
        self.turned.pane.see(pane);
        self.turned.settings.see((self.page, self.preferences))
    }
    /// The whole page. It is wrapped at any time, so that nothing in it loses its state.
    pub(crate) fn turns<'a>(&self, page: El<'a>, c: Ink) -> El<'a> {
        self.clears(page, self.turned.page.at, c)
    }
    /// The settings of one tab.
    pub(crate) fn turns_tab<'a>(&self, tab: El<'a>, c: Ink) -> El<'a> {
        self.clears(tab, self.turned.settings.at, c)
    }
    /// The list of one part of the Git page.
    pub(crate) fn turns_pane<'a>(&self, list: El<'a>, c: Ink) -> El<'a> {
        self.clears(list, self.turned.pane.at, c)
    }
    fn clears<'a>(&self, content: El<'a>, at: Option<Instant>, c: Ink) -> El<'a> {
        // Never a window without anything in it, also for whoever goes through many chats.
        self.settles(content, 8., Veil(c.bg.scale_alpha(0.7), 0.), at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Msg;

    #[test]
    fn only_another_place_is_a_turn() {
        let mut a = App::new().0;
        let _ = a.update(Msg::Page(Page::Chat));
        assert!(a.turned.page.at.is_none(), "the window opened here");
        let _ = a.update(Msg::Page(Page::Git));
        let there = a.turned.page.at.expect("another page");
        let _ = a.update(Msg::Window(true));
        assert_eq!(a.turned.page.at, Some(there));
        let _ = a.update(Msg::Page(Page::Chat));
        assert!(a.turned.page.at.is_some_and(|at| at > there));
    }
}
