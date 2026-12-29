//! The maths of a slab of glass with a rounded edge, seen from straight above.
//! All lengths are logical pixels, so a picture is the same at every scale.

/// How much slower light is in glass than in air.
const INDEX: f32 = 1.5;

/// A rectangle with round corners that lies on the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Plate {
    /// The same one, larger on every side.
    pub fn grown(self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
            radius: self.radius + by,
        }
    }

    /// How far a point lies inside (outside it is below zero), and the direction in which the
    /// nearest edge lies.
    pub fn edge(&self, x: f32, y: f32) -> (f32, [f32; 2]) {
        let (half_w, half_h) = (self.width / 2.0, self.height / 2.0);
        let (px, py) = (x - self.x - half_w, y - self.y - half_h);
        let (qx, qy) = (
            px.abs() - (half_w - self.radius),
            py.abs() - (half_h - self.radius),
        );
        let (sx, sy) = (px.signum(), py.signum());
        if qx > 0.0 && qy > 0.0 {
            let far = qx.hypot(qy).max(1e-6);
            return (self.radius - far, [sx * qx / far, sy * qy / far]);
        }
        if qx > qy {
            (self.radius - qx, [sx, 0.0])
        } else {
            (self.radius - qy, [0.0, sy])
        }
    }
}

/// How steep the surface is at this distance from the edge: 1 stands upright, 0 is flat. The
/// edge is a quarter of a circle, sqrt(d(2z − d)) high, so its normal needs no derivative.
pub fn slope(inside: f32, bevel: f32) -> f32 {
    (1.0 - inside / bevel).clamp(0.0, 1.0)
}

/// By how many times its thickness the glass moves what is seen through a surface this steep.
pub fn bend(slope: f32) -> f32 {
    (slope.asin() - (slope / INDEX).asin()).tan()
}

/// The part of the light that a surface this steep throws back instead of letting it through.
pub fn fresnel(slope: f32) -> f32 {
    let upright = (1.0 - slope * slope).max(0.0).sqrt();
    (1.0 - upright).powi(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATE: Plate = Plate {
        x: 10.0,
        y: 20.0,
        width: 200.0,
        height: 100.0,
        radius: 24.0,
    };

    #[test]
    fn the_edge_is_where_the_rectangle_ends() {
        assert_eq!(PLATE.edge(10.0, 70.0), (0.0, [-1.0, 0.0]));
        assert_eq!(PLATE.edge(110.0, 120.0), (0.0, [0.0, 1.0]));
        assert_eq!(PLATE.edge(110.0, 30.0), (10.0, [0.0, -1.0]));
        assert!(PLATE.edge(4.0, 70.0).0 < 0.0);
        // A corner is round: its very tip lies outside, and it points away from the middle.
        let (inside, [x, y]) = PLATE.edge(10.0, 20.0);
        assert!((inside - (24.0 - 24.0 * 2f32.sqrt())).abs() < 1e-3);
        assert!(x < 0.0 && (x - y).abs() < 1e-6 && (x.hypot(y) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn only_the_rim_bends_the_light() {
        assert_eq!(slope(0.0, 20.0), 1.0);
        assert_eq!(slope(20.0, 20.0), 0.0);
        assert_eq!(slope(500.0, 20.0), 0.0);
        assert_eq!(bend(0.0), 0.0);
        let steps: Vec<_> = (0..=20).map(|n| bend(slope(n as f32, 20.0))).collect();
        assert!(steps.is_sorted_by(|a, b| a > b));
        // Snell: at grazing light the ray goes on at 41.8 degrees to the upright.
        assert!((steps[0] - 48.19f32.to_radians().tan()).abs() < 1e-3);
        assert!(steps.iter().all(|step| step.is_finite()));
    }

    #[test]
    fn the_rim_shines_and_the_middle_does_not() {
        assert_eq!(fresnel(0.0), 0.0);
        assert_eq!(fresnel(1.0), 1.0);
        assert!(fresnel(0.5) < 0.01);
    }
}
