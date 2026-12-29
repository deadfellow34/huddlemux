//! A panel of dark glass on the scene, and a button of amber on the panel.
use super::{
    Tone,
    lens::{self, Plate},
    scene::{Light, Scene, linear, mix, scaled},
};
use iced::Size;
use std::{array::from_fn, sync::LazyLock};

/// How far the shadow of the panel reaches.
pub const SHADOW: f32 = 40.0;
/// How wide the round edge is, and how thick the glass lies below it.
const BEVEL: f32 = 26.0;
const THICK: f32 = 30.0;
/// How much the glass lets through in its middle, where the words stand.
const CLEAR: f32 = 0.27;
/// How much more blue is bent than red.
const SPREAD: f32 = 0.04;
const BUTTON_BEVEL: f32 = 12.0;

struct Inks {
    /// The glass itself. Dimmed orange is brown, so it takes more of the green and the blue.
    tint: Light,
    body: Light,
    white: Light,
    fire: [Light; 2],
    red: [Light; 2],
}
static INKS: LazyLock<Inks> = LazyLock::new(|| Inks {
    tint: [1.0, 0.66, 0.40],
    body: linear(0x120E0C),
    white: linear(0xFFF1E2),
    fire: [linear(0xFF9A48), linear(0xFA7A25)],
    red: [linear(0xD8323A), linear(0xB81F2B)],
});

/// The scene out of focus: one point for `CELL` logical pixels, and some beside the window so
/// that its edge does not darken what lies there.
#[derive(Debug)]
pub struct Soft {
    width: usize,
    height: usize,
    light: Vec<Light>,
}
const CELL: f32 = 4.0;
const BESIDE: usize = 12;
/// How far it is out of focus, in points.
const BLUR: f32 = 5.0;

impl Soft {
    pub fn new(scene: &Scene, size: Size) -> Self {
        let points = |length: f32| (length / CELL).ceil() as usize + 2 * BESIDE;
        let (width, height) = (points(size.width), points(size.height));
        let place = |i: usize| (i as f32 - BESIDE as f32 + 0.5) * CELL;
        let clear: Vec<_> = (0..width * height)
            .map(|i| scene.at(place(i % width), place(i / width), 1.0 / CELL))
            .collect();
        let kernel = kernel();
        // Along the rows, and along the columns. Each time the two change places.
        let light = blurred(&blurred(&clear, width, &kernel), height, &kernel);
        Self {
            width,
            height,
            light,
        }
    }
    fn at(&self, x: f32, y: f32) -> Light {
        let place = |v: f32, count: usize| {
            let v = (v / CELL - 0.5 + BESIDE as f32).clamp(0.0, count as f32 - 1.01);
            (v as usize, v.fract())
        };
        let ((x, part_x), (y, part_y)) = (place(x, self.width), place(y, self.height));
        let row = |y: usize| {
            let at = y * self.width + x;
            mix(self.light[at], self.light[at + 1], part_x)
        };
        mix(row(y), row(y + 1), part_y)
    }
}
fn kernel() -> Vec<f32> {
    let reach = (BLUR * 3.0).ceil() as i32;
    let bell = |i: i32| (-((i * i) as f32) / (2.0 * BLUR * BLUR)).exp();
    let sum: f32 = (-reach..=reach).map(bell).sum();
    (-reach..=reach).map(|i| bell(i) / sum).collect()
}
/// Blurs along the rows and gives the columns back as rows.
fn blurred(from: &[Light], width: usize, kernel: &[f32]) -> Vec<Light> {
    let height = from.len() / width;
    let reach = kernel.len() / 2;
    let mut to = vec![[0.0; 3]; from.len()];
    for (y, row) in from.chunks_exact(width).enumerate() {
        for x in 0..width {
            let mut sum = [0.0; 3];
            for (n, weight) in kernel.iter().enumerate() {
                let light = row[(x + n).saturating_sub(reach).min(width - 1)];
                sum = from_fn(|c| sum[c] + light[c] * weight);
            }
            to[x * height + y] = sum;
        }
    }
    to
}

pub struct Panel<'a> {
    pub scene: &'a Scene,
    pub soft: &'a Soft,
    pub scale: f32,
    pub plate: Plate,
    pub button: Option<(Plate, Tone)>,
}

impl Panel<'_> {
    pub fn at(&self, x: f32, y: f32) -> Light {
        let (inside, out) = self.plate.edge(x, y);
        let cover = self.cover(inside);
        let mut light = [0.0; 3];
        if cover < 1.0 {
            // The light comes from above, so the shadow lies a little lower than the panel.
            let far = self.plate.edge(x, y - 10.0).0.min(0.0);
            let shadow = 0.55 * (-(far * far) / (16.0 * 16.0)).exp();
            light = scaled(self.scene.at(x, y, self.scale), 1.0 - shadow);
        }
        if cover > 0.0 {
            light = mix(light, self.glass(x, y, inside.max(0.0), out), cover);
        }
        match self.button {
            Some((plate, tone)) => self.button(light, x, y, plate, tone),
            None => light,
        }
    }
    /// How much of a pixel lies within an edge.
    fn cover(&self, inside: f32) -> f32 {
        (inside * self.scale + 0.5).clamp(0.0, 1.0)
    }

    fn glass(&self, x: f32, y: f32, inside: f32, out: [f32; 2]) -> Light {
        let inks = &*INKS;
        let slope = lens::slope(inside, BEVEL);
        if slope == 0.0 {
            let soft = self.soft.at(x, y);
            return from_fn(|i| soft[i] * inks.tint[i] * CLEAR + inks.body[i]);
        }
        // Each colour comes from a place of its own, but only where the edge bends it.
        let push = lens::bend(slope) * THICK;
        let focus = (slope * 1.4).min(0.85);
        let clear = CLEAR + (1.0 - CLEAR) * slope;
        let seen: Light = from_fn(|i| {
            let push = push * (1.0 + (i as f32 - 1.0) * SPREAD);
            let (x, y) = (x - out[0] * push, y - out[1] * push);
            let soft = self.soft.at(x, y)[i];
            let sharp = self.scene.at(x, y, self.scale)[i];
            let tint = inks.tint[i] + (1.0 - inks.tint[i]) * slope;
            (soft + (sharp - soft) * focus) * tint * clear
        });
        let shine =
            0.10 * lens::fresnel(slope) + self.line(inside, 1.5) * (0.05 + above(out) * 0.3);
        from_fn(|i| seen[i] + inks.body[i] * (1.0 - slope) + inks.white[i] * shine)
    }
    /// A thin line right at the edge, brightest on its outer side.
    fn line(&self, inside: f32, width: f32) -> f32 {
        self.cover(width - inside) * (1.0 - inside / width * 0.4).max(0.0)
    }

    fn button(&self, under: Light, x: f32, y: f32, plate: Plate, tone: Tone) -> Light {
        let (inside, out) = plate.edge(x, y);
        if inside < -SHADOW {
            return under;
        }
        let inks = &*INKS;
        let [top, end] = match tone {
            Tone::Fire => inks.fire,
            Tone::Red => inks.red,
        };
        // It lights the glass around it.
        let glow = 0.09 * (-(inside * inside) / (16.0 * 16.0)).exp();
        let around = from_fn(|i| under[i] + end[i] * glow);
        let cover = self.cover(inside);
        if cover == 0.0 {
            return around;
        }
        let inside = inside.max(0.0);
        let slope = lens::slope(inside, BUTTON_BEVEL);
        let body = mix(top, end, ((y - plate.y) / plate.height).clamp(0.0, 1.0));
        // What goes in above comes out below, as in amber.
        let gather = slope * slope * out[1].max(0.0) * 0.10;
        let shine = 0.10 * lens::fresnel(slope) + self.line(inside, 1.25) * above(out) * 0.45;
        let face = from_fn(|i| body[i] + top[i] * gather + inks.white[i] * shine);
        mix(around, face, cover)
    }
}
/// How much an edge looks up to the light of the room, a little to the left.
fn above(out: [f32; 2]) -> f32 {
    let up = 0.5 - out[1] * 0.42 - out[0] * 0.14;
    up * up
}
