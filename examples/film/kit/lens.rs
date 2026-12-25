//! Where things are in the room, and what the camera makes of it.
//!
//! The room is measured in thousandths: the short side of the picture is 1000 wide, zero is the
//! middle, y points down and z away from the camera. So a scene fits every format.

/// Where a plane is and how it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// How large one logical pixel is.
    pub size: f32,
    /// Degrees: `tip` leans the top away, `turn` the right side, `roll` goes clockwise.
    pub tip: f32,
    pub turn: f32,
    pub roll: f32,
    pub seen: f32,
}
impl Pose {
    pub const fn at(x: f32, y: f32, size: f32) -> Self {
        Self {
            x,
            y,
            z: 0.,
            size,
            tip: 0.,
            turn: 0.,
            roll: 0.,
            seen: 1.,
        }
    }
    pub const fn deep(mut self, z: f32) -> Self {
        self.z = z;
        self
    }
    pub const fn leaning(mut self, tip: f32, turn: f32, roll: f32) -> Self {
        self.tip = tip;
        self.turn = turn;
        self.roll = roll;
        self
    }
    pub const fn seen(mut self, seen: f32) -> Self {
        self.seen = seen;
        self
    }
    /// Where a logical place of a plane is in the room.
    pub fn place(&self, middle: (f32, f32), at: (f32, f32)) -> [f32; 3] {
        let axes = turned(self.tip, self.turn, self.roll);
        let (u, v) = ((at.0 - middle.0) * self.size, (at.1 - middle.1) * self.size);
        let go = |i: usize| axes[0][i] * u + axes[1][i] * v;
        [self.x + go(0), self.y + go(1), self.z + go(2)]
    }
}

/// The camera: what it looks at, how near it is, and what it holds in focus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub tip: f32,
    pub turn: f32,
    pub roll: f32,
    /// How strongly things away from `focus` blur, in thousandths for a doubled distance.
    pub open: f32,
    pub focus: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            zoom: 1.,
            tip: 0.,
            turn: 0.,
            roll: 0.,
            open: 0.,
            focus: 0.,
        }
    }
}
/// The distance at which one thousandth is one thousandth of the short side.
pub const FAR: f32 = 2600.;

type V = [f32; 3];
/// Three axes as they stand after a turn.
fn turned(tip: f32, turn: f32, roll: f32) -> [V; 3] {
    let (sx, cx) = tip.to_radians().sin_cos();
    let (sy, cy) = turn.to_radians().sin_cos();
    let (sz, cz) = roll.to_radians().sin_cos();
    let go = |v: V| {
        let v = [v[0] * cz - v[1] * sz, v[0] * sz + v[1] * cz, v[2]];
        let v = [v[0], v[1] * cx + v[2] * sx, -v[1] * sx + v[2] * cx];
        [v[0] * cy - v[2] * sy, v[1], v[0] * sy + v[2] * cy]
    };
    [go([1., 0., 0.]), go([0., 1., 0.]), go([0., 0., 1.])]
}

/// Takes a place on a plane to the frame and back.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    /// Rows for x, y and the divisor.
    pub to: [V; 3],
    pub back: [V; 3],
}
impl Way {
    /// `middle` is the logical place that lies at the pose; `frame` the picture in pixels.
    pub fn new(pose: &Pose, middle: (f32, f32), camera: &Camera, frame: (f32, f32)) -> Self {
        let own = turned(pose.tip, pose.turn, pose.roll);
        let eye = turned(camera.tip, camera.turn, camera.roll);
        let see = |v: V| -> V {
            let k = camera.zoom;
            let row = |i: usize| (eye[0][i] * v[0] + eye[1][i] * v[1] + eye[2][i] * v[2]) * k;
            [row(0), row(1), row(2)]
        };
        let s = pose.size;
        let a = see(own[0].map(|v| v * s));
        let b = see(own[1].map(|v| v * s));
        let mut c = see([pose.x - camera.x, pose.y - camera.y, pose.z]);
        (0..3).for_each(|i| c[i] -= a[i] * middle.0 + b[i] * middle.1);
        let unit = frame.0.min(frame.1) / 1000.;
        let (cx, cy) = (frame.0 * 0.5, frame.1 * 0.5);
        let depth = [a[2] / FAR, b[2] / FAR, 1. + c[2] / FAR];
        let row = |i: usize, mid: f32| {
            let v = [a[i], b[i], c[i]];
            std::array::from_fn(|j| v[j] * unit + mid * depth[j])
        };
        let to = [row(0, cx), row(1, cy), depth];
        Self {
            to,
            back: inverse(&to),
        }
    }
    pub fn there(&self, x: f32, y: f32) -> (f32, f32) {
        walk(&self.to, x, y)
    }
    pub fn here(&self, x: f32, y: f32) -> (f32, f32) {
        walk(&self.back, x, y)
    }
    /// How far away a logical place is, 1 being the plane of the frame.
    pub fn depth(&self, x: f32, y: f32) -> f32 {
        let d = &self.to[2];
        d[0] * x + d[1] * y + d[2]
    }
    /// Pixels of the frame for one logical pixel at this place, along the longer axis.
    pub fn growth(&self, x: f32, y: f32) -> f32 {
        let (p, q, r) = (
            self.there(x, y),
            self.there(x + 0.5, y),
            self.there(x, y + 0.5),
        );
        let long = |a: (f32, f32)| (a.0 - p.0).hypot(a.1 - p.1) * 2.;
        long(q).max(long(r))
    }
}
fn walk(m: &[V; 3], x: f32, y: f32) -> (f32, f32) {
    let w = m[2][0] * x + m[2][1] * y + m[2][2];
    let w = if w.abs() < 1e-6 { 1e-6 } else { w };
    (
        (m[0][0] * x + m[0][1] * y + m[0][2]) / w,
        (m[1][0] * x + m[1][1] * y + m[1][2]) / w,
    )
}
fn inverse(m: &[V; 3]) -> [V; 3] {
    let c = |a: usize, b: usize, x: usize, y: usize| m[a][x] * m[b][y] - m[a][y] * m[b][x];
    let det = m[0][0] * c(1, 2, 1, 2) - m[0][1] * c(1, 2, 0, 2) + m[0][2] * c(1, 2, 0, 1);
    let k = if det.abs() < 1e-12 { 0. } else { 1. / det };
    [
        [c(1, 2, 1, 2) * k, -c(0, 2, 1, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 2, 0, 2) * k, c(0, 2, 0, 2) * k, -c(0, 1, 0, 2) * k],
        [c(1, 2, 0, 1) * k, -c(0, 2, 0, 1) * k, c(0, 1, 0, 1) * k],
    ]
}
