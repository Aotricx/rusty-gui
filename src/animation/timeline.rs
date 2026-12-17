//! Ordered keyframes with elapsed-time playback.
use super::{Easing, Interpolate, Motion, Pace};

/// Returns the delay for a zero-based item, capped independently of list length.
pub fn stagger_delay(index: usize, step_ms: f32, max_ms: f32) -> f32 {
    (index as f32 * step_ms.max(0.)).min(max_ms.max(0.))
}

/// A destination and its incoming easing curve on a normalized track.
#[derive(Clone, Copy, Debug)]
pub struct Keyframe<T> {
    at: f32,
    value: T,
    easing: Easing,
}

impl<T> Keyframe<T> {
    /// Creates a keyframe, clamping its position to the unit interval.
    pub fn new(at: f32, value: T, easing: Easing) -> Self {
        Self {
            at: Easing::Linear.sample(at),
            value,
            easing,
        }
    }
}

/// A keyframe sequence. Playback starts on the first advance and defaults to
/// one pass. Loops repeat the track without repeating the initial delay.
#[derive(Debug, Clone)]
pub struct AnimationTimeline<T> {
    frames: Vec<Keyframe<T>>,
    pace: Pace,
    delay: f32,
    elapsed: f32,
    looping: bool,
    finished: bool,
    value: T,
}

impl<T: Interpolate> AnimationTimeline<T> {
    /// Starts a track with a guaranteed keyframe at time zero.
    pub fn new(initial: T, pace: Pace) -> Self {
        Self {
            frames: vec![Keyframe::new(0., initial, Easing::Linear)],
            pace,
            delay: 0.,
            elapsed: 0.,
            looping: false,
            finished: false,
            value: initial,
        }
    }

    /// Inserts a destination in time order, replacing any frame at the same time.
    #[must_use]
    pub fn with_keyframe(mut self, frame: Keyframe<T>) -> Self {
        let i = self.frames.partition_point(|f| f.at < frame.at);
        if i == 0 {
            self.value = frame.value;
        }
        if self.frames.get(i).is_some_and(|f| f.at == frame.at) {
            self.frames[i] = frame;
        } else {
            self.frames.insert(i, frame);
        }
        self
    }

    /// Sets a nonnegative initial delay in milliseconds.
    #[must_use]
    pub fn with_delay(mut self, delay_ms: f32) -> Self {
        self.delay = if delay_ms.is_finite() {
            delay_ms.max(0.)
        } else {
            0.
        };
        self.elapsed = -self.delay;
        self
    }

    /// Selects continuous playback or a single pass.
    #[must_use]
    pub fn with_loop(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Samples normalized time without affecting playback, holding the last
    /// value if no further keyframes follow.
    pub fn sample(&self, time: f32) -> T {
        let t = Easing::Linear.sample(time);
        let i = self.frames.partition_point(|f| f.at <= t);
        let from = &self.frames[i - 1];
        let Some(to) = self.frames.get(i) else {
            return from.value;
        };
        let fraction = (t - from.at) / (to.at - from.at);
        from.value.interpolate(to.value, to.easing.sample(fraction))
    }

    /// Current sample, including during the delay.
    pub fn value(&self) -> T {
        self.value
    }

    /// Whether the track needs more ticks.
    pub fn active(&self) -> bool {
        !self.finished && self.frames.len() > 1
    }

    /// Rewinds, including the delay. Reduced motion lands on the final keyframe.
    pub fn restart(&mut self, motion: &Motion) {
        self.elapsed = -self.delay;
        self.finished = false;
        self.advance(0., motion);
    }

    /// Advances in milliseconds. Reduced motion ends even a looping track
    /// until explicitly restarted.
    pub fn advance(&mut self, dt_ms: f32, motion: &Motion) -> bool {
        if !self.active() {
            return false;
        }
        let duration = self.pace.duration(motion);
        self.elapsed += dt_ms.max(0.);
        if !duration.is_finite()
            || duration == 0.
            || !self.elapsed.is_finite()
            || (!self.looping && self.elapsed >= duration)
        {
            self.finished = true;
            self.value = self.sample(1.);
            return false;
        }
        if self.elapsed >= duration {
            self.elapsed %= duration;
        }
        self.value = self.sample(self.elapsed / duration);
        true
    }
}
