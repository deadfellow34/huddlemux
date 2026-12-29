//! What lies behind the glass: the mark of Huddlemux, large and in the dark. Its orange half
//! gives the light, and the other one, of black glass, takes some of it. Every point is worked
//! out from the drawing itself (`packaging/huddlemux.svg`), so it is sharp at every scale, and
//! the glass can ask for any place it bends the light to.
use iced::Size;
use std::array::from_fn;

/// Linear light: red, green and blue.
pub type Light = [f32; 3];

/// The drawing: the middle line of the two halves, half their width, and how far it is turned.
const RING: f32 = 268.0;
const HALF: f32 = 75.0;
const TURN: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
enum Half {
    /// Below in the drawing before it is turned: orange, and the light of the scene.
    Fire,
    /// Above in it.
    Dark,
}

/// The colours as linear light, so that nothing has to be worked out for a pixel.
#[derive(Debug)]
struct Palette {
    ground: Light,
    glow: Light,
    /// From above, on the dark half.
    sky: Light,
    /// From the free end of a half to the one below the other.
    fire: [Light; 2],
    dark: [Light; 2],
}

#[derive(Debug)]
pub struct Scene {
    x: f32,
    y: f32,
    /// Logical pixels for one unit of the drawing.
    unit: f32,
    turn: (f32, f32),
    palette: Palette,
}

pub fn mix(a: Light, b: Light, t: f32) -> Light {
    from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub fn scaled(a: Light, k: f32) -> Light {
    a.map(|v| v * k)
}
fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// A colour of the screen as linear light.
pub fn linear(hex: u32) -> Light {
    [16, 8, 0].map(|shift| {
        let v = ((hex >> shift) & 0xFF) as f32 / 255.0;
        match v <= 0.04045 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        }
    })
}

impl Scene {
    /// The mark runs out of the window on the right, and its lower side lies behind the panel,
    /// whose upper edge is at `edge` while nothing is open. Both places where the two halves
    /// hold each other stay in sight above it.
    pub fn new(size: Size, edge: f32) -> Self {
        let large = (size.width / 760.0).min(edge / 432.0).clamp(0.6, 1.6);
        let unit = 0.88 * large;
        Self {
            x: size.width / 2.0 + 0.158 * size.width.min(760.0 * large),
            y: edge - 30.0 * large - (RING - HALF) * unit,
            unit,
            turn: TURN.to_radians().sin_cos(),
            palette: Palette {
                ground: linear(0x070605),
                glow: linear(0xFF6A1F),
                sky: linear(0xFFE3C8),
                fire: [linear(0xFF8B30), linear(0xB8330C)],
                dark: [linear(0x0C0A09), linear(0x2C2621)],
            },
        }
    }

    /// The light at a point. `sharp`: how many pixels of the picture one logical pixel has.
    pub fn at(&self, x: f32, y: f32, sharp: f32) -> Light {
        let place = [(x - self.x) / self.unit, (y - self.y) / self.unit];
        let (sin, cos) = self.turn;
        // As the drawing was before it was turned.
        let [u, v] = [
            place[0] * cos - place[1] * sin,
            place[0] * sin + place[1] * cos,
        ];
        let far = u.hypot(v);
        // Each half as the way to the nearest point of its middle line, in half widths.
        let (fire, dark) = (way(Half::Fire, u, v, far), way(Half::Dark, u, v, far));
        let away = |[x, y]: [f32; 2]| (x.hypot(y) - 1.0) * HALF;
        let cover = |away: f32| (0.5 - away * self.unit * sharp).clamp(0.0, 1.0);
        let mut light = self.ground(away(fire).max(0.0), far);
        // The two hold each other: at one end the orange half lies above.
        let held = if u < 0.0 { 1.0 } else { 0.0 };
        for (half, way, there) in [
            (Half::Fire, fire, 1.0),
            (Half::Dark, dark, 1.0),
            (Half::Fire, fire, held),
        ] {
            let cover = cover(away(way)) * there;
            if cover > 0.0 {
                light = mix(light, self.surface(half, u, v, way), cover);
            }
        }
        light
    }

    fn ground(&self, fire: f32, far: f32) -> Light {
        let near = (-fire / 60.0).exp() * 0.030 + (-fire / 260.0).exp() * 0.016;
        let near = near * (1.0 - (far / 900.0).min(1.0).powi(2));
        from_fn(|i| self.palette.ground[i] + self.palette.glow[i] * near)
    }

    /// The colour of a half, with the shadow that the end of the other one throws on it.
    fn surface(&self, half: Half, u: f32, v: f32, way: [f32; 2]) -> Light {
        let palette = &self.palette;
        let along = (u / RING / 2.0 + 0.5).clamp(0.0, 1.0);
        // The band is round, so this is where its surface looks, turned as the mark is.
        let (sin, cos) = self.turn;
        let out = [way[0] * cos + way[1] * sin, way[1] * cos - way[0] * sin];
        let across = way[0].hypot(way[1]).min(1.0);
        let (light, end) = match half {
            Half::Fire => {
                let colour = mix(palette.fire[0], palette.fire[1], smooth(0.0, 0.95, along));
                // It glows: towards its edges it gets redder, not darker.
                let (crest, edge) = ((1.0 - across * across).powi(2), across.powi(4));
                let redder = [1.0, 1.0 - 0.30 * edge, 1.0 - 0.50 * edge];
                let bright = 0.86 + 0.20 * crest;
                (from_fn(|i| colour[i] * redder[i] * bright), RING)
            }
            Half::Dark => {
                let colour = mix(palette.dark[0], palette.dark[1], smooth(0.1, 0.9, along));
                let sky = (-out[0] * 0.45 - out[1] * 0.9).max(0.0);
                let fire = (out[0] * 0.75 + out[1] * 0.66).max(0.0);
                let (body, sky, fire) = (0.8 + 0.5 * sky, sky.powi(4), fire.powi(3));
                let light = from_fn(|i| {
                    colour[i] * body + palette.sky[i] * sky * 0.30 + palette.glow[i] * fire * 0.34
                });
                (light, -RING)
            }
        };
        let shade = smooth(150.0, 62.0, (u - end).hypot(v));
        scaled(light, 1.0 - 0.85 * shade)
    }
}

/// The way from the middle line of a half to a point, in half widths. Its ends are round.
fn way(half: Half, u: f32, v: f32, far: f32) -> [f32; 2] {
    match (half == Half::Fire) == (v >= 0.0) {
        // Its very middle is as far from the line on every side.
        true if far < 1.0 => [-RING / HALF, 0.0],
        true => {
            let out = (far - RING) / HALF / far;
            [u * out, v * out]
        }
        false => [(u - RING.copysign(u)) / HALF, v / HALF],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright(light: Light) -> f32 {
        light.into_iter().fold(0.0, f32::max)
    }

    #[test]
    fn the_hole_in_the_mark_is_dark_up_to_its_very_middle() {
        let scene = Scene::new(Size::new(760.0, 660.0), 432.0);
        for (x, y) in [
            (0.0, 0.0),
            (0.25, 0.0),
            (0.0, -0.25),
            (0.6, 0.6),
            (40.0, 9.0),
        ] {
            assert!(bright(scene.at(scene.x + x, scene.y + y, 2.0)) < 0.05);
        }
    }

    #[test]
    fn one_half_gives_the_light_and_the_other_is_dark() {
        let scene = Scene::new(Size::new(760.0, 660.0), 432.0);
        let on = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let far = RING * scene.unit;
            scene.at(scene.x + cos * far, scene.y + sin * far, 1.0)
        };
        // Below on the right is the orange one, above on the left the other.
        assert!(bright(on(60.0)) > 0.5 && bright(on(200.0)) < 0.1);
        let [red, green, blue] = on(60.0);
        assert!(red > green && green > blue);
    }
}
