//! Deterministic single-threaded test scheduler.
//!
//! [`TestScheduler`] runs async tasks and blocking jobs on the calling thread. A seeded
//! pseudo-random generator picks which ready unit runs next, so one seed always reproduces the
//! same interleaving while different seeds explore different orders. Virtual time only moves when
//! the test advances it or when everything is parked and the scheduler jumps to the next timer.
//! When nothing can ever run again but work is still outstanding, the scheduler reports a
//! [`SchedulerError::Deadlock`] instead of hanging.
//!
//! Use [`for_each_seed`] to run a test body across [`seeds`]; set `SEED=<n>` to replay one failing
//! seed or `ITERATIONS=<k>` to widen the search.

use crate::runtime::Instant;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use crate::runtime::clock::{Clock, FakeClock};
use crate::runtime::executor::{Executor, TaskHandle};
use crate::runtime::timer::{TimerBackend, TimerId, TimerQueue};
use crate::runtime::worker::BlockingPool;

/// Upper bound on timer callbacks fired by one virtual-time jump.
const MAX_TIMER_FIRES: usize = 10_000;
/// Default cap on scheduling steps per run call, guarding against livelock.
const DEFAULT_STEP_LIMIT: usize = 1_000_000;
/// Fixed seeds used when neither `SEED` nor `ITERATIONS` is set.
const DEFAULT_SEEDS: [u64; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// Small seeded generator (SplitMix64 seeding, xorshift64* stream). Not cryptographic.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Self(z.max(1))
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        // The high bits of xorshift* are the strongest.
        ((self.next() >> 11) % n.max(1) as u64) as usize
    }
}

/// What one recorded scheduling step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TraceKind {
    /// An async task was polled. The value is its spawn-order id.
    Task(u64),
    /// A blocking job ran to completion. The value is its submission-order id.
    Blocking(u64),
    /// Virtual time jumped to this many nanoseconds after the clock origin and due timers fired.
    Advance(u128),
}

/// One entry of the schedule trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TraceEvent {
    /// Zero-based position in the trace.
    pub step: usize,
    /// What ran.
    pub kind: TraceKind,
}

/// Why a run call stopped without finishing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedulerError {
    /// Nothing is runnable and no timer is armed, yet work remains parked forever.
    Deadlock {
        /// Number of tasks that can never be woken again.
        live_tasks: usize,
    },
    /// The step budget ran out, which usually means a task loops or yields forever.
    StepLimit {
        /// The exhausted budget.
        limit: usize,
    },
    /// The virtual-time budget ran out while timers were still pending.
    TimeLimit {
        /// The exhausted budget.
        limit: Duration,
    },
}

impl fmt::Display for SchedulerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Deadlock { live_tasks } => write!(
                f,
                "deadlock: {live_tasks} task(s) are parked forever with no ready work or timers"
            ),
            Self::StepLimit { limit } => {
                write!(f, "livelock: exceeded the {limit} step budget")
            }
            Self::TimeLimit { limit } => {
                write!(f, "exceeded the {limit:?} virtual time budget")
            }
        }
    }
}

impl std::error::Error for SchedulerError {}

/// Summary returned when a run reaches quiescence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiescence {
    /// Scheduling steps executed during the call.
    pub steps: usize,
    /// Virtual time that elapsed during the call.
    pub virtual_elapsed: Duration,
    /// Tasks still parked (never completed) when the run stopped.
    pub live_tasks: usize,
}

struct State {
    seed: u64,
    rng: Rng,
    trace: Vec<TraceEvent>,
    step_limit: usize,
    fifo: bool,
}

struct Shared {
    executor: Arc<Executor>,
    pool: Arc<BlockingPool>,
    clock: FakeClock,
    timers: TimerBackend,
    queue: Arc<Mutex<TimerQueue>>,
    state: Mutex<State>,
}

/// Deterministic scheduler for tests. Cloning shares the same scheduler.
///
/// See the [module docs](self) for the model.
#[derive(Clone)]
pub struct TestScheduler {
    shared: Arc<Shared>,
}

impl fmt::Debug for TestScheduler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TestScheduler")
            .field("seed", &self.seed())
            .field("ready", &self.ready_count())
            .field("live_tasks", &self.live_tasks())
            .field("pending_timers", &self.pending_timers())
            .finish()
    }
}

impl TestScheduler {
    /// Creates a scheduler whose interleavings are fully determined by `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self::with_clock(seed, FakeClock::new())
    }

    /// Creates a scheduler on an existing [`FakeClock`] timeline.
    #[must_use]
    pub fn with_clock(seed: u64, clock: FakeClock) -> Self {
        let queue = Arc::new(Mutex::new(TimerQueue::new()));
        Self {
            shared: Arc::new(Shared {
                executor: Arc::new(Executor::manual()),
                pool: Arc::new(BlockingPool::manual()),
                clock,
                timers: TimerBackend::Deterministic(Arc::clone(&queue)),
                queue,
                state: Mutex::new(State {
                    seed,
                    rng: Rng::new(seed),
                    trace: Vec::new(),
                    step_limit: DEFAULT_STEP_LIMIT,
                    fifo: false,
                }),
            }),
        }
    }

    /// Like [`Self::new`], but always runs the oldest ready unit first, imitating a plain
    /// single-threaded FIFO executor. Useful as a baseline that hides interleaving bugs.
    #[must_use]
    pub fn fifo() -> Self {
        let scheduler = Self::new(0);
        scheduler.state().fifo = true;
        scheduler
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn executor(&self) -> Arc<Executor> {
        Arc::clone(&self.shared.executor)
    }
    pub(crate) fn pool(&self) -> Arc<BlockingPool> {
        Arc::clone(&self.shared.pool)
    }
    pub(crate) fn timers(&self) -> TimerBackend {
        self.shared.timers.clone()
    }

    /// The seed this scheduler was created with.
    #[must_use]
    pub fn seed(&self) -> u64 {
        self.state().seed
    }

    /// Changes the livelock guard applied to every run call.
    pub fn set_step_limit(&self, limit: usize) {
        self.state().step_limit = limit.max(1);
    }

    /// The virtual clock driving every timer.
    #[must_use]
    pub fn clock(&self) -> FakeClock {
        self.shared.clock.clone()
    }

    /// Current virtual instant.
    #[must_use]
    pub fn now(&self) -> Instant {
        self.shared.clock.now()
    }

    /// Spawns an async task. It first runs when the test steps the scheduler.
    pub fn spawn<F: Future<Output = ()> + Send + 'static>(&self, future: F) -> TaskHandle {
        self.shared.executor.spawn(future)
    }

    /// Queues a blocking closure. It runs inline, at a seeded position among ready work.
    pub fn spawn_blocking(&self, work: impl FnOnce() + Send + 'static) {
        self.shared.pool.spawn(work);
    }

    /// Future that completes once `duration` of virtual time has passed.
    #[must_use]
    pub fn sleep(&self, duration: Duration) -> Sleep {
        Sleep::new(
            self.shared.timers.clone(),
            self.shared.clock.clone(),
            duration,
        )
    }

    /// Future that lets every other ready unit run once before it completes.
    #[must_use]
    pub fn yield_now(&self) -> YieldNow {
        YieldNow(false)
    }

    /// Number of units (tasks plus blocking jobs) that could run right now.
    #[must_use]
    pub fn ready_count(&self) -> usize {
        self.shared.executor.ready_len() + self.shared.pool.pending_count()
    }

    /// Number of spawned tasks that have not completed or been cancelled.
    #[must_use]
    pub fn live_tasks(&self) -> usize {
        self.shared.executor.live_tasks()
    }

    /// Number of armed timers.
    #[must_use]
    pub fn pending_timers(&self) -> usize {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Deadline of the earliest armed timer.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.shared.timers.next_deterministic_deadline()
    }

    /// The recorded schedule so far.
    #[must_use]
    pub fn trace(&self) -> Vec<TraceEvent> {
        self.state().trace.clone()
    }

    /// Compact fingerprint of the schedule, for comparing interleavings.
    #[must_use]
    pub fn trace_hash(&self) -> u64 {
        let mut hash = 0xCBF2_9CE4_8422_2325u64;
        for event in &self.state().trace {
            let (tag, value) = match event.kind {
                TraceKind::Task(id) => (1u64, id),
                TraceKind::Blocking(id) => (2, id),
                TraceKind::Advance(ns) => (3, ns as u64),
            };
            for word in [tag, value] {
                hash = (hash ^ word).wrapping_mul(0x0100_0000_01B3);
            }
        }
        hash
    }

    /// Human-readable schedule such as `t0 t1 t0 b0 @5ms`.
    #[must_use]
    pub fn trace_string(&self) -> String {
        self.state()
            .trace
            .iter()
            .map(|e| match e.kind {
                TraceKind::Task(id) => format!("t{id}"),
                TraceKind::Blocking(id) => format!("b{id}"),
                TraceKind::Advance(ns) => format!("@{}ms", ns / 1_000_000),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Runs exactly one ready unit chosen by the seed. Returns `false` when nothing is ready.
    pub fn step(&self) -> bool {
        let tasks = self.shared.executor.ready_len();
        let blocking = self.shared.pool.pending_count();
        let total = tasks + blocking;
        if total == 0 {
            return false;
        }
        let pick = {
            let mut state = self.state();
            if state.fifo {
                0
            } else {
                state.rng.below(total)
            }
        };
        let kind = if pick < tasks {
            self.shared.executor.run_ready(pick).map(TraceKind::Task)
        } else {
            self.shared
                .pool
                .run_pending(pick - tasks)
                .map(TraceKind::Blocking)
        };
        let Some(kind) = kind else {
            return false;
        };
        self.record(kind);
        true
    }

    fn record(&self, kind: TraceKind) {
        let mut state = self.state();
        let step = state.trace.len();
        state.trace.push(TraceEvent { step, kind });
    }

    /// Runs ready work until none is left, without moving virtual time.
    ///
    /// Returns the number of steps taken.
    ///
    /// # Errors
    /// [`SchedulerError::StepLimit`] when the work never settles.
    pub fn run_until_parked(&self) -> Result<usize, SchedulerError> {
        let limit = self.state().step_limit;
        let mut steps = 0;
        while self.step() {
            steps += 1;
            if steps >= limit {
                return Err(SchedulerError::StepLimit { limit });
            }
        }
        Ok(steps)
    }

    fn fire_due(&self) {
        let _ = self
            .shared
            .timers
            .poll_deterministic(self.shared.clock.now(), MAX_TIMER_FIRES);
    }

    /// Moves virtual time forward by `delta`, firing timers in chronological order and running
    /// every unit they unblock before the next timer fires.
    ///
    /// # Errors
    /// [`SchedulerError::StepLimit`] when work never settles.
    pub fn advance(&self, delta: Duration) -> Result<usize, SchedulerError> {
        let mut steps = self.run_until_parked()?;
        let Some(target) = self.now().checked_add(delta) else {
            return Ok(steps);
        };
        while let Some(deadline) = self.next_deadline() {
            if deadline > target {
                break;
            }
            steps += self.jump_to(deadline)?;
        }
        self.shared.clock.advance_to(target);
        self.fire_due();
        steps += self.run_until_parked()?;
        Ok(steps)
    }

    fn jump_to(&self, deadline: Instant) -> Result<usize, SchedulerError> {
        self.shared.clock.advance_to(deadline);
        self.record(TraceKind::Advance(
            self.shared
                .clock
                .elapsed()
                .as_nanos()
                .min(u128::from(u64::MAX)),
        ));
        self.fire_due();
        self.run_until_parked()
    }

    /// Runs until nothing is ready and no timer is armed, jumping virtual time to each next timer
    /// (at most `max_virtual` in total). Never errors on parked tasks; inspect
    /// [`Quiescence::live_tasks`].
    ///
    /// # Errors
    /// [`SchedulerError::StepLimit`] or [`SchedulerError::TimeLimit`].
    pub fn run_to_quiescence(&self, max_virtual: Duration) -> Result<Quiescence, SchedulerError> {
        let start = self.now();
        let mut steps = self.run_until_parked()?;
        while let Some(deadline) = self.next_deadline() {
            if deadline.saturating_duration_since(start) > max_virtual {
                return Err(SchedulerError::TimeLimit { limit: max_virtual });
            }
            steps += self.jump_to(deadline.max(self.now()))?;
        }
        Ok(Quiescence {
            steps,
            virtual_elapsed: self.now().saturating_duration_since(start),
            live_tasks: self.live_tasks(),
        })
    }

    /// Like [`Self::run_to_quiescence`] with a generous time budget, but treats any task still
    /// parked at the end as a deadlock.
    ///
    /// # Errors
    /// [`SchedulerError::Deadlock`] plus the errors of [`Self::run_to_quiescence`].
    pub fn run_to_completion(&self) -> Result<Quiescence, SchedulerError> {
        let q = self.run_to_quiescence(Duration::from_secs(60 * 60 * 24 * 365))?;
        if q.live_tasks > 0 {
            return Err(SchedulerError::Deadlock {
                live_tasks: q.live_tasks,
            });
        }
        Ok(q)
    }

    /// Spawns `future`, runs the scheduler until it resolves, and returns its output.
    ///
    /// # Errors
    /// [`SchedulerError::Deadlock`] when the future can never make progress.
    pub fn block_on<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, SchedulerError> {
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        self.spawn(async move {
            let value = future.await;
            *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        });
        loop {
            self.run_until_parked()?;
            if let Some(value) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() {
                return Ok(value);
            }
            match self.next_deadline() {
                Some(deadline) => {
                    self.jump_to(deadline.max(self.now()))?;
                }
                None => {
                    return Err(SchedulerError::Deadlock {
                        live_tasks: self.live_tasks(),
                    });
                }
            }
        }
    }
}

struct SleepState {
    fired: bool,
    waker: Option<Waker>,
}

/// Future from [`TestScheduler::sleep`] that resolves in virtual time.
pub struct Sleep {
    timers: TimerBackend,
    clock: FakeClock,
    deadline: Option<Instant>,
    shared: Arc<Mutex<SleepState>>,
    timer: Option<TimerId>,
}

impl Sleep {
    pub(crate) fn new(timers: TimerBackend, clock: FakeClock, duration: Duration) -> Self {
        let deadline = clock.now().checked_add(duration);
        Self {
            timers,
            clock,
            deadline,
            shared: Arc::new(Mutex::new(SleepState {
                fired: false,
                waker: None,
            })),
            timer: None,
        }
    }
}

impl fmt::Debug for Sleep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sleep")
            .field("armed", &self.timer.is_some())
            .finish()
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(deadline) = self.deadline else {
            // An unrepresentable deadline never arrives.
            return Poll::Pending;
        };
        let shared = Arc::clone(&self.shared);
        {
            let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
            if state.fired || self.clock.now() >= deadline {
                return Poll::Ready(());
            }
            state.waker = Some(cx.waker().clone());
        }
        if self.timer.is_none() {
            let signal = Arc::clone(&shared);
            let id = self.timers.schedule_at(deadline, move |_| {
                let waker = {
                    let mut state = signal.lock().unwrap_or_else(PoisonError::into_inner);
                    state.fired = true;
                    state.waker.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
            self.timer = Some(id);
        }
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(id) = self.timer.take() {
            self.timers.cancel(id);
        }
    }
}

/// Future from [`TestScheduler::yield_now`]: pending once, then ready.
#[derive(Debug)]
pub struct YieldNow(bool);

impl Future for YieldNow {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

/// Seeds a test should run: `SEED` alone replays one seed, `ITERATIONS` alone gives `0..k`, both
/// give `SEED..SEED+k`, and neither gives a small fixed list.
#[must_use]
pub fn seeds() -> Vec<u64> {
    let env = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    match (env("SEED"), env("ITERATIONS")) {
        (Some(seed), None) => vec![seed],
        (None, Some(count)) => (0..count.min(1_000_000)).collect(),
        (Some(seed), Some(count)) => (0..count.clamp(1, 1_000_000))
            .map(|i| seed.wrapping_add(i))
            .collect(),
        (None, None) => DEFAULT_SEEDS.to_vec(),
    }
}

/// Runs `body` once per seed from [`seeds`].
///
/// # Panics
/// Re-panics when `body` panics, naming the failing seed and the `SEED=<n>` replay command.
pub fn for_each_seed(body: impl Fn(u64)) {
    for seed in seeds() {
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(seed)))
        {
            let reason = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic");
            panic!("test failed on seed {seed}: {reason}\nreplay with SEED={seed}");
        }
    }
}

/// Runs `body` with a fresh [`TestScheduler`] per seed from [`seeds`]. See [`for_each_seed`].
pub fn with_scheduler(body: impl Fn(&TestScheduler)) {
    for_each_seed(|seed| body(&TestScheduler::new(seed)));
}

/// Returns every seed in `candidates` for which `body` panics, without propagating the panic.
///
/// Handy for demonstrating that a race exists: failing seeds are the interleavings that expose it.
#[must_use]
pub fn failing_seeds(candidates: impl IntoIterator<Item = u64>, body: impl Fn(u64)) -> Vec<u64> {
    candidates
        .into_iter()
        .filter(|&seed| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(seed))).is_err()
        })
        .collect()
}
