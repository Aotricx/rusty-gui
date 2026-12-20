//! Clock abstractions providing real monotonic time ([`SystemClock`]) and deterministic
//! virtual time ([`FakeClock`]) for repeatable runtime testing.

use crate::runtime::Instant;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Monotonic time source consumed by timers, subscriptions, and the runtime driver.
pub trait Clock: Send + Sync {
    /// Returns the current monotonic timestamp according to this clock.
    fn now(&self) -> Instant;
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn now(&self) -> Instant {
        (**self).now()
    }
}

/// Real wall-clock monotonic time source backed by [`Instant::now`].
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl SystemClock {
    /// Creates a new [`SystemClock`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug)]
struct FakeClockInner {
    origin: Instant,
    now: Mutex<Instant>,
}

/// Deterministic, manually-advanced virtual clock for zero-sleep runtime tests.
///
/// Clones of a [`FakeClock`] share the same underlying virtual timeline.
#[derive(Debug, Clone)]
pub struct FakeClock {
    inner: Arc<FakeClockInner>,
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeClock {
    /// Creates a new [`FakeClock`] anchored at the current monotonic instant with zero elapsed time.
    #[must_use]
    pub fn new() -> Self {
        Self::with_origin(Instant::now())
    }

    /// Creates a new [`FakeClock`] anchored at an explicit origin instant.
    #[must_use]
    pub fn with_origin(origin: Instant) -> Self {
        Self {
            inner: Arc::new(FakeClockInner {
                origin,
                now: Mutex::new(origin),
            }),
        }
    }

    /// Returns the origin instant of this virtual clock.
    #[must_use]
    pub fn origin(&self) -> Instant {
        self.inner.origin
    }

    /// Returns the total virtual duration elapsed since [`Self::origin`].
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.now().saturating_duration_since(self.origin())
    }

    /// Advances the clock, ignoring unrepresentable instants.
    pub fn advance(&self, delta: Duration) -> Instant {
        let mut now = self
            .inner
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(next) = now.checked_add(delta) {
            *now = next;
        }
        *now
    }

    /// Advances to a later target without ever moving backwards.
    pub fn advance_to(&self, target: Instant) -> Instant {
        let mut now = self
            .inner
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *now = target.max(*now);
        *now
    }

    /// Sets the elapsed time when representable and later than the current time.
    pub fn set_elapsed(&self, new_elapsed: Duration) -> Instant {
        match self.origin().checked_add(new_elapsed) {
            Some(at) => self.advance_to(at),
            None => self.now(),
        }
    }
}
impl Clock for FakeClock {
    fn now(&self) -> Instant {
        *self
            .inner
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}
