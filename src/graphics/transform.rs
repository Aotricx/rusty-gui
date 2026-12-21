use crate::Point;

/// Affine matrix [a, b, c, d, e, f] mapping (x, y) to (ax + cy + e, bx + dy + f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform2D(pub [f32; 6]);

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    /// Leaves all points unchanged.
    pub const IDENTITY: Self = Self::scale(1., 1.);
    /// Moves by the supplied offset.
    pub const fn translate(x: f32, y: f32) -> Self {
        Self([1., 0., 0., 1., x, y])
    }
    /// Scales each axis independently about the origin.
    pub const fn scale(x: f32, y: f32) -> Self {
        Self([x, 0., 0., y, 0., 0.])
    }
    /// Rotates clockwise in screen coordinates, in radians.
    pub fn rotate(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self([c, s, -s, c, 0., 0.])
    }
    /// Rotates clockwise by `angle` radians about `pivot`, leaving `pivot` fixed.
    pub fn rotate_about(angle: f32, pivot: Point) -> Self {
        Self::translate(-pivot.x, -pivot.y)
            .then(Self::rotate(angle))
            .then(Self::translate(pivot.x, pivot.y))
    }
    /// Scales both axes by `factor` about `pivot`, leaving `pivot` fixed.
    pub fn scale_about(factor: f32, pivot: Point) -> Self {
        Self::translate(-pivot.x, -pivot.y)
            .then(Self::scale(factor, factor))
            .then(Self::translate(pivot.x, pivot.y))
    }
    /// Returns the matrix that undoes this one, or `None` when it is singular or not finite.
    #[must_use]
    pub fn inverted(self) -> Option<Self> {
        self.inverse()
    }
    /// Applies this matrix first and the argument second.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [u, v, w, x, y, z] = next.0;
        Self([
            u * a + w * b,
            v * a + x * b,
            u * c + w * d,
            v * c + x * d,
            u * e + w * f + y,
            v * e + x * f + z,
        ])
    }
    /// Maps a point into the destination coordinate system.
    pub fn transform_point(self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }
    pub(crate) fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        (det != 0. && det.is_finite())
            .then(|| Self([d, -b, -c, a, c * f - d * e, b * e - a * f].map(|x| x / det)))
    }
    pub(crate) fn stretch(self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        // Largest singular value of the linear part.
        ((a + d).hypot(b - c) + (a - d).hypot(b + c)) * 0.5
    }
}
