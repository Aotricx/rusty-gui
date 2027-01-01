use super::*;
pub(super) type V = [f64; 3];
pub(super) const X: V = [1., 0., 0.];
pub(super) const Y: V = [0., 1., 0.];
pub(super) const Z: V = [0., 0., 1.];
pub(super) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn cross([x, y, z]: V, [a, b, c]: V) -> V {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
pub(super) fn mul(a: V, b: f64) -> V {
    a.map(|v| v * b)
}
pub(super) fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn unit(a: V) -> V {
    let len = dot(a, a).sqrt();
    if len > 0. && len.is_finite() {
        mul(a, len.recip())
    } else {
        [0.; 3]
    }
}
pub(super) fn valid(a: V) -> bool {
    a.iter().all(|v| v.abs() <= 1e30)
}
fn rotate(p: V, axis: V, angle: f64) -> V {
    let (s, c) = angle.sin_cos();
    add(
        add(mul(p, c), mul(cross(axis, p), s)),
        mul(axis, dot(p, axis) * (1. - c)),
    )
}
/// Affine placement, stored as three rows and a translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform3d {
    pub(super) rows: [V; 3],
    pub(super) offset: V,
}
impl Default for Transform3d {
    fn default() -> Self {
        Self {
            rows: [X, Y, Z],
            offset: [0.; 3],
        }
    }
}
impl Transform3d {
    /// Reject non-finite, singular and numerically unusable transforms.
    pub fn new(rows: [[f64; 3]; 3], offset: [f64; 3]) -> Result<Self, SceneError> {
        let [x, y, z] = rows;
        let det = dot(x, cross(y, z));
        if !valid(offset)
            || !rows.into_iter().all(valid)
            || det.abs() < 1e-30
            || dot(unit(x), cross(unit(y), unit(z))).abs() < 1e-12
        {
            return Err(SceneError::Transform);
        }
        Ok(Self { rows, offset })
    }
    pub(super) fn linear(self, p: V) -> V {
        self.rows.map(|r| dot(r, p))
    }
    /// Local to world position.
    pub fn point(self, p: [f64; 3]) -> [f64; 3] {
        add(self.linear(p), self.offset)
    }
    pub(super) fn normals(self) -> Self {
        let [a, b, c] = self.rows;
        let det = dot(a, cross(b, c));
        Self {
            rows: [cross(b, c), cross(c, a), cross(a, b)].map(|v| mul(v, 1. / det)),
            offset: [0.; 3],
        }
    }
    pub(super) fn after(self, t: Self) -> Self {
        Self {
            rows: self
                .rows
                .map(|r| std::array::from_fn(|i| dot(r, t.rows.map(|s| s[i])))),
            offset: self.point(t.offset),
        }
    }
    pub(super) fn bounds(self, b: Bounds) -> Bounds {
        let c = self.point(b.center());
        let d = self
            .rows
            .map(|r| dot(r.map(f64::abs), mul(sub(b.hi, b.lo), 0.5)));
        Bounds {
            lo: sub(c, d),
            hi: add(c, d),
        }
    }
}
/// Standard Z-up views. Front looks along positive Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View3d {
    /// From above.
    Top,
    /// From below.
    Bottom,
    /// From negative Y.
    Front,
    /// From positive Y.
    Back,
    /// From negative X.
    Left,
    /// From positive X.
    Right,
    /// Equal foreshortening along all axes.
    Isometric,
}
/// Orthographic camera. The target plane has signed depth zero, smaller values are closer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3d {
    /// World point at the middle of the view.
    pub target: [f64; 3],
    /// World units spanning the view vertically.
    pub height: f64,
    pub(super) axes: [V; 3],
}
impl Default for Camera3d {
    fn default() -> Self {
        let mut c = Self {
            target: [0.; 3],
            height: 2.,
            axes: [X, Y, Z],
        };
        c.orient(View3d::Isometric);
        c
    }
}
impl Camera3d {
    /// Right, up and toward the viewer, in world coordinates.
    pub fn axes(&self) -> [[f64; 3]; 3] {
        self.axes
    }
    /// Face the camera along the supplied outward normal.
    pub fn look_at(&mut self, normal: [f64; 3]) -> bool {
        let n = unit(normal);
        if n == [0.; 3] {
            return false;
        }
        let r = if n[2].abs() > 1. - 1e-12 {
            unit(cross(mul(Y, n[2]), n))
        } else {
            unit(cross(Z, n))
        };
        self.axes = [r, cross(n, r), n];
        true
    }
    /// Set orientation without changing framing.
    pub fn orient(&mut self, view: View3d) {
        use View3d::*;
        self.look_at(match view {
            Top => Z,
            Bottom => mul(Z, -1.),
            Front => mul(Y, -1.),
            Back => Y,
            Left => mul(X, -1.),
            Right => X,
            Isometric => [1., -1., 1.],
        });
    }
    pub(super) fn map(self, r: Rect) -> Transform3d {
        let [x, y, z] = self.axes;
        let s = r.height as f64 / self.height;
        let mut m = Transform3d {
            rows: [mul(x, s), mul(y, -s), mul(z, -1.)],
            offset: [0.; 3],
        };
        m.offset = sub(
            [r.center().x.into(), r.center().y.into(), 0.],
            m.linear(self.target),
        );
        m
    }
    /// Point under a logical pixel at the given signed depth.
    pub fn unproject(&self, r: Rect, p: Point, depth: f64) -> [f64; 3] {
        let s = self.height / f64::from(r.height.max(f32::EPSILON));
        let [x, y, z] = self.axes;
        add(
            sub(self.target, mul(z, depth)),
            add(
                mul(x, f64::from(p.x - r.center().x) * s),
                mul(y, f64::from(r.center().y - p.y) * s),
            ),
        )
    }
    /// Move content by a logical screen displacement.
    pub fn pan(&mut self, r: Rect, delta: Point) {
        let c = r.center();
        self.target = self.unproject(r, Point::new(c.x - delta.x, c.y - delta.y), 0.);
    }
    /// Magnify around a fixed pixel.
    pub fn zoom(&mut self, r: Rect, p: Point, factor: f64) {
        if factor > 0. && factor.is_finite() {
            let fixed = self.unproject(r, p, 0.);
            self.height = (self.height / factor).clamp(1e-30, 1e33);
            self.target = add(self.target, sub(fixed, self.unproject(r, p, 0.)));
        }
    }
    fn turn(&mut self, pivot: V, axis: V, a: f64) {
        if !a.is_finite() || !valid(pivot) {
            return;
        }
        self.target = add(pivot, rotate(sub(self.target, pivot), axis, a));
        let [r, _, n] = self.axes.map(|v| unit(rotate(v, axis, a)));
        let up = unit(cross(n, r));
        self.axes = [cross(up, n), up, n];
    }
    /// Yaw about world Z and pitch about camera right, in radians.
    pub fn orbit(&mut self, pivot: [f64; 3], yaw: f64, pitch: f64) {
        self.turn(pivot, Z, yaw);
        self.turn(pivot, self.axes[0], pitch);
    }
    pub(super) fn twist(&mut self, p: V, angle: f64) {
        self.turn(p, self.axes[2], angle)
    }
    // Shortest rotation between the two frames. At a half turn recover the
    // axis from the longest column of R+I instead of dividing by sin(pi).
    pub(super) fn between(mut self, b: Self, t: f64) -> Self {
        if t >= 1. {
            return b;
        }
        let mut skew = [0.; 3];
        let mut trace = 0.;
        for (x, y) in self.axes.into_iter().zip(b.axes) {
            skew = add(skew, cross(x, y));
            trace += dot(x, y)
        }
        let angle = ((trace - 1.) * 0.5).clamp(-1., 1.).acos();
        let mut axis = unit(skew);
        if angle > std::f64::consts::PI - 1e-6 {
            let mut longest = [0.; 3];
            for v in [X, Y, Z] {
                let mut w = v;
                for (x, y) in self.axes.into_iter().zip(b.axes) {
                    w = add(w, mul(y, dot(x, v)))
                }
                if dot(w, w) > dot(longest, longest) {
                    longest = w
                }
            }
            axis = unit(longest);
            if dot(axis, skew) < 0. {
                axis = mul(axis, -1.)
            }
        }
        if axis != [0.; 3] {
            self.turn(self.target, axis, t * angle)
        }
        self.target = add(self.target, mul(sub(b.target, self.target), t));
        self.height *= (b.height / self.height).powf(t);
        self
    }
}
