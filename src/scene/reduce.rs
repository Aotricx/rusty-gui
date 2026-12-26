//! Smaller versions of a picture, for where it is shown much smaller than it is.
//!
//! Drawing takes four pixels of the picture for one on the screen. A photo shown at a tenth of its
//! size would lose nearly all of it: thin lines break up, letters fall apart and edges flicker while
//! it scrolls. So it is drawn from a version of at most twice the size it is shown in, where each
//! pixel is the mean of those it stands for. Every host gets that version, and a graphics card or a
//! page never holds the whole photo for a thumbnail.

use super::primitive::ImageData;
use std::{
    cell::Cell,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

/// Each version has half the width and height of the one before.
const VERSIONS: usize = 8;
/// Below this number of pixels one thread is faster than several.
const PARALLEL_PIXELS: usize = 256 * 1024;
/// Pixels of a photo that a page may read for one frame. That takes some milliseconds.
const PIXELS_FOR_A_FRAME: usize = 2 << 20;

/// How much of large pictures a frame may still read to make them smaller.
pub(crate) struct Allowance {
    left: Cell<usize>,
    waits: Cell<bool>,
}

impl Allowance {
    /// For each frame of a host. Several threads are done with a photo long before the frame is.
    /// A page has only one.
    pub(crate) fn of_a_frame() -> usize {
        if crate::paint::blit_threads() > 1 {
            usize::MAX
        } else {
            PIXELS_FOR_A_FRAME
        }
    }
    pub(crate) const fn new(pixels: usize) -> Self {
        Self {
            left: Cell::new(pixels),
            waits: Cell::new(false),
        }
    }
    /// Whether a picture is not finished and wants another frame.
    pub(crate) fn waits(&self) -> bool {
        self.waits.get()
    }
}

/// The smaller versions somebody asked for. They live as long as the picture, and all of them
/// together take a third of its memory at most.
#[derive(Clone, Debug, Default)]
pub(super) struct Reduced(Arc<Versions>);

#[derive(Debug, Default)]
struct Versions {
    made: [OnceLock<Arc<ImageData>>; VERSIONS],
    begun: Mutex<[Option<Begun>; VERSIONS]>,
}

/// A version that several frames make.
#[derive(Debug)]
struct Begun {
    rgba: Vec<u8>,
    rows: usize,
    /// Single pixels of the picture, to show in the meantime.
    rough: ImageData,
}

impl Reduced {
    /// The version to draw `image` from when it covers `width` by `height` pixels of the screen,
    /// or `None` for the picture itself.
    pub(super) fn version(&self, image: &ImageData, size: (f32, f32)) -> Option<&Arc<ImageData>> {
        let halvings = Self::halvings(image, size)?;
        let version = self.0.made.get(halvings - 1)?;
        Some(version.get_or_init(|| Arc::new(image.reduced(halvings as u32))))
    }
    /// The same within `allowance`, or a rough one until later frames have finished it.
    pub(super) fn version_within(
        &self,
        image: &ImageData,
        size: (f32, f32),
        allowance: &Allowance,
    ) -> Option<ImageData> {
        let n = Self::halvings(image, size)?;
        let made = self.0.made.get(n - 1)?;
        if let Some(made) = made.get() {
            return Some(ImageData::clone(made));
        }
        let (width, height) = (image.width() as usize, image.height() as usize);
        let left = allowance.left.get();
        if width * height <= left {
            allowance.left.set(left - width * height);
            return self.version(image, size).map(|made| ImageData::clone(made));
        }
        let (w, h) = halved((image.width(), image.height()), n as u32);
        let mut all = self.0.begun.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = all.get_mut(n - 1)?;
        let begun = slot.get_or_insert_with(|| Begun {
            rgba: vec![0; w * h * 4],
            rows: 0,
            rough: image.rough((w, h)),
        });
        if left > 0 {
            let rows = (left * h / (width * height)).clamp(1, h - begun.rows);
            let part = &mut begun.rgba[begun.rows * w * 4..][..rows * w * 4];
            let source = (image.rgba(), (width, height), image.is_opaque());
            means(source, (w, h), part, begun.rows);
            begun.rows += rows;
            allowance
                .left
                .set(left.saturating_sub(width * height * rows / h));
        }
        if begun.rows < h {
            allowance.waits.set(true);
            return Some(begun.rough.clone());
        }
        let rgba = slot.take()?.rgba;
        let made = made.get_or_init(|| Arc::new(image.with_pixels((w as u32, h as u32), rgba)));
        Some(ImageData::clone(made))
    }
    fn halvings(image: &ImageData, size: (f32, f32)) -> Option<usize> {
        let (w, h) = (image.width() as f32, image.height() as f32);
        // Rounding must not make a half into a little less than a half.
        let ratio = (w / size.0).min(h / size.1) * 1.001;
        if !ratio.is_finite() || ratio < 2. || image.rgba().is_empty() {
            return None;
        }
        Some((ratio.log2() as usize).min(VERSIONS))
    }
}

/// The size of a picture after `halvings`.
fn halved((width, height): (u32, u32), halvings: u32) -> (usize, usize) {
    let half = |side: u32| ((side + (1 << halvings >> 1)) >> halvings).max(1) as usize;
    (half(width), half(height))
}

/// `rgba` with half the width and height, `halvings` times.
pub(super) fn reduce(
    rgba: &[u8],
    size: (u32, u32),
    opaque: bool,
    halvings: u32,
) -> (u32, u32, Vec<u8>) {
    let (w, h) = halved(size, halvings);
    let size = (size.0 as usize, size.1 as usize);
    let source = (rgba, size, opaque);
    let mut out = vec![0; w * h * 4];
    let threads = if size.0 * size.1 >= PARALLEL_PIXELS {
        crate::paint::blit_threads().min(h)
    } else {
        1
    };
    if threads <= 1 {
        means(source, (w, h), &mut out, 0);
    } else {
        let per = h.div_ceil(threads);
        std::thread::scope(|scope| {
            for (i, part) in out.chunks_mut(per * w * 4).enumerate() {
                scope.spawn(move || means(source, (w, h), part, i * per));
            }
        });
    }
    (w as u32, h as u32, out)
}

/// Writes rows of a version of `w` by `h` pixels into `part`, beginning with row `first`.
fn means(
    (rgba, (width, height), opaque): (&[u8], (usize, usize), bool),
    (w, h): (usize, usize),
    part: &mut [u8],
    first: usize,
) {
    let columns: Vec<usize> = (0..=w).map(|x| x * width / w).collect();
    let mut sums = vec![[0u64; 4]; w];
    for (y, row) in (first..).zip(part.chunks_exact_mut(w * 4)) {
        sums.fill([0; 4]);
        let lines = y * height / h..(y + 1) * height / h;
        let tall = lines.len() as u64;
        for line in rgba[lines.start * width * 4..lines.end * width * 4].chunks_exact(width * 4) {
            for (sum, x) in sums.iter_mut().zip(columns.windows(2)) {
                let mut own = [0u32; 4];
                for p in line[x[0] * 4..x[1] * 4].chunks_exact(4) {
                    // The color of a pixel that nobody sees must not tint the others.
                    let a = if opaque { 1 } else { u32::from(p[3]) };
                    own[0] += u32::from(p[0]) * a;
                    own[1] += u32::from(p[1]) * a;
                    own[2] += u32::from(p[2]) * a;
                    own[3] += a;
                }
                for (sum, own) in sum.iter_mut().zip(own) {
                    *sum += u64::from(own);
                }
            }
        }
        for ((p, sum), x) in row.chunks_exact_mut(4).zip(&sums).zip(columns.windows(2)) {
            let alpha = sum[3].max(1);
            for (c, sum) in p.iter_mut().zip(sum) {
                *c = ((sum + alpha / 2) / alpha) as u8;
            }
            let count = tall * (x[1] - x[0]) as u64;
            p[3] = if opaque {
                255
            } else {
                ((sum[3] + count / 2) / count) as u8
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reduced_picture_is_the_mean_of_its_pixels_whatever_its_size() {
        for (w, h) in [(1, 1), (5, 3), (64, 64), (640, 481), (1, 900)] {
            for halvings in 1..=VERSIONS as u32 {
                let rgba: Vec<u8> = [200, 100, 50, 255].repeat((w * h) as usize);
                let (rw, rh, out) = reduce(&rgba, (w, h), true, halvings);
                assert_eq!(out.len(), (rw * rh * 4) as usize);
                assert!(out.chunks_exact(4).all(|p| p == [200, 100, 50, 255]));
            }
        }
        let stripes = [[0, 0, 0, 255], [255, 255, 255, 255]].concat().repeat(8);
        assert_eq!(
            reduce(&stripes, (8, 2), true, 1).2,
            [128, 128, 128, 255].repeat(4)
        );
        // What nobody sees leaves its color behind.
        let edge = [[255, 0, 0, 255], [0, 255, 0, 0]].concat().repeat(2);
        assert_eq!(reduce(&edge, (2, 2), false, 1).2, [255, 0, 0, 128]);
    }

    #[test]
    fn a_photo_made_smaller_over_several_frames_is_the_same_in_the_end() {
        let size = (300u32, 200u32);
        let rgba: Vec<u8> = (0..size.0 * size.1 * 4)
            .map(|i| (i.wrapping_mul(i) >> 5) as u8)
            .collect();
        let make = || ImageData::new(size.0, size.1, rgba.clone()).unwrap_or_else(|| panic!());
        let (once, photo) = (make(), make());
        let mut frames = 0;
        let made = loop {
            let allowance = Allowance::new(9_000);
            let shown = photo.sized_within(60., 40., &allowance);
            frames += 1;
            assert!(shown.width() < 100, "the whole photo is never sent");
            if !allowance.waits() {
                break shown;
            }
        };
        assert_eq!(frames, 8);
        assert_eq!(made.rgba(), once.sized(60., 40.).rgba());
    }
}
