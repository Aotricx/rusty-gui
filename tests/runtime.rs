//! End-to-end reactive runtime tests covering `ReactiveApp`, `RuntimeDriver`, `Task`,
//! `Subscription`, `FakeClock`, and `RuntimeMailbox`.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use rusty_gui::core::WindowId;
use rusty_gui::event::{Event, Key, Modifiers};
use rusty_gui::runtime::{
    AbortHandle, Clock, FakeClock, ReactiveApp, RuntimeConfig, RuntimeDriver, RuntimeEvent,
    RuntimeMailbox, Subscription, SubscriptionId, Task, TestDriver,
};
use rusty_gui::theme::ThemeMode;

// ---------------------------------------------------------------------------
// 1. Counter application with subscriptions, tasks, mapping, and abort handles
// ---------------------------------------------------------------------------

struct CounterApp {
    count: i64,
    ticker_interval_ms: Option<u64>,
    log: Vec<String>,
    pending_abort: Option<AbortHandle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CounterMsg {
    Increment,
    Decrement,
    Add(i64),
    StartAsyncChain(i64),
    AsyncStepOneDone(i64),
    RunBlocking(i64),
    ScheduleDelayed(u64, i64),
    ScheduleAbortable(u64, i64),
    AbortPending,
    TriggerChainedTimers,
    ChainStepOne,
    EnableTicker(u64),
    DisableTicker,
    Tick,
    KeyShortcut(char),
}

impl ReactiveApp for CounterApp {
    type Message = CounterMsg;

    fn new() -> (Self, Task<Self::Message>) {
        let app = Self {
            count: 0,
            ticker_interval_ms: None,
            log: vec!["init".to_string()],
            pending_abort: None,
        };
        // Startup task verifies `new()` tasks are submitted and drained cleanly.
        (app, Task::done(CounterMsg::Add(10)))
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            CounterMsg::Increment => {
                self.count += 1;
                Task::none()
            }
            CounterMsg::Decrement => {
                self.count -= 1;
                Task::none()
            }
            CounterMsg::Add(delta) => {
                self.count += delta;
                self.log.push(format!("add:{delta}"));
                Task::none()
            }
            CounterMsg::StartAsyncChain(seed) => {
                Task::perform(async move { seed * 2 }, CounterMsg::AsyncStepOneDone)
            }
            CounterMsg::AsyncStepOneDone(val) => {
                self.log.push(format!("step1:{val}"));
                Task::perform(async move { val + 5 }, CounterMsg::Add)
            }
            CounterMsg::RunBlocking(seed) => Task::blocking(move || CounterMsg::Add(seed * 3)),
            CounterMsg::ScheduleDelayed(ms, delta) => {
                Task::after(Duration::from_millis(ms), CounterMsg::Add(delta))
            }
            CounterMsg::ScheduleAbortable(ms, delta) => {
                let (task, handle) =
                    Task::after(Duration::from_millis(ms), CounterMsg::Add(delta)).abortable();
                self.pending_abort = Some(handle);
                task
            }
            CounterMsg::AbortPending => {
                if let Some(handle) = self.pending_abort.take() {
                    handle.abort();
                }
                Task::none()
            }
            CounterMsg::TriggerChainedTimers => {
                let (cancelled_task, handle) =
                    Task::after(Duration::from_millis(20), CounterMsg::Add(999)).abortable();
                self.pending_abort = Some(handle);
                Task::batch([
                    Task::after(Duration::from_millis(10), CounterMsg::ChainStepOne),
                    cancelled_task,
                ])
            }
            CounterMsg::ChainStepOne => {
                self.log.push("chain:10ms".to_string());
                if let Some(handle) = self.pending_abort.take() {
                    handle.abort();
                }
                Task::after(Duration::from_millis(5), CounterMsg::Add(42))
            }
            CounterMsg::EnableTicker(ms) => {
                self.ticker_interval_ms = Some(ms);
                Task::none()
            }
            CounterMsg::DisableTicker => {
                self.ticker_interval_ms = None;
                Task::none()
            }
            CounterMsg::Tick => {
                self.count += 1;
                self.log.push("tick".to_string());
                Task::none()
            }
            CounterMsg::KeyShortcut(ch) => {
                if ch == '+' {
                    self.count += 1;
                }
                self.log.push(format!("key:{ch}"));
                Task::none()
            }
        }
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        let mut subs = Vec::new();
        if let Some(ms) = self.ticker_interval_ms {
            subs.push(Subscription::every(
                SubscriptionId(1),
                Duration::from_millis(ms),
                |_| CounterMsg::Tick,
            ));
        }
        subs.push(Subscription::events(SubscriptionId(2), |ev| match ev {
            Event::KeyDown {
                key: Key::Character(c),
                ..
            } => Some(CounterMsg::KeyShortcut(*c)),
            _ => None,
        }));
        Subscription::batch(subs)
    }
}

#[test]
fn counter_app_startup_updates_and_theme() {
    let (mut driver, clock) = TestDriver::<CounterApp>::deterministic();

    assert_eq!(
        driver.theme(WindowId::from_raw(1)).mode,
        ThemeMode::Dark,
        "default ReactiveApp theme is dark"
    );

    // FakeClock monotonic guard: advancing to an earlier instant is a safe no-op.
    let t0 = clock.now();
    clock.advance(Duration::from_millis(10));
    let t1 = clock.now();
    assert!(t1 > t0);
    assert_eq!(clock.advance_to(t0), t1);

    // Drain startup Task::done(Add(10)).
    let processed = driver.drain_until_idle(32);
    assert_eq!(processed, 1);
    assert_eq!(driver.app().count, 10);
    assert_eq!(driver.updates_processed(), 1);

    driver.send(CounterMsg::Increment);
    driver.send(CounterMsg::Increment);
    driver.send(CounterMsg::Decrement);
    assert_eq!(driver.drain_until_idle(32), 3);
    assert_eq!(driver.app().count, 11);
}

#[test]
fn multi_step_async_task_perform_and_task_blocking_complete_end_to_end() {
    let (mut driver, _clock) = RuntimeDriver::<CounterApp>::deterministic();
    driver.drain_until_idle(32);
    assert_eq!(driver.app().count, 10);

    // Trigger 2-step async chain: 7 -> *2 = 14 -> +5 = 19 -> count = 29
    driver.send(CounterMsg::StartAsyncChain(7));
    assert!(
        driver.run_until(Duration::from_secs(2), |app| app.count == 29),
        "multi-step async Task::perform chain should complete"
    );
    assert!(driver.app().log.contains(&"step1:14".to_string()));

    // Trigger blocking task: 4 * 3 = 12 -> count = 41
    driver.send(CounterMsg::RunBlocking(4));
    assert!(
        driver.run_until(Duration::from_secs(2), |app| app.count == 41),
        "Task::blocking should complete and deliver message"
    );
}

#[test]
fn deterministic_task_after_and_abortable_task() {
    let (mut driver, _clock) = RuntimeDriver::<CounterApp>::deterministic();
    driver.drain_until_idle(32);
    assert_eq!(driver.app().count, 10);

    // Schedule two delayed tasks: one normal (100ms, +5) and one abortable (150ms, +100).
    driver.send(CounterMsg::ScheduleDelayed(100, 5));
    driver.send(CounterMsg::ScheduleAbortable(150, 100));
    driver.drain_until_idle(32);

    // Advance 50ms -> neither has fired yet.
    driver.advance_time(Duration::from_millis(50));
    assert_eq!(driver.app().count, 10);

    // Abort the 150ms task before it fires.
    driver.send(CounterMsg::AbortPending);
    driver.drain_until_idle(32);

    // Advance 200ms -> 100ms task fires (+5), aborted 150ms task does NOT fire!
    driver.advance_time(Duration::from_millis(200));
    assert_eq!(driver.app().count, 15);
}

#[test]
fn advance_time_fires_timers_chronologically_so_earlier_updates_cancel_later_timers() {
    let (mut driver, _clock) = RuntimeDriver::<CounterApp>::deterministic();
    driver.drain_until_idle(32);
    assert_eq!(driver.app().count, 10);

    // Schedules: t=10ms -> ChainStepOne (cancels t=20ms +999 and schedules t=15ms +42).
    driver.send(CounterMsg::TriggerChainedTimers);
    driver.drain_until_idle(32);

    driver.advance_time(Duration::from_millis(30));
    assert_eq!(driver.app().count, 52);
    assert!(driver.app().log.contains(&"chain:10ms".to_string()));
}

#[test]
fn abortable_async_task_drops_pending_future_and_suppresses_output() {
    struct DropWatchPending {
        polled_tx: Option<mpsc::Sender<()>>,
        external_waker: Arc<Mutex<Option<Waker>>>,
        dropped: Arc<AtomicBool>,
        signal: Arc<(Mutex<bool>, Condvar)>,
    }

    impl Future for DropWatchPending {
        type Output = i32;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            {
                let mut slot = self
                    .external_waker
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                *slot = Some(cx.waker().clone());
            }
            if let Some(tx) = self.polled_tx.take() {
                let _ = tx.send(());
            }
            Poll::Pending
        }
    }

    impl Drop for DropWatchPending {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
            let (lock, cvar) = &*self.signal;
            let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            *guard = true;
            cvar.notify_all();
        }
    }

    struct AbortTestApp {
        received: Vec<i32>,
    }

    impl ReactiveApp for AbortTestApp {
        type Message = i32;

        fn new() -> (Self, Task<Self::Message>) {
            (
                Self {
                    received: Vec::new(),
                },
                Task::none(),
            )
        }

        fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
            self.received.push(message);
            Task::none()
        }
    }

    let (mut driver, _clock) = RuntimeDriver::<AbortTestApp>::deterministic();
    let dropped = Arc::new(AtomicBool::new(false));
    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let external_waker = Arc::new(Mutex::new(None));
    let (polled_tx, polled_rx) = mpsc::channel();

    let (task, handle) = Task::perform(
        DropWatchPending {
            polled_tx: Some(polled_tx),
            external_waker: Arc::clone(&external_waker),
            dropped: Arc::clone(&dropped),
            signal: Arc::clone(&signal),
        },
        |v| v,
    )
    .abortable();

    driver.submit_task(task);
    assert!(
        polled_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "pending task should poll once before abort"
    );
    assert!(!dropped.load(Ordering::SeqCst));

    handle.abort();

    let (lock, cvar) = &*signal;
    let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let (guard, _) = cvar
        .wait_timeout_while(guard, Duration::from_secs(2), |was_dropped| !*was_dropped)
        .unwrap_or_else(PoisonError::into_inner);
    assert!(*guard && dropped.load(Ordering::SeqCst));

    // Keep `external_waker` alive until after verifying prompt drop.
    drop(external_waker);

    driver.drain_until_idle(16);
    assert!(driver.app().received.is_empty());
}

#[test]
fn task_map_and_batch_transform_all_job_kinds() {
    struct MapApp {
        received: Vec<String>,
    }

    impl ReactiveApp for MapApp {
        type Message = String;

        fn new() -> (Self, Task<Self::Message>) {
            let sub_task: Task<i32> = Task::batch([
                Task::done(1),
                Task::perform(async { 2 }, |v| v),
                Task::blocking(|| 3),
                Task::after(Duration::from_millis(20), 4),
            ]);
            let mapped = sub_task.map(|n| format!("num:{n}"));
            (
                Self {
                    received: Vec::new(),
                },
                mapped,
            )
        }

        fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
            self.received.push(message);
            Task::none()
        }
    }

    let (mut driver, _clock) = RuntimeDriver::<MapApp>::deterministic();

    // Wait for immediate + async + blocking tasks.
    assert!(
        driver.run_until(Duration::from_secs(2), |app| app.received.len() == 3),
        "ready, future, and blocking mapped tasks should deliver"
    );

    // Advance virtual clock to trigger mapped Task::after.
    driver.advance_time(Duration::from_millis(25));
    assert_eq!(driver.app().received.len(), 4);

    let mut sorted = driver.app().received.clone();
    sorted.sort();
    assert_eq!(sorted, vec!["num:1", "num:2", "num:3", "num:4"]);
}

#[test]
fn subscriptions_reconcile_dynamically_with_updates_and_events() {
    let clock = FakeClock::new();
    let mut driver = RuntimeDriver::<CounterApp>::with_fake_clock(clock);
    driver.drain_until_idle(32);
    assert_eq!(driver.app().count, 10);

    // Initially only the events subscription is active.
    assert_eq!(driver.active_subscription_count(), 1);

    // Dispatch a keyboard event -> routed through Subscription::events.
    let emitted = driver.dispatch_event(&Event::KeyDown {
        keypad: false,
        key: Key::Character('+'),
        modifiers: Modifiers::default(),
    });
    assert_eq!(emitted, 1);
    driver.drain_until_idle(32);
    assert_eq!(driver.app().count, 11);

    // Enable 100ms ticker subscription.
    driver.send(CounterMsg::EnableTicker(100));
    driver.drain_until_idle(32);
    assert_eq!(driver.active_subscription_count(), 2);

    // Advance 350ms -> 3 ticks (100ms, 200ms, 300ms).
    driver.advance_time(Duration::from_millis(350));
    assert_eq!(driver.app().count, 14);

    // Change interval to 50ms -> restarts ticker subscription.
    driver.send(CounterMsg::EnableTicker(50));
    driver.drain_until_idle(32);
    assert_eq!(driver.last_reconcile_report().restarted.len(), 1);

    // Advance 120ms -> 2 ticks (50ms, 100ms).
    driver.advance_time(Duration::from_millis(120));
    assert_eq!(driver.app().count, 16);

    // Disable ticker -> removed and no more ticks on future time advance.
    driver.send(CounterMsg::DisableTicker);
    driver.drain_until_idle(32);
    assert_eq!(driver.active_subscription_count(), 1);

    driver.advance_time(Duration::from_secs(1));
    assert_eq!(driver.app().count, 16);
}

#[test]
fn mailbox_coalesces_wakes_and_enforces_bounded_drain_budget() {
    let wake_calls = Arc::new(AtomicUsize::new(0));
    let wake_calls_clone = Arc::clone(&wake_calls);
    let mailbox = RuntimeMailbox::<u32>::with_wake_hook(move || {
        wake_calls_clone.fetch_add(1, Ordering::SeqCst);
    });

    // Multiple wake requests before draining must coalesce into a single Wake event & hook call.
    for _ in 0..20 {
        mailbox.request_wake();
    }
    assert_eq!(wake_calls.load(Ordering::SeqCst), 1);
    assert_eq!(mailbox.len(), 1);

    let drained = mailbox.drain_budget(10);
    assert_eq!(drained.len(), 1);
    assert!(matches!(drained[0], RuntimeEvent::Wake));

    // After draining empty, a new wake fires the hook again.
    mailbox.request_wake();
    assert_eq!(wake_calls.load(Ordering::SeqCst), 2);
    let _ = mailbox.drain_budget(10);

    // Enqueue 10 messages and drain with budget 3.
    for i in 0..10 {
        mailbox.send(i);
    }
    let batch1 = mailbox.drain_budget(3);
    assert_eq!(batch1.len(), 3);
    assert_eq!(mailbox.len(), 7);

    let batch2 = mailbox.drain_budget(4);
    assert_eq!(batch2.len(), 4);
    assert_eq!(mailbox.len(), 3);

    mailbox.request_exit();
    let rest = mailbox.drain_budget(10);
    assert_eq!(rest.len(), 4);
    assert!(matches!(rest.last(), Some(RuntimeEvent::ExitRequested)));
}

#[test]
fn real_time_driver_handles_timers_worker_subscription_and_exit_request() {
    struct WorkerApp {
        values: Vec<u32>,
        keep_worker: bool,
    }

    impl ReactiveApp for WorkerApp {
        type Message = u32;

        fn new() -> (Self, Task<Self::Message>) {
            (
                Self {
                    values: Vec::new(),
                    keep_worker: true,
                },
                Task::after(Duration::from_millis(15), 100),
            )
        }

        fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
            self.values.push(message);
            if self.values.len() >= 2 {
                self.keep_worker = false;
            }
            Task::none()
        }

        fn subscription(&self) -> Subscription<Self::Message> {
            if !self.keep_worker {
                return Subscription::none();
            }
            Subscription::worker(SubscriptionId(55), |sender, cancel| {
                Box::pin(async move {
                    let _ = sender.send(1);
                    cancel.cancelled().await;
                })
            })
        }
    }

    let config = RuntimeConfig {
        drain_budget: 16,
        ..RuntimeConfig::default()
    };
    let mut driver = RuntimeDriver::<WorkerApp>::with_config(config);

    // Worker completion + real-time timer must wake the idle condvar waiter without busy polling.
    assert!(
        driver.run_until(Duration::from_secs(2), |app| app.values.len() == 2),
        "worker subscription and real-time Task::after should wake idle driver"
    );
    assert!(driver.app().values.contains(&1));
    assert!(driver.app().values.contains(&100));
    assert_eq!(driver.active_subscription_count(), 0);

    assert!(!driver.exit_requested());
    driver.request_exit();
    driver.step();
    assert!(driver.exit_requested());
}

#[test]
fn closing_the_mailbox_releases_queued_and_late_worker_results() {
    let mailbox = RuntimeMailbox::new();
    mailbox.set_capacity(1);
    let sender = mailbox.sender();
    let payload = Arc::new(vec![0u8; 1024]);
    sender.send(payload.clone());
    let mut pending = std::pin::pin!(sender.send_when_ready(payload.clone()));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    drop(mailbox);
    assert!(pending.as_mut().poll(&mut cx).is_ready());
    sender.send(payload.clone());
    assert_eq!(Arc::strong_count(&payload), 1);
}
