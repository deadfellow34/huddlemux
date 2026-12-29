//! Where the panel and its button lie. The picture is drawn for these places and the words are
//! put on them, so both take them from here.
use crate::picture::{Canvas, lens::Plate};

/// Between the edge of the panel and what stands on it.
pub const INSET: f32 = 28.0;
/// One further line below the title.
pub const LINE: f32 = 23.0;
pub const BUTTON: iced::Size = iced::Size::new(168.0, 44.0);

const MARGIN: f32 = 28.0;
const WIDEST: f32 = 760.0;
const LOWEST: f32 = 200.0;
const OPTIONS: f32 = 164.0;
const DETAILS: f32 = 244.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Nothing,
    Options,
    Details,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub panel: Plate,
    pub button: Plate,
}

/// The panel stands at the bottom and grows upwards. `lines`: how many stand below the title.
pub fn frame(canvas: Canvas, open: Open, lines: usize) -> Frame {
    let size = canvas.size();
    let further = match open {
        Open::Nothing => 0.0,
        Open::Options => OPTIONS,
        Open::Details => DETAILS,
    };
    let width = (size.width - 2.0 * MARGIN).min(WIDEST);
    let height = LOWEST + further + LINE * lines.saturating_sub(1) as f32;
    let height = height.min(size.height - 2.0 * MARGIN);
    let below = MARGIN.max((size.height - 900.0) * 0.18);
    let panel = Plate {
        x: canvas.snap((size.width - width) / 2.0),
        y: canvas.snap(size.height - below - height),
        width: canvas.snap(width),
        height: canvas.snap(height),
        radius: 26.0,
    };
    let button = Plate {
        x: canvas.snap(panel.x + panel.width - INSET - BUTTON.width),
        y: canvas.snap(panel.y + panel.height - INSET - BUTTON.height),
        width: canvas.snap(BUTTON.width),
        height: canvas.snap(BUTTON.height),
        radius: 14.0,
    };
    Frame { panel, button }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Open; 3] = [Open::Nothing, Open::Options, Open::Details];

    #[test]
    fn the_panel_stays_in_the_window_and_the_button_on_the_panel() {
        for (w, h) in [
            (660.0, 540.0),
            (760.0, 660.0),
            (1920.0, 1040.0),
            (2560.0, 1400.0),
        ] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let canvas = Canvas::default()
                    .scaled(scale)
                    .resized(iced::Size::new(w, h));
                for (open, lines) in ALL.into_iter().flat_map(|open| [(open, 1), (open, 4)]) {
                    let Frame { panel, button } = frame(canvas, open, lines);
                    assert!(panel.x >= 27.0 && panel.x + panel.width <= w - 27.0);
                    assert!(panel.y >= 27.0 && panel.y + panel.height <= h - 27.0);
                    assert!(button.x > panel.x && button.y > panel.y);
                    // On whole pixels, so that no edge is washed out.
                    for v in [panel.x, panel.y, panel.width, button.x, button.y] {
                        assert!(((v * scale).round() - v * scale).abs() < 1e-2);
                    }
                }
            }
        }
    }

    #[test]
    fn it_grows_upwards_with_what_is_open_and_said() {
        let canvas = Canvas::default().resized(iced::Size::new(760.0, 660.0));
        let of = |open, lines| frame(canvas, open, lines);
        let small = of(Open::Nothing, 1);
        for other in [
            of(Open::Options, 1),
            of(Open::Details, 1),
            of(Open::Nothing, 2),
        ] {
            assert!(other.panel.y < small.panel.y);
            assert_eq!(other.button, small.button);
        }
    }
}
