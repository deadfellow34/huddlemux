//! The one picture behind the words: the scene, a panel of glass on it, and the button on that.
//!
//! The processor draws it once for a size of the window and once for a place of the panel, and
//! it is kept until one of them changes. Nothing of it is worked out again for a frame.
//!
//! The way the glass bends, blurs and catches the light follows
//! <https://liquid-glass.ybouane.com/> (MIT), here without a browser and without a shader.
mod glass;
pub mod lens;
mod scene;

use crate::layout;
use glass::{Panel, Soft};
use iced::{Size, widget::image};
use lens::Plate;
use scene::{Light, Scene};
use std::sync::LazyLock;

/// The inside of the window: logical pixels, and how many of the screen each one has.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Canvas {
    size: Size,
    scale: f32,
}

impl Canvas {
    pub fn resized(self, size: Size) -> Self {
        Self { size, ..self }
    }
    pub fn scaled(self, scale: f32) -> Self {
        Self { scale, ..self }
    }
    pub fn size(self) -> Size {
        self.size
    }
    pub fn scale(self) -> f32 {
        self.scale
    }
    /// A window that is put away has no size, and one that has just come does not know its scale.
    pub fn is_empty(self) -> bool {
        let (width, height) = self.pixels();
        width == 0 || height == 0
    }
    fn pixels(self) -> (usize, usize) {
        let pixels = |length: f32| (length * self.scale).round().max(0.0) as usize;
        (pixels(self.size.width), pixels(self.size.height))
    }
    /// The nearest place where a pixel of the screen begins.
    pub fn snap(self, v: f32) -> f32 {
        match self.scale > 0.0 {
            true => (v * self.scale).round() / self.scale,
            false => v,
        }
    }
}

/// The colour of the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Fire,
    Red,
}

/// All that the picture depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    pub canvas: Canvas,
    pub panel: Plate,
    pub button: Option<(Plate, Tone)>,
}

#[derive(Clone, Debug)]
pub struct Picture {
    pub wish: Wish,
    pub handle: image::Handle,
}

/// The scene without the panel, in focus and out of it.
#[derive(Debug)]
pub struct Backdrop {
    pub canvas: Canvas,
    scene: Scene,
    soft: Soft,
    bytes: Vec<u8>,
}

impl Backdrop {
    pub fn new(canvas: Canvas) -> Self {
        let edge = layout::frame(canvas, layout::Open::Nothing, 1).panel.y;
        let scene = Scene::new(canvas.size, edge);
        let (width, height) = canvas.pixels();
        let mut bytes = vec![255; width * height * 4];
        let scale = canvas.scale;
        fill(&mut bytes, width, 0, |x, y| {
            scene.at(x / scale, y / scale, scale)
        });
        Self {
            canvas,
            soft: Soft::new(&scene, canvas.size),
            scene,
            bytes,
        }
    }
    /// The scene with the panel on it.
    pub fn with(&self, wish: Wish) -> Picture {
        let (width, height) = self.canvas.pixels();
        let mut bytes = self.bytes.clone();
        let panel = Panel {
            scene: &self.scene,
            soft: &self.soft,
            scale: self.canvas.scale,
            plate: wish.panel,
            button: wish.button,
        };
        // Only the rows in which the panel lies.
        let scale = self.canvas.scale;
        let row = |y: f32| ((y * scale).max(0.0) as usize).min(height);
        let top = row(wish.panel.y - glass::SHADOW);
        let end = row(wish.panel.y + wish.panel.height + glass::SHADOW + 1.0);
        let rows = &mut bytes[top * width * 4..end * width * 4];
        fill(rows, width, top, |x, y| panel.at(x / scale, y / scale));
        let handle = image::Handle::from_rgba(width as u32, height as u32, bytes);
        Picture { wish, handle }
    }
}

/// Asks for the light in the middle of every pixel, on all processors at once.
fn fill(bytes: &mut [u8], width: usize, top: usize, light: impl Fn(f32, f32) -> Light + Sync) {
    if bytes.is_empty() {
        return;
    }
    let row = width * 4;
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
    let band = (bytes.len() / row).div_ceil(threads);
    std::thread::scope(|scope| {
        for (n, rows) in bytes.chunks_mut(band * row).enumerate() {
            let light = &light;
            scope.spawn(move || {
                for (i, pixel) in rows.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = (i % width, top + n * band + i / width);
                    let grain = grain(x as u32, y as u32);
                    let light = light(x as f32 + 0.5, y as f32 + 0.5);
                    for ((byte, light), grain) in pixel.iter_mut().zip(light).zip(grain) {
                        *byte = (encode(light) + grain) as u8;
                    }
                }
            });
        }
    });
}

/// Linear light as the number that a screen takes, 0 to 255. Read from a table over the square
/// root, which is almost that curve already.
fn encode(light: f32) -> f32 {
    const LAST: f32 = 4095.0;
    static TABLE: LazyLock<Vec<f32>> = LazyLock::new(|| {
        let curve = |v: f32| match v <= 0.003_130_8 {
            true => v * 12.92,
            false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
        };
        (0..=LAST as u32)
            .map(|i| curve((i as f32 / LAST).powi(2)) * 255.0)
            .collect()
    });
    TABLE[(light.clamp(0.0, 1.0).sqrt() * LAST + 0.5) as usize]
}

/// For each colour between 0 and 1: noise instead of rounding, so that a dark slope has no steps.
fn grain(x: u32, y: u32) -> [f32; 3] {
    let mut n = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    n ^= n >> 15;
    [0, 10, 20].map(|bits| (n >> bits & 0x3FF) as f32 / 1024.0)
}

#[cfg(test)]
mod tests;
