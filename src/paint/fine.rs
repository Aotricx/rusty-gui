//! How sharp pictures are that the processor paints while something moves.
//!
//! A turned photo, a character or a pot is pixels that the processor makes anew for every frame.
//! On a slow phone that takes longer than a frame has. The host then halves what it asks for: the
//! motion stays smooth, and nobody sees in a moving picture what is missing. As soon as nothing
//! moves, the host paints once more with every pixel of the screen.
use std::cell::Cell;

thread_local!(static NOW: Cell<f32> = const { Cell::new(1.) });

/// The share of the pixels in a row that are painted now, up to 1.
pub(crate) fn fine() -> f32 {
    NOW.get()
}
/// The scale to paint pixels at that a screen of `scale` shows.
pub(crate) fn scale(scale: f32) -> f32 {
    let fine = fine();
    if fine < 1. {
        (scale * fine).max(scale.min(1.))
    } else {
        scale
    }
}

/// Watches how long the frames of a host take.
#[derive(Debug)]
pub(crate) struct Sharpness {
    share: f32,
    /// What this device could keep up with when something moved last.
    learned: f32,
    /// Slow frames in a row.
    slow: u32,
}
impl Default for Sharpness {
    fn default() -> Self {
        Self {
            share: 1.,
            learned: 1.,
            slow: 0,
        }
    }
}
impl Sharpness {
    /// A frame has 16 milliseconds, of which the page needs its part to show it.
    const ROOM: f32 = 8.;
    /// One slow frame is a page that opens. Three are a device that does not keep up.
    const PATIENCE: u32 = 3;
    const LEAST: f32 = 0.5;

    pub fn paint<R>(&self, work: impl FnOnce() -> R) -> R {
        let before = NOW.replace(self.share);
        let result = work();
        NOW.set(before);
        result
    }
    /// A frame took `ms`, the one before it is `gap` milliseconds ago, and `moves` says whether the
    /// next one follows by itself. Returns whether it has to be painted once more, as it is the last
    /// one and not sharp.
    pub fn told(&mut self, ms: f32, gap: f32, moves: bool) -> bool {
        if !moves {
            self.slow = 0;
            return std::mem::replace(&mut self.share, 1.) < 1.;
        }
        // What moves thirty times a second, such as a character, has twice the time.
        let room = if gap > 25. {
            Self::ROOM * 2.
        } else {
            Self::ROOM
        };
        if ms <= room {
            self.slow = 0;
            return false;
        }
        // One that takes several times as long as it may is felt at once.
        self.slow += if ms > room * 4. { 2 } else { 1 };
        if self.share > self.learned {
            self.share = self.learned;
        } else if self.slow >= Self::PATIENCE && self.share > Self::LEAST {
            // The work grows with the pixels, so with the square.
            let fits = (room / ms).sqrt().clamp(Self::LEAST, 0.85);
            self.share = (self.share * fits).max(Self::LEAST);
            self.learned = self.share;
            self.slow = 0;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_device_moves_with_fewer_pixels_and_rests_with_all() {
        let mut host = Sharpness::default();
        // A page that opens slowly stays sharp.
        assert!(!host.told(90., 90., true));
        for _ in 0..20 {
            assert!(!host.told(3., 16., true));
        }
        assert_eq!(host.paint(|| scale(3.)), 3.);
        for _ in 0..20 {
            assert!(!host.told(20., 20., true));
        }
        assert_eq!(host.paint(|| scale(3.)), 1.5);
        assert_eq!(host.paint(|| scale(1.)), 1.);
        assert_eq!(scale(3.), 3.);
        assert!(
            host.told(20., 20., false),
            "the last picture is painted again"
        );
        assert_eq!(host.paint(|| scale(3.)), 3.);
        assert!(!host.told(20., 20., false));
        // The next time it knows after one frame, and only if it is slow again.
        host.told(3., 16., true);
        assert_eq!(host.paint(|| scale(3.)), 3.);
        host.told(20., 20., true);
        assert_eq!(host.paint(|| scale(3.)), 1.5);
    }

    #[test]
    fn what_moves_at_half_the_pace_stays_sharp_for_longer() {
        let mut host = Sharpness::default();
        for _ in 0..20 {
            host.told(14., 33., true);
        }
        assert_eq!(host.paint(|| scale(3.)), 3.);
    }
}
