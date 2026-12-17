//! Closed-form, non-oscillating scalar spring.
use super::{Motion, Pace};

/// A critically damped (ratio 1) or overdamped (ratio above 1) scalar spring.
///
/// Retargeting preserves velocity, so reversing direction can take a moment.
/// If that momentum would carry the spring through its goal, it stops at
/// first contact. The slow decay rate follows the theme's slow motion token.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    position: f64,
    target: f64,
    velocity: f64,
    ratio: f64,
}

impl Spring {
    /// Creates a resting, critically damped spring.
    pub fn new(value: f32) -> Self {
        let position = if value.is_finite() {
            f64::from(value)
        } else {
            0.
        };
        Self {
            position,
            target: position,
            velocity: 0.,
            ratio: 1.,
        }
    }

    /// Sets the damping ratio, disallowing underdamped motion.
    #[must_use]
    pub fn with_damping_ratio(mut self, ratio: f32) -> Self {
        self.ratio = f64::from(if ratio.is_finite() { ratio.max(1.) } else { 1. });
        self
    }

    /// Current position.
    pub fn value(&self) -> f32 {
        self.position as f32
    }

    /// Current velocity in units per second.
    pub fn velocity(&self) -> f32 {
        self.velocity as f32
    }

    /// Whether more frames are needed.
    pub fn active(&self) -> bool {
        self.position != self.target || self.velocity != 0.
    }

    /// Redirects the spring without resetting momentum. Nonfinite targets are ignored.
    pub fn set_target(&mut self, target: f32, motion: &Motion) {
        if target.is_finite() {
            self.target = f64::from(target);
        }
        self.advance(0., motion);
    }

    fn settle(&mut self) -> bool {
        self.position = self.target;
        self.velocity = 0.;
        false
    }

    /// Advances by elapsed milliseconds, returning whether another tick is needed.
    pub fn advance(&mut self, dt_ms: f32, motion: &Motion) -> bool {
        let duration = f64::from(Pace::Slow.duration(motion));
        let x = self.position - self.target;
        let v = self.velocity;
        if duration == 0. || !duration.is_finite() || x == 0. || dt_ms == f32::INFINITY {
            return self.settle();
        }
        let dt = f64::from(dt_ms.max(0.)) / 1000.;
        if dt == 0. {
            return true;
        }

        // Fix the slower pole at 16 time constants per duration. This lets
        // both solutions settle a unit step inside the same motion budget.
        let slow = 16. * 1000. / duration;
        let decay = (-slow * dt).exp();
        let (offset, velocity) = if self.ratio == 1. {
            // Repeated root: (x + (v + k*x)t) exp(-kt).
            let b = v + slow * x;
            let y = (x + b * dt) * decay;
            (y, b * decay - slow * y)
        } else {
            // Two distinct real roots. Their ratio is (z + sqrt(z²-1))².
            let fast = slow * (self.ratio + (self.ratio * self.ratio - 1.).sqrt()).powi(2);
            let b = -(v + slow * x) / (fast - slow);
            let a_term = (x - b) * decay;
            let b_term = b * (-fast * dt).exp();
            (a_term + b_term, -slow * a_term - fast * b_term)
        };
        if x * offset <= 0. || (offset.abs() <= 1e-4 && velocity.abs() <= 1e-3) {
            return self.settle();
        }
        self.position = self.target + offset;
        self.velocity = velocity;
        true
    }
}
