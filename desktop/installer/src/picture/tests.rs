use super::*;
use crate::{
    layout::{self, Open},
    theme::{self, tests as sight},
};
use iced::Color;

fn canvas(width: f32, height: f32, scale: f32) -> Canvas {
    Canvas::default()
        .scaled(scale)
        .resized(Size::new(width, height))
}
fn wish(canvas: Canvas, open: Open, lines: usize, tone: Tone) -> Wish {
    let frame = layout::frame(canvas, open, lines);
    Wish {
        canvas,
        panel: frame.panel,
        button: Some((frame.button, tone)),
    }
}
fn bytes(picture: &Picture) -> &[u8] {
    match &picture.handle {
        image::Handle::Rgba { pixels, .. } => pixels,
        other => panic!("no pixels: {other:?}"),
    }
}
/// The lowest contrast of the colours with what lies in a plate, `rim` away from its edge.
fn lowest(picture: &Picture, plate: Plate, rim: f32, colours: &[Color]) -> f32 {
    let canvas = picture.wish.canvas;
    let (width, height) = canvas.pixels();
    let pixels = bytes(picture).as_chunks::<4>().0.iter().enumerate();
    let within = pixels.filter(|(i, _)| {
        let at = |i: usize| (i as f32 + 0.5) / canvas.scale;
        plate.edge(at(i % width), at(i / width)).0 >= rim
    });
    assert_eq!(bytes(picture).len(), width * height * 4);
    within
        .map(|(_, pixel)| [pixel[0], pixel[1], pixel[2]].map(|v| v as f32 / 255.0))
        .flat_map(|pixel| colours.iter().map(move |one| sight::contrast(*one, pixel)))
        .fold(f32::MAX, f32::min)
}

#[test]
fn every_word_can_be_read_wherever_it_stands_on_the_glass() {
    let words = [theme::TEXT, theme::QUIET];
    for canvas in [
        canvas(760.0, 660.0, 1.0),
        canvas(660.0, 540.0, 1.0),
        canvas(1920.0, 1040.0, 1.0),
    ] {
        let back = Backdrop::new(canvas);
        for (open, lines) in [
            (Open::Nothing, 1),
            (Open::Nothing, 4),
            (Open::Options, 1),
            (Open::Details, 3),
        ] {
            let mut wish = wish(canvas, open, lines, Tone::Fire);
            wish.button = None;
            // Nothing stands nearer to the edge than `INSET`.
            let lowest = lowest(&back.with(wish), wish.panel, layout::INSET, &words);
            println!("{canvas:?} {open:?} {lines}: {lowest:.2}");
            assert!(lowest >= 4.5, "{canvas:?} {open:?} {lines}: {lowest}");
        }
    }
}

#[test]
fn the_word_on_the_button_can_be_read() {
    let canvas = canvas(760.0, 660.0, 1.0);
    let back = Backdrop::new(canvas);
    for (tone, ink) in [Tone::Fire, Tone::Red].into_iter().zip(sight::ON_BUTTONS) {
        let wish = wish(canvas, Open::Nothing, 1, tone);
        let plate = wish.button.unwrap().0;
        let lowest = lowest(&back.with(wish), plate, 8.0, &[ink]);
        assert!(lowest >= 4.5, "{tone:?}: {lowest}");
    }
}

#[test]
fn a_panel_changes_only_what_it_lies_on() {
    let canvas = canvas(660.0, 540.0, 1.25);
    let back = Backdrop::new(canvas);
    let wish = wish(canvas, Open::Nothing, 1, Tone::Fire);
    let picture = back.with(wish);
    let (width, _) = canvas.pixels();
    let far = ((wish.panel.y - glass::SHADOW) * 1.25) as usize - 1;
    let above = far * width * 4;
    assert_eq!(bytes(&picture)[..above], back.bytes[..above]);
    assert_ne!(bytes(&picture), &back.bytes[..]);
    let pixels = bytes(&picture).as_chunks::<4>().0;
    assert!(pixels.iter().all(|pixel| pixel[3] == 255));
}

#[test]
fn a_window_without_size_or_scale_is_not_drawn() {
    assert!(Canvas::default().is_empty());
    assert!(canvas(760.0, 660.0, 0.0).is_empty());
    assert!(canvas(0.0, 0.0, 1.5).is_empty());
    assert_eq!(canvas(760.0, 660.0, 1.25).pixels(), (950, 825));
    assert_eq!(canvas(760.0, 660.0, 1.25).snap(28.3), 28.0);
}

#[test]
fn light_becomes_the_number_of_the_screen() {
    for (hex, byte) in [(0x000000, 0.0), (0x808080, 128.0), (0xFFFFFF, 255.0)] {
        assert!((encode(scene::linear(hex)[0]) - byte).abs() < 0.2);
    }
    let grains = (0..4096).map(|i| grain(i % 64, i / 64));
    let sum = grains.fold([0.0; 3], |sum, one| [0, 1, 2].map(|i| sum[i] + one[i]));
    assert!(sum.iter().all(|sum| (sum / 4096.0 - 0.5).abs() < 0.03));
}
