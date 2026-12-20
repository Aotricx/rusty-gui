//! Calm, bounce-free transition and animation primitives respecting `theme.motion.reduced`.
use crate::{Color, CornerRadii, Rect, Size, theme::Motion};

mod spring;
mod timeline;
pub use spring::Spring;
pub use timeline::{AnimationTimeline, Keyframe, stagger_delay};

/// Monotone unit-interval easing curves.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Fast start with a gentle landing.
    #[default]
    EaseOutCubic,
    /// Symmetric acceleration and deceleration.
    EaseInOutCubic,
}
impl Easing {
    /// Samples a normalized time, clamping both endpoints.
    #[must_use]
    pub fn sample(self, t: f32) -> f32 {
        let t = if t.is_nan() { 0. } else { t.clamp(0., 1.) };
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => Motion::ease_enter(t),
            Self::EaseInOutCubic if t < 0.5 => 4. * t * t * t,
            Self::EaseInOutCubic => 1. - 4. * (1. - t).powi(3),
        }
    }
}
/// Semantic duration selected from the current theme.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Short feedback.
    Fast,
    /// Standard state changes.
    #[default]
    Normal,
    /// Larger fills.
    Slow,
}
impl Pace {
    /// Duration in milliseconds. Reduced motion always yields zero.
    #[must_use]
    pub fn duration(self, m: &Motion) -> f32 {
        if m.reduced {
            return 0.;
        }
        match self {
            Self::Fast => m.fast_ms,
            Self::Normal => m.normal_ms,
            Self::Slow => m.slow_ms,
        }
        .clamp(0., 240.)
    }
}
/// Interpolation between two endpoints with a normalized fraction.
pub trait Interpolate: Copy + PartialEq {
    /// Blends toward the target.
    fn interpolate(self, target: Self, t: f32) -> Self;
}
impl Interpolate for f32 {
    fn interpolate(self, target: Self, t: f32) -> Self {
        self * (1. - t) + target * t
    }
}
impl Interpolate for crate::geometry::Point {
    fn interpolate(self, target: Self, t: f32) -> Self {
        Self::new(
            self.x.interpolate(target.x, t),
            self.y.interpolate(target.y, t),
        )
    }
}
impl Interpolate for Color {
    fn interpolate(self, target: Self, t: f32) -> Self {
        self.mix(target, t)
    }
}
impl Interpolate for Size {
    fn interpolate(self, target: Self, t: f32) -> Self {
        Self::new(
            self.width.interpolate(target.width, t),
            self.height.interpolate(target.height, t),
        )
    }
}
impl Interpolate for Rect {
    fn interpolate(self, target: Self, t: f32) -> Self {
        Self::new(
            self.x.interpolate(target.x, t),
            self.y.interpolate(target.y, t),
            self.width.interpolate(target.width, t),
            self.height.interpolate(target.height, t),
        )
    }
}
impl Interpolate for CornerRadii {
    fn interpolate(self, target: Self, t: f32) -> Self {
        Self {
            top_left: self.top_left.interpolate(target.top_left, t),
            top_right: self.top_right.interpolate(target.top_right, t),
            bottom_left: self.bottom_left.interpolate(target.bottom_left, t),
            bottom_right: self.bottom_right.interpolate(target.bottom_right, t),
        }
    }
}
/// Retargetable, elapsed-time animation. Retargeting starts at the current sample.
#[derive(Clone, Copy, Debug)]
pub struct Animated<T> {
    start: T,
    value: T,
    target: T,
    elapsed: f32,
    pace: Pace,
    easing: Easing,
}
/// Scalar transition without physics or overshoot.
pub type SpringlessTransition = Animated<f32>;
impl<T: Interpolate> Animated<T> {
    /// Creates a settled value.
    pub fn new(value: T, pace: Pace, easing: Easing) -> Self {
        Self {
            start: value,
            value,
            target: value,
            elapsed: 0.,
            pace,
            easing,
        }
    }
    /// Current sample.
    pub fn value(&self) -> T {
        self.value
    }
    /// Whether another sample is needed.
    pub fn active(&self) -> bool {
        self.value != self.target
    }
    /// Immediately replaces both the sample and destination.
    pub fn snap_to(&mut self, value: T) {
        *self = Self::new(value, self.pace, self.easing);
    }
    /// Changes duration, keeping the current sample and destination.
    pub fn set_pace(&mut self, pace: Pace) {
        if self.pace != pace {
            self.start = self.value;
            self.elapsed = 0.;
            self.pace = pace;
        }
    }
    /// Changes destination without restarting repeated identical requests.
    pub fn set_target(&mut self, target: T, motion: &Motion) {
        if self.target != target {
            self.start = self.value;
            self.elapsed = 0.;
            self.target = target;
        }
        // Retargeting starts at the last displayed sample. Avoid evaluating the
        // easing curve twice per frame, especially for unchanged targets.
        if self.active() && self.pace.duration(motion) <= 0. {
            self.snap_to(target);
        }
    }
    /// Advances by elapsed milliseconds. Returns whether another tick is needed.
    pub fn advance(&mut self, dt: f32, motion: &Motion) -> bool {
        if !self.active() {
            return false;
        }
        self.elapsed += dt.max(0.);
        let duration = self.pace.duration(motion);
        self.value = if self.elapsed >= duration {
            self.target
        } else {
            self.start
                .interpolate(self.target, self.easing.sample(self.elapsed / duration))
        };
        self.active()
    }
}
