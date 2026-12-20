//! Browser clock. The timestamp is relative to the document's time origin.
use std::{
    ops::{Add, Sub},
    time::Duration,
};

/// Monotonic browser timestamp from the portable platform's high-resolution clock.
/// On native targets [`crate::runtime::Instant`] is [`std::time::Instant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(Duration);

impl Instant {
    /// Current time on the browser timeline.
    #[must_use]
    pub fn now() -> Self {
        Self(
            Duration::try_from_secs_f64(crate::platform::portable::now_ms() / 1000.)
                .unwrap_or_default(),
        )
    }

    /// Adds a duration, returning none on overflow.
    #[must_use]
    pub fn checked_add(&self, delta: Duration) -> Option<Self> {
        self.0.checked_add(delta).map(Self)
    }

    /// Elapsed time since an earlier instant, clamped to zero.
    #[must_use]
    pub fn saturating_duration_since(&self, earlier: Self) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    /// Elapsed time since an earlier instant, clamped to zero.
    #[must_use]
    pub fn duration_since(&self, earlier: Self) -> Duration {
        self.saturating_duration_since(earlier)
    }

    /// Elapsed browser time since this timestamp.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        Self::now().duration_since(*self)
    }
}

impl Add<Duration> for Instant {
    type Output = Self;
    fn add(self, rhs: Duration) -> Self {
        Self(self.0 + rhs)
    }
}
impl Sub for Instant {
    type Output = Duration;
    fn sub(self, rhs: Self) -> Duration {
        self.duration_since(rhs)
    }
}
