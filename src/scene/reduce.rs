//! Smaller versions of a picture, for where it is shown much smaller than it is.
//!
//! Drawing takes four pixels of the picture for one on the screen. A photo shown at a tenth of its
//! size would lose nearly all of it: thin lines break up, letters fall apart and edges flicker while
//! it scrolls. So it is drawn from a version of at most twice the size it is shown in, where each
//! pixel is the mean of those it stands for. Every host gets that version, and a graphics card or a
//! page never holds the whole photo for a thumbnail.

use super::primitive::ImageData;
use std::sync::{Arc, OnceLock};

/// Each version has half the width and height of the one before.
const VERSIONS: usize = 8;
/// Below this number of pixels one thread is faster than several.
const PARALLEL_PIXELS: usize = 256 * 1024;

/// The smaller versions somebody asked for. They live as long as the picture, and all of them
/// together take a third of its memory at most.
#[derive(Clone, Debug, Default)]
pub(super) struct Reduced(Arc<[OnceLock<Arc<ImageData>>; VERSIONS]>);

impl Reduced {
    /// The version to draw `image` from when it covers `width` by `height` pixels of the screen,
    /// or `None` for the picture itself.
    pub(super) fn version(&self, image: &ImageData, size: (f32, f32)) -> Option<&Arc<ImageData>> {
        let (w, h) = (image.width() as f32, image.height() as f32);
        // Rounding must not make a half into a little less than a half.
        let ratio = (w / size.0).min(h / size.1) * 1.001;
        if !ratio.is_finite() || ratio < 2. || image.rgba().is_empty() {
            return None;
        }
        let halvings = (ratio.log2() as usize).min(VERSIONS);
        let version = self.0.get(halvings - 1)?;
        Some(version.get_or_init(|| Arc::new(image.reduced(halvings as u32))))
    }
}

/// `rgba` with half the width and height, `halvings` times.
pub(super) fn reduce(
    rgba: &[u8],
    (width, height): (u32, u32),
    opaque: bool,
    halvings: u32,
) -> (u32, u32, Vec<u8>) {
    let half = |side: u32| ((side + (1 << halvings >> 1)) >> halvings).max(1);
    let (w, h) = (half(width) as usize, half(height) as usize);
    let (width, height) = (width as usize, height as usize);
    let columns: Vec<usize> = (0..=w).map(|x| x * width / w).collect();
    let mut out = vec![0; w * h * 4];
    let rows = |part: &mut [u8], first: usize| {
        let mut sums = vec![[0u64; 4]; w];
        for (y, row) in (first..).zip(part.chunks_exact_mut(w * 4)) {
            sums.fill([0; 4]);
            let lines = y * height / h..(y + 1) * height / h;
            let tall = lines.len() as u64;
            for line in rgba[lines.start * width * 4..lines.end * width * 4].chunks_exact(width * 4)
            {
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
    };
    let threads = if width * height >= PARALLEL_PIXELS {
        crate::paint::blit_threads().min(h)
    } else {
        1
    };
    if threads <= 1 {
        rows(&mut out, 0);
    } else {
        let per = h.div_ceil(threads);
        std::thread::scope(|scope| {
            for (i, part) in out.chunks_mut(per * w * 4).enumerate() {
                let rows = &rows;
                scope.spawn(move || rows(part, i * per));
            }
        });
    }
    (w as u32, h as u32, out)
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
}
