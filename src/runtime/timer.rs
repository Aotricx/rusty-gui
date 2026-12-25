//! Deadline-ordered timer queue and background [`TimerThread`] built on [`BinaryHeap`] and
//! [`Condvar`].

use crate::runtime::Instant;
use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// A recurrence must be representable and advance even on coarse clocks.
pub(super) fn recurring_deadline(now: Instant, interval: Duration) -> Option<Instant> {
    if interval.is_zero() {
        return None;
    }
    now.checked_add(interval.max(Duration::from_micros(1)))
        .filter(|at| *at > now)
}

/// Unique identifier for a scheduled timer entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u64);

impl TimerId {
    /// No timer was armed because the timer stopped, the delay overflowed or the interval was zero.
    pub const DISABLED: Self = Self(0);
}

/// Heap entry ordered by earliest [`Instant`] first (min-heap via reversed [`Ord`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimerEntry {
    deadline: Instant,
    id: TimerId,
    generation: u64,
}

impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        other
            .deadline
            .cmp(&self.deadline)
            .then_with(|| other.generation.cmp(&self.generation))
            .then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

enum TimerCallback {
    OneShot(Box<dyn FnOnce(Instant) + Send + 'static>),
    Repeating {
        interval: Duration,
        callback: Box<dyn FnMut(Instant) -> bool + Send + 'static>,
    },
}

struct TimerPayload {
    generation: u64,
    callback: TimerCallback,
}

/// Ready timer fire action extracted from [`TimerQueue`] to be executed outside any lock.
pub enum ReadyTimer {
    /// One-shot callback to run once with the firing instant.
    OneShot {
        /// Instant at which the timer became due.
        fired_at: Instant,
        /// Callback to execute.
        callback: Box<dyn FnOnce(Instant) + Send + 'static>,
    },
    /// Repeating timer entry that should be invoked and optionally re-stored if it returns `true`.
    Repeating {
        /// Timer identifier.
        id: TimerId,
        /// Generation number to prevent stale re-insertion after cancellation.
        generation: u64,
        /// Instant at which this tick occurred.
        fired_at: Instant,
        /// Repeating interval.
        interval: Duration,
        /// Next scheduled deadline.
        next_deadline: Instant,
        /// Callback returning `true` to continue repeating or `false` to stop.
        callback: Box<dyn FnMut(Instant) -> bool + Send + 'static>,
    },
}

impl ReadyTimer {
    /// Collapses the ticks a repeating timer missed, such as over a stall or a sleep, into the
    /// one now firing. Real-time loops call this; virtual time replays every tick.
    fn skip_missed(&mut self, now: Instant) {
        if let Self::Repeating {
            next_deadline,
            interval,
            ..
        } = self
        {
            if *next_deadline <= now {
                *next_deadline = recurring_deadline(now, *interval).unwrap_or(*next_deadline);
            }
        }
    }
}

/// Deadline-ordered timer heap keeping payloads indexed by [`TimerId`] separately from heap order.
///
/// Used directly in deterministic [`crate::runtime::FakeClock`] mode and wrapped by [`TimerThread`]
/// for real-time execution.
pub struct TimerQueue {
    heap: BinaryHeap<TimerEntry>,
    payloads: HashMap<TimerId, TimerPayload>,
    next_id: u64,
    next_generation: u64,
}

impl Default for TimerQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TimerQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimerQueue")
            .field("active_timers", &self.payloads.len())
            .field("heap_entries", &self.heap.len())
            .finish()
    }
}

impl TimerQueue {
    /// Creates an empty [`TimerQueue`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            payloads: HashMap::new(),
            next_id: 1,
            next_generation: 1,
        }
    }

    /// Schedules a one-shot callback at `deadline` and returns its [`TimerId`].
    pub fn schedule_at(
        &mut self,
        deadline: Instant,
        callback: impl FnOnce(Instant) + Send + 'static,
    ) -> TimerId {
        let id = self.alloc_id();
        let generation = self.alloc_generation();
        self.payloads.insert(
            id,
            TimerPayload {
                generation,
                callback: TimerCallback::OneShot(Box::new(callback)),
            },
        );
        self.heap.push(TimerEntry {
            deadline,
            id,
            generation,
        });
        id
    }

    /// Schedules a repeating callback starting at `first_deadline`, repeating every `interval`.
    ///
    /// A zero interval returns [`TimerId::DISABLED`]. Positive intervals have a 1µs floor.
    /// Returning `false` from `callback` cancels future repetitions automatically.
    pub fn schedule_repeating(
        &mut self,
        first_deadline: Instant,
        interval: Duration,
        callback: impl FnMut(Instant) -> bool + Send + 'static,
    ) -> TimerId {
        if interval.is_zero() {
            return TimerId::DISABLED;
        }
        let safe_interval = interval.max(Duration::from_micros(1));
        let id = self.alloc_id();
        let generation = self.alloc_generation();
        self.payloads.insert(
            id,
            TimerPayload {
                generation,
                callback: TimerCallback::Repeating {
                    interval: safe_interval,
                    callback: Box::new(callback),
                },
            },
        );
        self.heap.push(TimerEntry {
            deadline: first_deadline,
            id,
            generation,
        });
        id
    }

    /// Cancels an active timer by [`TimerId`]. Returns `true` if the timer was active.
    pub fn cancel(&mut self, id: TimerId) -> bool {
        self.payloads.remove(&id).is_some()
    }

    /// Returns the earliest deadline of any live timer, discarding stale cancelled heap tops.
    pub fn next_deadline(&mut self) -> Option<Instant> {
        self.prune_cancelled_tops();
        self.heap.peek().map(|entry| entry.deadline)
    }

    /// Returns the number of live (uncancelled) timers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.payloads.len()
    }

    /// Returns `true` if no live timers are scheduled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.payloads.is_empty()
    }

    /// Pops the single earliest ready timer whose deadline is `<= now`.
    ///
    /// Callers must invoke the extracted [`ReadyTimer`] outside the queue lock and call
    /// [`Self::finish_repeating`] afterwards for repeating timers.
    pub fn pop_next_ready(&mut self, now: Instant) -> Option<ReadyTimer> {
        loop {
            let entry = match self.heap.peek().copied() {
                Some(entry) if entry.deadline <= now => entry,
                _ => return None,
            };
            let _ = self.heap.pop();

            let matches = match self.payloads.get(&entry.id) {
                Some(payload) => payload.generation == entry.generation,
                None => false,
            };
            if !matches {
                continue;
            }

            let payload = match self.payloads.remove(&entry.id) {
                Some(p) => p,
                None => continue,
            };

            match payload.callback {
                TimerCallback::OneShot(callback) => {
                    return Some(ReadyTimer::OneShot {
                        fired_at: entry.deadline,
                        callback,
                    });
                }
                TimerCallback::Repeating {
                    interval,
                    mut callback,
                } => {
                    let Some(next_deadline) = recurring_deadline(entry.deadline, interval) else {
                        // The current firing is valid, but must never be requeued.
                        return Some(ReadyTimer::OneShot {
                            fired_at: entry.deadline,
                            callback: Box::new(move |at| {
                                callback(at);
                            }),
                        });
                    };
                    return Some(ReadyTimer::Repeating {
                        id: entry.id,
                        generation: entry.generation,
                        fired_at: entry.deadline,
                        interval,
                        next_deadline,
                        callback,
                    });
                }
            }
        }
    }

    /// Re-inserts a repeating timer after its callback returned `true`, provided it was not
    /// cancelled concurrently while running.
    pub fn finish_repeating(
        &mut self,
        id: TimerId,
        generation: u64,
        interval: Duration,
        next_deadline: Instant,
        callback: Box<dyn FnMut(Instant) -> bool + Send + 'static>,
    ) {
        self.payloads.insert(
            id,
            TimerPayload {
                generation,
                callback: TimerCallback::Repeating { interval, callback },
            },
        );
        self.heap.push(TimerEntry {
            deadline: next_deadline,
            id,
            generation,
        });
    }

    /// Clears all scheduled timers.
    pub fn clear(&mut self) {
        self.heap.clear();
        self.payloads.clear();
    }

    fn prune_cancelled_tops(&mut self) {
        while let Some(top) = self.heap.peek().copied() {
            let live = match self.payloads.get(&top.id) {
                Some(payload) => payload.generation == top.generation,
                None => false,
            };
            if live {
                break;
            }
            let _ = self.heap.pop();
        }
    }

    fn alloc_id(&mut self) -> TimerId {
        let id = TimerId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn alloc_generation(&mut self) -> u64 {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        generation
    }
}

struct TimerThreadState {
    queue: TimerQueue,
    /// Repeating timer IDs currently executing outside the lock.
    in_flight_repeating: HashSet<TimerId>,
    /// Repeating timer IDs cancelled while mid-callback.
    cancelled_in_flight: HashSet<TimerId>,
}

struct TimerThreadInner {
    state: Mutex<TimerThreadState>,
    wakeup: Condvar,
    stopping: AtomicBool,
}

/// Real-time background timer thread backed by a deadline-ordered [`BinaryHeap`] and [`Condvar`].
///
/// Parks with zero CPU when idle, wakes immediately whenever a newly scheduled deadline precedes
/// the current earliest deadline, supports cancellation, and joins cleanly on [`Drop`].
pub struct TimerThread {
    inner: Arc<TimerThreadInner>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl Default for TimerThread {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TimerThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let active = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue
            .len();
        f.debug_struct("TimerThread")
            .field("active_timers", &active)
            .finish()
    }
}

impl TimerThread {
    /// Spawns a new [`TimerThread`]. On WebAssembly, call `poll_once` on the event loop.
    #[must_use]
    pub fn new() -> Self {
        let inner = Arc::new(TimerThreadInner {
            state: Mutex::new(TimerThreadState {
                queue: TimerQueue::new(),
                in_flight_repeating: HashSet::new(),
                cancelled_in_flight: HashSet::new(),
            }),
            wakeup: Condvar::new(),
            stopping: AtomicBool::new(false),
        });

        if cfg!(target_arch = "wasm32") {
            return Self {
                inner,
                handle: Mutex::new(None),
            };
        }
        let shared = Arc::clone(&inner);
        let builder = thread::Builder::new().name("rusty-gui-timer".to_string());
        let handle = match builder.spawn(move || timer_loop(&shared)) {
            Ok(h) => h,
            Err(_) => {
                let shared_fallback = Arc::clone(&inner);
                thread::spawn(move || timer_loop(&shared_fallback))
            }
        };

        Self {
            inner,
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Schedules a one-shot callback after `delay`, returning [`TimerId::DISABLED`] on overflow.
    pub fn schedule_after(
        &self,
        delay: Duration,
        callback: impl FnOnce(Instant) + Send + 'static,
    ) -> TimerId {
        let now = Instant::now();
        let Some(deadline) = now.checked_add(delay) else {
            return TimerId::DISABLED;
        };
        self.schedule_at(deadline, callback)
    }

    /// Schedules a one-shot callback to fire at or after `deadline`.
    pub fn schedule_at(
        &self,
        deadline: Instant,
        callback: impl FnOnce(Instant) + Send + 'static,
    ) -> TimerId {
        let (id, should_wake) = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.inner.stopping.load(Ordering::Acquire) {
                return TimerId::DISABLED;
            }
            let prev_earliest = state.queue.next_deadline();
            let id = state.queue.schedule_at(deadline, callback);
            let earlier = match prev_earliest {
                None => true,
                Some(prev) => deadline < prev,
            };
            (id, earlier)
        };
        if should_wake {
            self.inner.wakeup.notify_one();
        }
        id
    }

    /// Schedules a repeating callback starting at `first_deadline` every `interval`.
    pub fn schedule_repeating(
        &self,
        first_deadline: Instant,
        interval: Duration,
        callback: impl FnMut(Instant) -> bool + Send + 'static,
    ) -> TimerId {
        let (id, should_wake) = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.inner.stopping.load(Ordering::Acquire) {
                return TimerId::DISABLED;
            }
            let prev_earliest = state.queue.next_deadline();
            let id = state
                .queue
                .schedule_repeating(first_deadline, interval, callback);
            let earlier = match prev_earliest {
                None => true,
                Some(prev) => first_deadline < prev,
            };
            (id, earlier)
        };
        if should_wake {
            self.inner.wakeup.notify_one();
        }
        id
    }

    /// Cancels a scheduled timer. Returns `true` if it was pending in the queue.
    pub fn cancel(&self, id: TimerId) -> bool {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let removed = state.queue.cancel(id);
        if !removed && state.in_flight_repeating.contains(&id) {
            state.cancelled_in_flight.insert(id);
        }
        removed
    }

    /// Returns the number of currently active pending timers.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue
            .len()
    }

    /// Stops the timer thread and joins it cleanly without waiting for pending future deadlines.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.queue.clear();
            state.in_flight_repeating.clear();
            state.cancelled_in_flight.clear();
        }
        self.inner.wakeup.notify_all();

        let handle = self
            .handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

impl Drop for TimerThread {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn timer_loop(inner: &TimerThreadInner) {
    loop {
        let ready = {
            let mut state = inner.state.lock().unwrap_or_else(PoisonError::into_inner);

            loop {
                if inner.stopping.load(Ordering::Acquire) {
                    return;
                }

                let now = Instant::now();
                if let Some(mut timer) = state.queue.pop_next_ready(now) {
                    timer.skip_missed(now);
                    if let ReadyTimer::Repeating { id, .. } = &timer {
                        state.in_flight_repeating.insert(*id);
                    }
                    break timer;
                }

                match state.queue.next_deadline() {
                    None => {
                        state = inner
                            .wakeup
                            .wait(state)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                    Some(deadline) => {
                        let wait_duration = deadline.saturating_duration_since(now);
                        if wait_duration.is_zero() {
                            continue;
                        }
                        let (next_state, _) = inner
                            .wakeup
                            .wait_timeout(state, wait_duration)
                            .unwrap_or_else(PoisonError::into_inner);
                        state = next_state;
                    }
                }
            }
        };

        invoke(inner, ready);
    }
}

#[cfg(target_arch = "wasm32")]
impl TimerThread {
    /// Earliest active browser deadline.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .queue
            .next_deadline()
    }

    /// Run at most one due timer on the event loop without blocking.
    /// Missed periodic ticks collapse to one when a background tab resumes.
    pub fn poll_once(&self, now: Instant) -> bool {
        let ready = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(mut ready) = state.queue.pop_next_ready(now) else {
                return false;
            };
            ready.skip_missed(now);
            if let ReadyTimer::Repeating { id, .. } = &ready {
                state.in_flight_repeating.insert(*id);
            }
            ready
        };
        invoke(&self.inner, ready);
        true
    }
}

fn invoke(inner: &TimerThreadInner, ready: ReadyTimer) {
    // Invoke timer callback completely outside the queue lock.
    match ready {
        ReadyTimer::OneShot { fired_at, callback } => {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                callback(fired_at);
            }));
        }
        ReadyTimer::Repeating {
            id,
            generation,
            fired_at,
            interval,
            next_deadline,
            mut callback,
        } => {
            let keep_going: bool =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(fired_at)))
                    .unwrap_or_default();

            if keep_going && !inner.stopping.load(Ordering::Acquire) {
                let mut state = inner.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.in_flight_repeating.remove(&id);
                let was_cancelled = state.cancelled_in_flight.remove(&id);
                if !was_cancelled && !inner.stopping.load(Ordering::Acquire) {
                    state
                        .queue
                        .finish_repeating(id, generation, interval, next_deadline, callback);
                }
            } else {
                let mut state = inner.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.in_flight_repeating.remove(&id);
                state.cancelled_in_flight.remove(&id);
            }
        }
    }
}

/// Internal abstraction allowing [`crate::runtime::SubscriptionManager`] and
/// [`crate::runtime::RuntimeDriver`] to share timer logic across real-time and deterministic modes.
#[derive(Clone)]
pub(crate) enum TimerBackend {
    Threaded(Arc<TimerThread>),
    Deterministic(Arc<Mutex<TimerQueue>>),
}

impl TimerBackend {
    pub(crate) fn schedule_at(
        &self,
        deadline: Instant,
        callback: impl FnOnce(Instant) + Send + 'static,
    ) -> TimerId {
        match self {
            Self::Threaded(thread) => thread.schedule_at(deadline, callback),
            Self::Deterministic(queue) => queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .schedule_at(deadline, callback),
        }
    }

    pub(crate) fn schedule_repeating(
        &self,
        first_deadline: Instant,
        interval: Duration,
        callback: impl FnMut(Instant) -> bool + Send + 'static,
    ) -> TimerId {
        match self {
            Self::Threaded(thread) => thread.schedule_repeating(first_deadline, interval, callback),
            Self::Deterministic(queue) => queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .schedule_repeating(first_deadline, interval, callback),
        }
    }

    pub(crate) fn cancel(&self, id: TimerId) -> bool {
        match self {
            Self::Threaded(thread) => thread.cancel(id),
            Self::Deterministic(queue) => queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .cancel(id),
        }
    }

    pub(crate) fn next_deterministic_deadline(&self) -> Option<Instant> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::Threaded(thread) => thread.next_deadline(),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Threaded(_) => None,
            Self::Deterministic(queue) => queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next_deadline(),
        }
    }

    /// Fires all deterministic timers whose deadline is `<= now` in chronological order.
    ///
    /// Returns the number of timer fires executed (capped by `max_fires`).
    pub(crate) fn poll_deterministic(&self, now: Instant, max_fires: usize) -> usize {
        let queue = match self {
            Self::Threaded(_) => return 0,
            Self::Deterministic(q) => q,
        };

        let mut fired = 0usize;
        while fired < max_fires {
            let ready = {
                let mut guard = queue.lock().unwrap_or_else(PoisonError::into_inner);
                guard.pop_next_ready(now)
            };
            let Some(timer) = ready else {
                break;
            };
            fired += 1;

            match timer {
                ReadyTimer::OneShot { fired_at, callback } => {
                    callback(fired_at);
                }
                ReadyTimer::Repeating {
                    id,
                    generation,
                    fired_at,
                    interval,
                    next_deadline,
                    mut callback,
                } => {
                    if callback(fired_at) {
                        let mut guard = queue.lock().unwrap_or_else(PoisonError::into_inner);
                        guard.finish_repeating(id, generation, interval, next_deadline, callback);
                    }
                }
            }
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_real_time_interval_fires_once_on_resume() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut queue = TimerQueue::new();
        queue.schedule_repeating(start + second, second, |_| true);
        let later = start + Duration::from_secs(3600);
        let mut fired = 0;
        while let Some(mut ready) = queue.pop_next_ready(later) {
            ready.skip_missed(later);
            fired += 1;
            assert!(fired < 3, "missed ticks were replayed");
            if let ReadyTimer::Repeating {
                id,
                generation,
                interval,
                next_deadline,
                callback,
                ..
            } = ready
            {
                queue.finish_repeating(id, generation, interval, next_deadline, callback);
            }
        }
        assert_eq!(fired, 1);
        assert_eq!(queue.next_deadline(), Some(later + second));
    }
}
