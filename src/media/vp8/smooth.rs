//! Smooths the edges between squares, where a real edge would be much stronger.

/// How much an edge may differ and is still smoothed.
#[derive(Clone, Copy, Default)]
pub(super) struct Limits {
    /// Between squares of 16 pixels, and of 4.
    pub outer: i32,
    pub inner: i32,
    pub inside: i32,
    /// Above this the pixels beside the edge are detail.
    pub detail: i32,
}

fn small(v: i32) -> i32 {
    v.clamp(-128, 127)
}
fn byte(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// The eight pixels across an edge, `step` apart. `at` is the first behind it.
struct Edge<'a> {
    plane: &'a mut [u8],
    at: usize,
    step: usize,
}
impl Edge<'_> {
    fn p(&self, i: usize) -> i32 {
        self.plane[self.at - (i + 1) * self.step].into()
    }
    fn q(&self, i: usize) -> i32 {
        self.plane[self.at + i * self.step].into()
    }
    /// Moves the pixels `i` away from the edge toward each other.
    fn close(&mut self, i: usize, before: i32, behind: i32) {
        let (p, q) = (byte(self.p(i) + before), byte(self.q(i) - behind));
        self.plane[self.at - (i + 1) * self.step] = p;
        self.plane[self.at + i * self.step] = q;
    }
    fn even(&self, limit: i32) -> bool {
        (self.p(0) - self.q(0)).abs() * 2 + ((self.p(1) - self.q(1)).abs() >> 1) <= limit
    }
    fn calm(&self, limit: i32) -> bool {
        (0..3).all(|i| {
            (self.p(i) - self.p(i + 1)).abs() <= limit && (self.q(i) - self.q(i + 1)).abs() <= limit
        })
    }
    fn detail(&self, limit: i32) -> bool {
        (self.p(1) - self.p(0)).abs() > limit || (self.q(1) - self.q(0)).abs() > limit
    }
    /// Changes one pixel on each side, and a second when there is no `detail`.
    fn little(&mut self, detail: bool) {
        let far = if detail {
            small(self.p(1) - self.q(1))
        } else {
            0
        };
        let a = small(3 * (self.q(0) - self.p(0)) + far);
        let behind = (a + 4).min(127) >> 3;
        let before = (a + 3).min(127) >> 3;
        self.close(0, before, behind);
        if !detail {
            let a = (behind + 1) >> 1;
            self.close(1, a, a);
        }
    }
    /// Changes three on each side.
    fn much(&mut self) {
        let w = small(small(self.p(1) - self.q(1)) + 3 * (self.q(0) - self.p(0)));
        for (i, part) in [27, 18, 9].into_iter().enumerate() {
            let a = (part * w + 63) >> 7;
            self.close(i, a, a);
        }
    }
}

/// Smooths an edge that starts at `at` and is `length` pixels long. `step` leads across it and
/// `along` to its next pixel.
pub(super) fn edge(
    plane: &mut [u8],
    at: usize,
    (step, along): (usize, usize),
    length: usize,
    limits: &Limits,
    outer: bool,
) {
    let limit = if outer { limits.outer } else { limits.inner };
    for i in 0..length {
        let mut e = Edge {
            plane,
            at: at + i * along,
            step,
        };
        if !e.even(limit) || !e.calm(limits.inside) {
            continue;
        }
        let detail = e.detail(limits.detail);
        if outer && !detail {
            e.much();
        } else {
            e.little(detail);
        }
    }
}

/// The quicker way some files ask for. It changes brightness only.
pub(super) fn quick(plane: &mut [u8], at: usize, (step, along): (usize, usize), limit: i32) {
    for i in 0..16 {
        let mut e = Edge {
            plane,
            at: at + i * along,
            step,
        };
        if e.even(limit) {
            e.little(true);
        }
    }
}
