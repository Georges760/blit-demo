//! The board in space. The world's axes: X right, Y up the window, Z toward the viewer, who looks
//! down on a table: gravity pulls along -Z. The board's axes: X right of its screen, Y up it, Z out
//! of it. Its orientation turns toward the one asked (dragged in the window) at a bounded rate, so
//! that its gyroscope sees what the window shows within its range; its accelerometer feels the
//! table's reaction to gravity.

/// A rotation, as a unit quaternion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn normalize(v: Vec3) -> Vec3 {
    let n = dot(v, v).sqrt();
    if n > 0.0 { v.map(|c| c / n) } else { v }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// `angle` radians about `axis`.
    pub fn axis_angle(axis: Vec3, angle: f64) -> Self {
        let [x, y, z] = normalize(axis);
        let (s, c) = (angle / 2.0).sin_cos();
        Self {
            w: c,
            x: x * s,
            y: y * s,
            z: z * s,
        }
    }

    /// The shortest rotation taking the unit vector `a` to `b`.
    pub fn between(a: Vec3, b: Vec3) -> Self {
        let c = cross(a, b);
        Self {
            w: 1.0 + dot(a, b),
            x: c[0],
            y: c[1],
            z: c[2],
        }
        .normalize()
    }

    /// `self` after `other`: `other` first.
    pub fn mul(self, o: Self) -> Self {
        Self {
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
        }
    }

    pub fn conj(self) -> Self {
        Self {
            w: self.w,
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }

    pub fn normalize(self) -> Self {
        let n = (self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if n == 0.0 {
            return Self::IDENTITY;
        }
        Self {
            w: self.w / n,
            x: self.x / n,
            y: self.y / n,
            z: self.z / n,
        }
    }

    pub fn rotate(self, v: Vec3) -> Vec3 {
        let q = [self.x, self.y, self.z];
        let t = cross(q, v).map(|c| 2.0 * c);
        let u = cross(q, t);
        [
            v[0] + self.w * t[0] + u[0],
            v[1] + self.w * t[1] + u[1],
            v[2] + self.w * t[2] + u[2],
        ]
    }

    /// Its axis and angle, the angle within 0..=π.
    pub fn axis_angle_of(self) -> (Vec3, f64) {
        let q = if self.w < 0.0 {
            Self {
                w: -self.w,
                x: -self.x,
                y: -self.y,
                z: -self.z,
            }
        } else {
            self
        };
        let s = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt();
        if s < 1e-12 {
            return ([0.0, 0.0, 1.0], 0.0);
        }
        ([q.x / s, q.y / s, q.z / s], 2.0 * s.atan2(q.w))
    }
}

/// The world's up: what the accelerometer feels at rest, 1 g.
const UP: Vec3 = [0.0, 0.0, 1.0];

pub struct Motion {
    /// The orientation asked, board to world.
    pub target: Quat,
    /// The board's.
    pub current: Quat,
    /// The fastest it turns, radians per second.
    pub max_rate: f64,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            target: Quat::IDENTITY,
            current: Quat::IDENTITY,
            max_rate: 360f64.to_radians(),
        }
    }
}

impl Motion {
    /// Turns the board toward the target for `dt` seconds; its rotation then, radians per
    /// second, in its own axes.
    pub fn step(&mut self, dt: f64) -> Vec3 {
        if dt <= 0.0 {
            return [0.0; 3];
        }
        let (axis, angle) = self.target.mul(self.current.conj()).axis_angle_of();
        let turn = angle.min(self.max_rate * dt);
        if turn < 1e-9 {
            self.current = self.target;
            return [0.0; 3];
        }
        self.current = Quat::axis_angle(axis, turn).mul(self.current).normalize();
        let rate = axis.map(|c| c * turn / dt);
        self.current.conj().rotate(rate)
    }

    /// The table's reaction to gravity in the board's axes, g.
    pub fn up(&self) -> Vec3 {
        self.current.conj().rotate(UP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn a_board_raised_on_its_right_feels_up_toward_its_right() {
        let mut motion = Motion::default();
        // 30° about the board's Y: its right edge rises toward the viewer
        motion.target = Quat::axis_angle([0.0, 1.0, 0.0], -30f64.to_radians());
        for _ in 0..100 {
            motion.step(0.01);
        }
        let up = motion.up();
        assert!(close(up, [0.5, 0.0, 3f64.sqrt() / 2.0]), "{up:?}");
    }

    #[test]
    fn a_spin_is_seen_by_the_gyroscope_at_the_bounded_rate() {
        let mut motion = Motion::default();
        motion.target = Quat::axis_angle([0.0, 0.0, 1.0], 90f64.to_radians());
        let rate = motion.step(0.1);
        // 360°/s at most: 36° in 0.1 s, counterclockwise about Z
        assert!(close(rate, [0.0, 0.0, 360f64.to_radians()]), "{rate:?}");
        let mut turned = 36.0;
        for _ in 0..10 {
            turned += motion.step(0.1)[2].to_degrees() * 0.1;
        }
        assert!((turned - 90.0).abs() < 1e-6, "{turned}");
        assert_eq!(motion.current, motion.target);
    }
}
