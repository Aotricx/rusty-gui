//! Deterministic and real-time runtime driver ([`RuntimeDriver`] / [`TestDriver`]) orchestrating
//! `new` -> `update` -> subscription reconciliation -> task submission -> bounded mailbox draining.

use crate::runtime::Instant;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::core::WindowId;
use crate::event::Event;
use crate::runtime::application::{ReactiveApp, RuntimeConfig};
use crate::runtime::clock::{Clock, FakeClock, SystemClock};
use crate::runtime::deterministic::TestScheduler;
use crate::runtime::executor::Executor;
use crate::runtime::mailbox::{MailboxSender, RuntimeEvent, RuntimeMailbox};
use crate::runtime::subscription::{KeyHandling, ReconcileReport, SubscriptionManager};
use crate::runtime::task::{Scheduler, Task};
use crate::runtime::timer::{TimerBackend, TimerQueue, TimerThread};
use crate::runtime::worker::BlockingPool;
use crate::theme::Theme;

/// Maximum deterministic timer steps processed during a single [`RuntimeDriver::advance_time`] call
/// to guard against pathological timer loops.
const MAX_VIRTUAL_TIMER_STEPS: usize = 10_000;

/// Drives a [`ReactiveApp`] through its full reactive lifecycle (`new`, `update`, subscription
/// reconciliation, task execution, and bounded mailbox draining).
///
/// Use [`RuntimeDriver::new`] for real-time execution with [`SystemClock`] and [`TimerThread`], or
/// [`RuntimeDriver::deterministic`] / [`RuntimeDriver::with_fake_clock`] for zero-sleep
/// virtual-time testing.
pub struct RuntimeDriver<A: ReactiveApp> {
    app: A,
    // Field drop order matters: cancel subscriptions first, then shut down timers/executors/pools.
    subscriptions: SubscriptionManager<A::Message>,
    timers: TimerBackend,
    scheduler: Arc<Scheduler>,
    mailbox: RuntimeMailbox<A::Message>,
    clock: Arc<dyn Clock>,
    fake_clock: Option<FakeClock>,
    test_scheduler: Option<TestScheduler>,
    drain_budget: usize,
    max_drain_duration: Duration,
    exit_requested: bool,
    last_reconcile: ReconcileReport,
    updates_processed: u64,
    #[cfg(target_arch = "wasm32")]
    next_source: u8,
}

/// Alias highlighting deterministic virtual-time testing usage of [`RuntimeDriver`].
pub type TestDriver<A> = RuntimeDriver<A>;

impl<A: ReactiveApp> fmt::Debug for RuntimeDriver<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuntimeDriver")
            .field("active_subscriptions", &self.subscriptions.active_count())
            .field("queued_events", &self.mailbox.len())
            .field("updates_processed", &self.updates_processed)
            .field("exit_requested", &self.exit_requested)
            .finish()
    }
}

impl<A: ReactiveApp> Default for RuntimeDriver<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: ReactiveApp> RuntimeDriver<A> {
    /// Creates a real-time [`RuntimeDriver`] using [`SystemClock`], [`TimerThread`], and default
    /// [`RuntimeConfig`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(RuntimeConfig::default())
    }

    /// Creates a real-time [`RuntimeDriver`] with explicit [`RuntimeConfig`].
    #[must_use]
    pub fn with_config(config: RuntimeConfig) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let timers = TimerBackend::Threaded(Arc::new(TimerThread::new()));
        Self::build(clock, None, timers, config, None)
    }

    /// Creates a deterministic [`RuntimeDriver`] paired with a fresh [`FakeClock`].
    #[must_use]
    pub fn deterministic() -> (Self, FakeClock) {
        let clock = FakeClock::new();
        let driver = Self::with_fake_clock(clock.clone());
        (driver, clock)
    }

    /// Creates a deterministic [`RuntimeDriver`] driven by an existing [`FakeClock`].
    #[must_use]
    pub fn with_fake_clock(clock: FakeClock) -> Self {
        Self::with_fake_clock_and_config(clock, RuntimeConfig::default())
    }

    /// Creates a deterministic [`RuntimeDriver`] with both an explicit [`FakeClock`] and
    /// [`RuntimeConfig`].
    #[must_use]
    pub fn with_fake_clock_and_config(clock: FakeClock, config: RuntimeConfig) -> Self {
        let clock_dyn: Arc<dyn Clock> = Arc::new(clock.clone());
        let timers = TimerBackend::Deterministic(Arc::new(Mutex::new(TimerQueue::new())));
        Self::build(clock_dyn, Some(clock), timers, config, None)
    }

    /// Creates a fully deterministic driver: tasks, blocking jobs, and timers all run on the
    /// calling thread under a seeded [`TestScheduler`], so the same seed replays the same
    /// interleaving. Returns the scheduler for tracing and virtual-time control.
    #[must_use]
    pub fn deterministic_seeded(seed: u64) -> (Self, TestScheduler) {
        Self::deterministic_seeded_with_config(seed, RuntimeConfig::default())
    }

    /// Like [`Self::deterministic_seeded`] with an explicit [`RuntimeConfig`].
    #[must_use]
    pub fn deterministic_seeded_with_config(
        seed: u64,
        config: RuntimeConfig,
    ) -> (Self, TestScheduler) {
        let scheduler = TestScheduler::new(seed);
        let clock = scheduler.clock();
        let clock_dyn: Arc<dyn Clock> = Arc::new(clock.clone());
        let driver = Self::build(
            clock_dyn,
            Some(clock),
            scheduler.timers(),
            config,
            Some(scheduler.clone()),
        );
        (driver, scheduler)
    }

    fn build(
        clock: Arc<dyn Clock>,
        fake_clock: Option<FakeClock>,
        timers: TimerBackend,
        config: RuntimeConfig,
        test_scheduler: Option<TestScheduler>,
    ) -> Self {
        let mailbox = RuntimeMailbox::new();
        let (executor, blocking_pool) = match &test_scheduler {
            Some(t) => (t.executor(), t.pool()),
            None => (
                Arc::new(Executor::with_workers(config.executor_workers.max(1))),
                Arc::new(BlockingPool::new(config.blocking_workers.max(1))),
            ),
        };
        let mut subscriptions = SubscriptionManager::new_with_backend(
            Arc::clone(&executor),
            Arc::clone(&clock),
            timers.clone(),
            mailbox.sender(),
        );

        let (app, startup_task) = A::new();
        let last_reconcile = subscriptions.reconcile(app.subscription());

        let mut driver = Self {
            app,
            subscriptions,
            scheduler: Arc::new(Scheduler {
                executor,
                blocking_pool,
                timers: timers.clone(),
                clock: clock.clone(),
            }),
            timers,
            mailbox,
            clock,
            fake_clock,
            test_scheduler,
            drain_budget: config.drain_budget.max(1),
            max_drain_duration: config.max_drain_duration,
            exit_requested: false,
            last_reconcile,
            updates_processed: 0,
            #[cfg(target_arch = "wasm32")]
            next_source: 0,
        };
        #[cfg(target_arch = "wasm32")]
        if driver.fake_clock.is_none() {
            driver
                .mailbox
                .set_wake_hook(driver.scheduler.executor.browser_waker());
        }
        driver.submit_task(startup_task);
        driver
    }

    /// Returns a shared reference to the application state.
    #[must_use]
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Returns a mutable reference to the application state.
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// Queries the application's [`Theme`] for `window`.
    #[must_use]
    pub fn theme(&self, window: WindowId) -> Theme {
        self.app.theme(window)
    }

    /// Returns a reference to the driver's [`RuntimeMailbox`].
    #[must_use]
    pub fn mailbox(&self) -> &RuntimeMailbox<A::Message> {
        &self.mailbox
    }

    /// Returns a cloneable [`MailboxSender`] for external producers.
    #[must_use]
    pub fn sender(&self) -> MailboxSender<A::Message> {
        self.mailbox.sender()
    }

    /// Returns a reference to the active [`Clock`].
    #[must_use]
    pub fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }

    /// Returns a shared handle to the runtime [`Clock`] for components that must stay on the
    /// same (possibly virtual) timeline, such as the key sequence dispatcher.
    #[must_use]
    pub fn shared_clock(&self) -> Arc<dyn Clock> {
        Arc::clone(&self.clock)
    }

    /// Returns the current instant according to the runtime clock.
    #[must_use]
    pub fn now(&self) -> Instant {
        self.clock.now()
    }

    /// Returns `true` if [`RuntimeEvent::ExitRequested`] has been processed.
    #[must_use]
    pub fn exit_requested(&self) -> bool {
        self.exit_requested
    }

    /// Returns the total number of [`ReactiveApp::update`] calls processed so far.
    #[must_use]
    pub fn updates_processed(&self) -> u64 {
        self.updates_processed
    }

    /// Returns the [`ReconcileReport`] produced by the most recent subscription reconciliation.
    #[must_use]
    pub fn last_reconcile_report(&self) -> &ReconcileReport {
        &self.last_reconcile
    }

    /// Returns the number of currently active subscriptions.
    #[must_use]
    pub fn active_subscription_count(&self) -> usize {
        self.subscriptions.active_count()
    }

    /// Enqueues an application message into the mailbox.
    pub fn send(&self, message: A::Message) {
        self.mailbox.send(message);
    }

    /// Routes a platform-neutral UI [`Event`] through active event subscriptions into the mailbox.
    ///
    /// Returns the number of messages emitted.
    pub fn dispatch_event(&mut self, event: &Event) -> usize {
        self.subscriptions.dispatch_event(event)
    }

    /// Like [`Self::dispatch_event`], reporting whether a key binding consumed the event.
    pub fn dispatch_event_with(&mut self, event: &Event, handling: KeyHandling) -> usize {
        self.subscriptions.dispatch_event_with(event, handling)
    }

    /// Enqueues [`RuntimeEvent::ExitRequested`] into the mailbox.
    pub fn request_exit(&self) {
        self.mailbox.request_exit();
    }

    /// Submits an owned [`Task`] into the runtime's mailbox, executor, blocking pool, or timer
    /// backend.
    pub fn submit_task(&mut self, task: Task<A::Message>) {
        if !task.is_empty() {
            task.submit(&self.scheduler, self.sender());
            #[cfg(target_arch = "wasm32")]
            if self.fake_clock.is_none() {
                self.scheduler.executor.wake_browser();
            }
        }
    }

    /// Polls any due deterministic timers, drains up to `drain_budget` events from the mailbox,
    /// invokes [`ReactiveApp::update`] for each message, reconciles subscriptions, and submits
    /// follow-up tasks.
    ///
    /// Returns the number of application messages processed during this step.
    pub fn step(&mut self) -> usize {
        #[cfg(target_arch = "wasm32")]
        let start = self.now();
        #[cfg(target_arch = "wasm32")]
        self.poll_browser(start);
        self.poll_due_deterministic_timers();
        if let Some(t) = &self.test_scheduler {
            let _ = t.run_until_parked();
        }

        #[cfg(not(target_arch = "wasm32"))]
        let start = self.now();
        let count = self.mailbox.begin_turn().min(self.drain_budget);
        let mut processed = 0usize;
        for index in 0..count {
            if index > 0 && self.now().saturating_duration_since(start) >= self.max_drain_duration {
                break;
            }
            let Some(event) = self.mailbox.try_pop() else {
                break;
            };
            match event {
                RuntimeEvent::Message(msg) => {
                    let follow_up = self.app.update(msg);
                    self.updates_processed += 1;
                    processed += 1;
                    self.last_reconcile = self.subscriptions.reconcile(self.app.subscription());
                    self.submit_task(follow_up);
                }
                RuntimeEvent::Wake => {}
                RuntimeEvent::ExitRequested => {
                    self.exit_requested = true;
                }
            }
        }

        self.mailbox.end_turn();
        #[cfg(target_arch = "wasm32")]
        if self.fake_clock.is_none() {
            self.scheduler.executor.set_sleeping(true);
            if self.has_pending_work() {
                self.scheduler.executor.wake_browser();
            } else if let Some(deadline) = self.next_deadline() {
                let delay = deadline.saturating_duration_since(self.now());
                crate::platform::portable::wake_after(delay.as_secs_f64() * 1000.);
            }
        }
        processed
    }

    /// Whether another turn can make progress without waiting for external input.
    #[must_use]
    pub fn has_pending_work(&self) -> bool {
        !self.mailbox.is_empty() || self.has_due_timer() || self.has_ready_units()
    }

    // One cooperative turn. Rotate between sources even for a one-unit budget.
    // A pending future is only re-polled after its waker has queued it again.
    #[cfg(target_arch = "wasm32")]
    fn poll_browser(&mut self, start: Instant) {
        if self.test_scheduler.is_some() {
            return;
        }
        self.scheduler.executor.set_sleeping(false);
        let mut empty = 0;
        let mut completed = 0;
        while completed < self.drain_budget && empty < 3 {
            let now = self.now();
            if completed > 0 && now.duration_since(start) >= self.max_drain_duration {
                break;
            }
            let ran = match self.next_source {
                0 => matches!(&self.timers, TimerBackend::Threaded(t) if t.poll_once(now)),
                1 => self.scheduler.executor.poll_once(),
                _ => self.scheduler.blocking_pool.run_pending(0).is_some(),
            };
            self.next_source = (self.next_source + 1) % 3;
            if ran {
                completed += 1;
                empty = 0;
            } else {
                empty += 1;
            }
        }
    }

    fn has_ready_units(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        if self.test_scheduler.is_none() {
            return self.scheduler.executor.has_queued_tasks()
                || self.scheduler.blocking_pool.pending_count() > 0;
        }
        self.test_scheduler
            .as_ref()
            .is_some_and(|t| t.ready_count() > 0)
    }

    /// Repeatedly calls [`Self::step`] until the mailbox is empty (and no deterministic timer is due
    /// at the current instant) or `max_steps` iterations have been executed.
    ///
    /// Returns the total number of application messages processed.
    pub fn drain_until_idle(&mut self, max_steps: usize) -> usize {
        let mut total = 0usize;
        for _ in 0..max_steps {
            let had_due_timer = self.has_due_timer();
            if self.mailbox.is_empty() && !had_due_timer && !self.has_ready_units() {
                break;
            }
            let count = self.step();
            total += count;
            if count == 0
                && self.mailbox.is_empty()
                && !self.has_due_timer()
                && !self.has_ready_units()
            {
                break;
            }
        }
        total
    }

    /// Advances the deterministic [`FakeClock`] by `delta`, firing timers strictly in chronological
    /// order so updates triggered by earlier timers can cancel or schedule later timers accurately.
    ///
    /// No-op when running with [`SystemClock`]. Returns the total number of messages processed.
    pub fn advance_time(&mut self, delta: Duration) -> usize {
        let Some(fake_clock) = self.fake_clock.clone() else {
            return 0;
        };

        let start = fake_clock.now();
        let Some(target) = start.checked_add(delta) else {
            return 0;
        };
        let mut total = 0usize;

        for _ in 0..MAX_VIRTUAL_TIMER_STEPS {
            total += self.drain_until_idle(self.drain_budget.max(64));

            let next_deadline = self.timers.next_deterministic_deadline();
            match next_deadline {
                Some(deadline) if deadline <= target => {
                    fake_clock.advance_to(deadline);
                    let _ = self.timers.poll_deterministic(deadline, 1);
                    total += self.drain_until_idle(self.drain_budget.max(64));
                }
                _ => break,
            }
        }

        fake_clock.advance_to(target);
        total += self.drain_until_idle(self.drain_budget.max(64));
        total
    }

    /// Parks on the mailbox condition variable until an event arrives or `timeout` expires, then
    /// executes one [`Self::step`].
    pub fn wait_and_step(&mut self, timeout: Duration) -> usize {
        let _ = self.mailbox.wait_for_event(timeout);
        self.step()
    }

    /// Drives the runtime using condition-variable waits until `predicate(self.app())` returns
    /// `true` or `timeout` elapses.
    ///
    /// Returns `true` if `predicate` became satisfied within `timeout`.
    /// On wasm32, checks immediately after draining ready work and never waits.
    pub fn run_until(&mut self, timeout: Duration, mut predicate: impl FnMut(&A) -> bool) -> bool {
        let _ = self.drain_until_idle(self.drain_budget.max(64));
        if predicate(&self.app) {
            return true;
        }
        // Returning to JavaScript is the only way to receive browser events.
        if cfg!(target_arch = "wasm32") {
            return false;
        }

        let Some(deadline) = Instant::now().checked_add(timeout) else {
            return false;
        };

        loop {
            let now = Instant::now();
            if now >= deadline {
                let _ = self.drain_until_idle(self.drain_budget.max(64));
                return predicate(&self.app);
            }

            let remaining = deadline.saturating_duration_since(now);
            let _ = self.mailbox.wait_for_event(remaining);
            let _ = self.drain_until_idle(self.drain_budget.max(64));
            if predicate(&self.app) {
                return true;
            }
        }
    }

    fn poll_due_deterministic_timers(&self) {
        if self.fake_clock.is_some() {
            let _ = self
                .timers
                .poll_deterministic(self.clock.now(), MAX_VIRTUAL_TIMER_STEPS);
        }
    }

    /// Earliest browser or virtual deadline. Native timer threads wake the mailbox directly.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.timers.next_deterministic_deadline()
    }

    fn has_due_timer(&self) -> bool {
        match self.timers.next_deterministic_deadline() {
            Some(deadline) => deadline <= self.clock.now(),
            None => false,
        }
    }
}

// Shut down on the owner thread even when a continuation temporarily holds the scheduler.
impl<A: ReactiveApp> Drop for RuntimeDriver<A> {
    fn drop(&mut self) {
        self.subscriptions.clear();
        if let TimerBackend::Threaded(timers) = &self.timers {
            timers.shutdown();
        }
        self.scheduler.executor.shutdown();
        self.scheduler.blocking_pool.shutdown();
    }
}
