//! How wide the page is, and where it stands in the panel then.
use super::engine::View;
use iced::{Rectangle, Size as Room};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    /// As wide as its place in the window.
    #[default]
    Panel,
    Phone,
    Tablet,
    Desktop,
}
impl Size {
    pub const ALL: [Self; 4] = [Self::Panel, Self::Phone, Self::Tablet, Self::Desktop];
    pub fn sign(self) -> &'static str {
        match self {
            Self::Panel => "fit",
            Self::Phone => "phone",
            Self::Tablet => "tablet",
            Self::Desktop => "computer",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Panel => "Panele sığdır",
            Self::Phone => "Telefon, 390 piksel",
            Self::Tablet => "Tablet, 820 piksel",
            Self::Desktop => "Masaüstü, 1280 piksel",
        }
    }
    /// The width, and the most height that such a device has.
    fn device(self) -> Option<(f32, f32)> {
        match self {
            Self::Panel => None,
            Self::Phone => Some((390., 844.)),
            Self::Tablet => Some((820., 1180.)),
            Self::Desktop => Some((1280., f32::MAX)),
        }
    }
    /// The page in this room. A wide one is drawn smaller, never larger.
    pub fn view(self, room: Room, scale: f32) -> View {
        // The browser does not take a page without a size.
        let side = |long: f32| (long.floor().clamp(40., 6000.)) as u32;
        let (size, zoom) = match self.device() {
            None => ((room.width, room.height), 1.),
            Some((width, most)) => {
                let zoom = (room.width / width).clamp(0.1, 1.);
                ((width, (room.height / zoom).min(most)), zoom)
            }
        };
        View {
            size: (side(size.0), side(size.1)),
            mobile: matches!(self, Self::Phone | Self::Tablet),
            zoom,
            scale,
        }
    }
    /// Where it stands: in the middle, and at the top. On the grid of the screen, so that
    /// its letters stay sharp.
    pub fn place(self, bounds: Rectangle, view: &View) -> Rectangle {
        let (width, height) = (
            view.size.0 as f32 * view.zoom,
            view.size.1 as f32 * view.zoom,
        );
        let grid = |v: f32| (v * view.scale).round() / view.scale;
        Rectangle {
            x: grid(bounds.x + ((bounds.width - width) / 2.).max(0.)),
            y: grid(bounds.y),
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_as_wide_as_it_says() {
        let room = Room::new(620.4, 700.);
        let panel = Size::Panel.view(room, 1.5);
        assert_eq!(
            (panel.size, panel.zoom, panel.mobile),
            ((620, 700), 1., false)
        );
        let phone = Size::Phone.view(room, 1.);
        assert_eq!(
            (phone.size, phone.zoom, phone.mobile),
            ((390, 700), 1., true)
        );
        let desktop = Size::Desktop.view(room, 1.);
        assert_eq!(desktop.size.0, 1280);
        assert!(desktop.zoom < 0.5 && desktop.size.1 > 1400);
        // A tall room does not make a phone longer than phones are.
        assert_eq!(
            Size::Phone.view(Room::new(700., 1300.), 1.).size,
            (390, 844)
        );
        assert_eq!(Size::Phone.view(Room::ZERO, 1.).size.0, 390);
    }

    #[test]
    fn it_stands_in_the_middle_and_on_the_grid() {
        let bounds = Rectangle::new(iced::Point::new(700.3, 90.), Room::new(611., 700.));
        let view = Size::Phone.view(bounds.size(), 1.5);
        let place = Size::Phone.place(bounds, &view);
        assert!((place.center_x() - bounds.center_x()).abs() < 1.);
        assert!(((place.x * 1.5) - (place.x * 1.5).round()).abs() < 1e-3);
        let wide = Size::Desktop.view(bounds.size(), 1.5);
        let place = Size::Desktop.place(bounds, &wide);
        assert!(place.width <= bounds.width + 0.01 && place.x >= bounds.x - 1.);
    }
}
