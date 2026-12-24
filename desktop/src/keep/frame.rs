//! The size of the window. It comes back as it was wherever it fits. The place
//! does not: what the system tells of it cannot be relied on.
use super::{
    Event,
    file::{Frame, real},
};
use crate::{
    app::{App, Msg},
    graphics::app_scale,
};
use iced::{Point, Size, Task, Vector, window};

/// Of a first start, and of a window that was only seen filling the screen.
pub(crate) const FIRST: Size = Size::new(1366., 768.);
/// The least window of an interface that is drawn larger (preferences/set.rs).
const LEAST: Size = Size::new(608., 416.);
/// What bars of the system and the title take from another screen at most.
const BARS: Size = Size::new(16., 120.);
/// No side of a window can be drawn with more pixels. A larger one would end
/// Ortak before anything is seen of it, and so would every start after that.
const PIXELS: f32 = 8192.;
/// So many pixels of a screen make one point of the system at most.
const DENSE: f32 = 3.;

/// The window as the system sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub maximized: bool,
    pub full: bool,
    pub screen: Option<Size>,
    /// Where it stands among all screens.
    pub place: Option<Point>,
}
fn look() -> Task<Msg> {
    let sight = window::oldest().and_then(|id| {
        window::is_maximized(id).then(move |maximized| {
            window::mode(id).then(move |mode| {
                window::monitor_size(id).then(move |screen| {
                    window::position(id).map(move |place| Sight {
                        maximized,
                        full: mode == window::Mode::Fullscreen,
                        screen,
                        place,
                    })
                })
            })
        })
    });
    sight.map(|sight| Event::Window(sight).into())
}
/// What is kept of a window that has this size now. A window that fills the
/// screen does not tell what size it has otherwise, and neither does one that
/// is minimised: Windows gives it none at all.
fn learn(old: Option<Frame>, size: Size, sight: Sight) -> Option<Frame> {
    let screen = sight.screen.map(|s| (s.width, s.height));
    let now = Frame {
        width: size.width,
        height: size.height,
        maximized: false,
        screen,
    };
    if sight.full || !real(size.width) || !real(size.height) {
        old
    } else if sight.maximized {
        let before = old.unwrap_or(Frame {
            width: FIRST.width,
            height: FIRST.height,
            ..now
        });
        Some(Frame {
            maximized: true,
            ..before
        })
    } else {
        Some(now)
    }
}
/// The size for the screen that the window is on. None when it can stay as it
/// is: it stood on this screen before, or there is room.
fn room(kept: Frame, size: Size, screen: Size) -> Option<Size> {
    // One that opened smaller than it was gets the rest now.
    let opened = kept.opening(app_scale());
    let whole = |kept: f32, opened: f32, now: f32| if opened < kept { kept } else { now };
    let wish = Size::new(
        whole(kept.width, opened.width, size.width),
        whole(kept.height, opened.height, size.height),
    );
    let most = if kept.screen == Some((screen.width, screen.height)) {
        screen.max(size)
    } else {
        Size::new(screen.width - BARS.width, screen.height - BARS.height).max(LEAST)
    };
    let fits = wish.min(most);
    (fits != size).then_some(fits)
}
impl Frame {
    pub(crate) fn size(self) -> Size {
        Size::new(self.width, self.height)
    }
    /// The size to open the window with. Nobody knows its screen before that,
    /// so a very large one opens smaller.
    pub(crate) fn opening(self, zoom: f32) -> Size {
        let most = PIXELS / DENSE / zoom;
        self.size().min(Size::new(most, most))
    }
}

impl super::Keep {
    /// The size of a window that does not fill the screen.
    pub(crate) fn own_size(&self) -> Size {
        self.frame.map_or(FIRST, Frame::size)
    }
}
impl App {
    /// Asks the system about the window when its size is another one.
    pub(crate) fn look_at_window(&self) -> Task<Msg> {
        let size = self.window_size();
        if self.keep.sized == Some(size) || self.unopened() || !self.saves() {
            return Task::none();
        }
        look()
    }
    /// The window has the size it was kept with, as far as there is room for it.
    pub(crate) fn measured(&self) -> bool {
        !self.saves() || self.keep.sized == Some(self.window_size())
    }
    pub(super) fn window_seen(&mut self, sight: Sight) -> Task<Msg> {
        let size = self.window_size();
        let before = self.keep.sized.replace(size);
        if before == Some(size) {
            // A window that opens can be asked twice.
            return Task::none();
        }
        if sight.maximized {
            self.keep.corner = sight.place
        }
        let first = before.is_none();
        if let Some(kept) = self.keep.frame.filter(|_| !sight.full) {
            if first && sight.maximized && !kept.maximized {
                // The system has cut it down to a smaller screen. On the old
                // one it gets its size back.
                return Task::none();
            }
            // The size it was kept with comes at the start, or when the window
            // stops filling the screen.
            let back = !sight.maximized && (first || kept.maximized);
            let fits = sight.screen.filter(|_| back);
            if let Some(fits) = fits.and_then(|s| room(kept, size, s)) {
                self.keep.frame = Some(Frame {
                    maximized: false,
                    ..kept
                });
                // The system puts a window that is too large half beside the
                // screen. Where it filled the screen it can be seen.
                let edge = BARS.width / 2.;
                let corner = self.keep.corner.take();
                let corner = corner.map(|at| at + Vector::new(edge, edge));
                // The new size comes back as a message and is seen then.
                return window::oldest().and_then(move |id| {
                    let place = corner.map(|at| window::move_to(id, at));
                    window::resize(id, fits).chain(place.unwrap_or_else(Task::none))
                });
            }
        }
        self.keep.frame = learn(self.keep.frame, size, sight);
        self.save_kept()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight(maximized: bool, full: bool) -> Sight {
        Sight {
            maximized,
            full,
            screen: Some(Size::new(1440., 900.)),
            place: Some(Point::new(1920., 25.)),
        }
    }
    #[test]
    fn a_window_that_fills_the_screen_keeps_its_own_size() {
        let size = Size::new(1000., 700.);
        let kept = learn(None, size, sight(false, false)).unwrap();
        assert_eq!(kept.size(), size);
        assert_eq!(kept.screen, Some((1440., 900.)));
        let whole = Size::new(1440., 860.);
        let big = learn(Some(kept), whole, sight(true, false)).unwrap();
        assert!(big.maximized && big.size() == size);
        assert_eq!(learn(Some(kept), whole, sight(false, true)), Some(kept));
        assert_eq!(learn(None, whole, sight(false, true)), None);
        let unknown = learn(None, whole, sight(true, false)).unwrap();
        assert!(unknown.maximized && unknown.size() == FIRST);
        let again = learn(Some(big), size, sight(false, false)).unwrap();
        assert!(!again.maximized);
    }
    #[test]
    fn a_size_that_the_system_cut_is_not_the_one_the_user_chose() {
        let (mut a, _) = App::new();
        let kept = Frame {
            width: 3000.,
            height: 1900.,
            maximized: false,
            screen: Some((3840., 2160.)),
        };
        a.keep.frame = Some(kept);
        (a.width, a.height) = (1440., 860.);
        for _ in 0..2 {
            let _ = a.window_seen(sight(true, false));
            assert_eq!(a.keep.frame, Some(kept));
        }
        // From now on every change is the user's.
        (a.width, a.height) = (1000., 700.);
        let _ = a.window_seen(sight(false, false));
        assert_eq!(a.keep.frame.unwrap().size(), Size::new(1000., 700.));
        (a.width, a.height) = (1440., 860.);
        let _ = a.window_seen(sight(true, false));
        assert!(a.keep.frame.unwrap().maximized);
    }
    /// The size and the place that are asked of the window.
    fn asked(task: Task<Msg>) -> (Option<Size>, Option<Point>) {
        use iced::futures::{FutureExt, StreamExt};
        use iced_runtime::{Action, task::into_stream, window::Action as Act};
        let mut asked = (None, None);
        let Some(mut stream) = into_stream(task) else {
            return asked;
        };
        while let Some(Some(action)) = stream.next().now_or_never() {
            match action {
                Action::Window(Act::GetOldest(to)) => {
                    let _ = to.send(Some(window::Id::unique()));
                }
                Action::Window(Act::Resize(_, size)) => asked.0 = Some(size),
                Action::Window(Act::Move(_, place)) => asked.1 = Some(place),
                _ => (),
            }
        }
        asked
    }
    #[test]
    fn a_window_that_stops_filling_a_smaller_screen_fits_into_it() {
        let (mut a, _) = App::new();
        a.keep.frame = Some(Frame {
            width: 2400.,
            height: 1300.,
            maximized: true,
            screen: Some((2560., 1440.)),
        });
        (a.width, a.height) = (1440., 860.);
        assert_eq!(asked(a.window_seen(sight(true, false))), (None, None));
        assert!(a.keep.frame.unwrap().maximized);
        // The size of the large screen comes back on the small one.
        (a.width, a.height) = (2400., 1300.);
        let away = Sight {
            place: Some(Point::new(1440., 25.)),
            ..sight(false, false)
        };
        let (size, place) = asked(a.window_seen(away));
        assert_eq!(size, Some(Size::new(1424., 780.)));
        assert_eq!(place, Some(Point::new(1928., 33.)), "where it was in view");
        (a.width, a.height) = (1424., 780.);
        assert_eq!(asked(a.window_seen(sight(false, false))), (None, None));
        let kept = a.keep.frame.unwrap();
        assert!(!kept.maximized && kept.size() == Size::new(1424., 780.));
        // On this screen it is as large as the user makes it.
        (a.width, a.height) = (1440., 860.);
        assert_eq!(asked(a.window_seen(sight(true, false))), (None, None));
        (a.width, a.height) = (1430., 850.);
        assert_eq!(asked(a.window_seen(sight(false, false))), (None, None));
        assert_eq!(a.keep.frame.unwrap().size(), Size::new(1430., 850.));
    }
    #[test]
    fn a_window_without_a_size_teaches_nothing() {
        let (mut a, _) = App::new();
        (a.width, a.height) = (1000., 700.);
        let _ = a.window_seen(sight(false, false));
        let kept = a.keep.frame;
        assert_eq!(kept.unwrap().size(), Size::new(1000., 700.));
        // Windows says this of one that is minimised.
        (a.width, a.height) = (0., 0.);
        let _ = a.window_seen(sight(false, false));
        assert_eq!(a.keep.frame, kept);
    }
    #[test]
    fn a_smaller_screen_gets_a_window_that_fits() {
        let kept = Frame {
            width: 1900.,
            height: 1100.,
            maximized: false,
            screen: Some((2560., 1440.)),
        };
        let small = Size::new(1440., 900.);
        assert_eq!(room(kept, kept.size(), Size::new(2560., 1440.)), None);
        assert_eq!(room(kept, kept.size(), small), Some(Size::new(1424., 780.)));
        let little = Size::new(900., 600.);
        assert_eq!(room(kept, little, small), None, "there is room");
        // Whoever made it that high on this screen wants it so.
        let here = Frame {
            screen: Some((1440., 900.)),
            ..kept
        };
        assert_eq!(room(here, Size::new(1440., 850.), small), None);
        // Never smaller than the pages can be drawn.
        let tiny = room(kept, kept.size(), Size::new(640., 400.)).unwrap();
        assert_eq!(tiny, Size::new(624., LEAST.height));
    }
    /// The window of someone with a very wide screen.
    fn wide(maximized: bool) -> Frame {
        Frame {
            width: 5120.,
            height: 1400.,
            maximized,
            screen: Some((5120., 1440.)),
        }
    }
    #[test]
    fn a_window_opens_with_a_size_that_every_screen_can_draw() {
        let huge = Frame {
            width: 20_000.,
            height: 20_000.,
            ..wide(false)
        };
        for zoom in crate::preferences::ZOOMS {
            let zoom = f32::from(zoom) / 100.;
            for size in [wide(false).opening(zoom), huge.opening(zoom)] {
                // The screen of a small computer draws a unit with two pixels.
                let pixels = size * (2. * zoom);
                assert!(pixels.width <= 8192. && pixels.height <= 8192., "{size:?}");
            }
            let usual = Frame {
                width: 1600.,
                height: 900.,
                ..wide(false)
            };
            assert_eq!(usual.opening(zoom), usual.size());
        }
    }
    #[test]
    fn a_very_wide_window_is_as_wide_as_before_where_it_can() {
        let small = wide(false).opening(1.);
        let here = Size::new(5120., 1440.);
        assert_eq!(room(wide(false), small, here), Some(wide(false).size()));
        // Another screen that is as wide, and one that is not.
        let other = Size::new(5120., 2160.);
        assert_eq!(
            room(wide(false), small, other),
            Some(Size::new(5104., 1400.))
        );
        let laptop = Size::new(1512., 982.);
        assert_eq!(
            room(wide(false), small, laptop),
            Some(Size::new(1496., 862.))
        );
        // What no screen can hold is not believed, whatever the file says.
        let odd = Frame {
            width: 20_000.,
            screen: Some((1512., 982.)),
            ..wide(false)
        };
        let fits = room(odd, Size::new(1512., 900.), laptop);
        assert!(fits.is_none_or(|size| size.width <= 1512.), "{fits:?}");
    }
}
