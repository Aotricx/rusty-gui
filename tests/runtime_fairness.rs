//! Scheduling regression tests with virtual time.
use rusty_gui::runtime::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

#[derive(Default)]
struct Log {
    clock: Option<FakeClock>,
    values: Vec<u32>,
    interval: Option<Duration>,
}
impl ReactiveApp for Log {
    type Message = u32;
    fn new() -> (Self, Task<u32>) {
        (Self::default(), Task::none())
    }
    fn update(&mut self, n: u32) -> Task<u32> {
        self.values.push(n);
        if let Some(clock) = &self.clock {
            clock.advance(Duration::from_millis(4));
        }
        if n == 1 { Task::done(5) } else { Task::none() }
    }
    fn subscription(&self) -> Subscription<u32> {
        match self.interval {
            Some(d) => Subscription::every(SubscriptionId(1), d, |_| 88),
            None => Subscription::none(),
        }
    }
}

#[test]
fn slow_updates_yield_at_the_budget() {
    let (mut driver, clock) = RuntimeDriver::<Log>::deterministic();
    driver.app_mut().clock = Some(clock.clone());
    for n in 1..=4 {
        driver.send(n);
    }
    assert_eq!(driver.step(), 2);
    assert_eq!(clock.elapsed(), Duration::from_millis(8));
    assert_eq!(driver.app().values, [1, 2]);
    assert_eq!(driver.step(), 2);
    assert_eq!(driver.step(), 1);
    assert_eq!(driver.app().values, [1, 2, 3, 4, 5]);
}
#[test]
fn oversized_delays_never_become_immediate() {
    let (mut driver, clock) = RuntimeDriver::<Log>::deterministic();
    assert!(clock.now().checked_add(Duration::MAX).is_none());
    driver.submit_task(Task::after(Duration::MAX, 9));
    assert_eq!(driver.step(), 0);
    driver.app_mut().interval = Some(Duration::MAX);
    driver.send(2);
    driver.step();
    assert_eq!(driver.step(), 0);
}
#[test]
fn overflowing_recurrence_retires_after_its_last_valid_fire() {
    let now = FakeClock::new().now();
    let mut queue = TimerQueue::new();
    queue.schedule_repeating(now, Duration::MAX, |_| true);
    let Some(ReadyTimer::OneShot { callback, fired_at }) = queue.pop_next_ready(now) else {
        panic!("expected final firing");
    };
    callback(fired_at);
    assert!(queue.is_empty());
    assert_eq!(queue.next_deadline(), None);
    let thread = TimerThread::new();
    assert_eq!(
        thread.schedule_after(Duration::MAX, |_| {}),
        TimerId::DISABLED
    );
    assert_eq!(thread.active_count(), 0);
}
#[test]
fn partial_turns_rewake_once_and_zero_budget_still_progresses() {
    let mut d = RuntimeDriver::<Log>::with_fake_clock_and_config(
        FakeClock::new(),
        RuntimeConfig {
            max_drain_duration: Duration::ZERO,
            ..Default::default()
        },
    );
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    d.mailbox().set_wake_hook(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    for n in 2..=4 {
        d.send(n);
    }
    for i in 1..=3 {
        assert!(d.has_pending_work());
        assert_eq!(wakes.load(Ordering::SeqCst), i);
        assert_eq!(d.step(), 1);
    }
    assert!(!d.has_pending_work());
    assert_eq!(wakes.load(Ordering::SeqCst), 3);
}
#[test]
fn invalid_intervals_do_not_arm() {
    for delay in [Duration::ZERO, Duration::MAX] {
        let (mut d, _) = RuntimeDriver::<Log>::deterministic();
        d.app_mut().interval = Some(delay);
        d.send(2);
        d.step();
        assert_eq!(d.active_subscription_count(), 0);
        assert_eq!(d.advance_time(Duration::from_secs(1)), 0);
    }
    let mut q = TimerQueue::new();
    let now = FakeClock::new().now();
    q.schedule_repeating(now, Duration::ZERO, |_| true);
    assert!(q.is_empty());
}
#[test]
fn batch_completion_waits_for_every_output_and_then_for_each_continuation() {
    let (mut d, _) = RuntimeDriver::<Log>::deterministic();
    let ms = Duration::from_millis;
    d.submit_task(
        Task::batch([Task::after(ms(4), 4), Task::after(ms(2), 2)])
            .then(move |n| Task::after(ms(2), n + 10))
            .chain(Task::done(99)),
    );
    assert_eq!(d.advance_time(ms(4)), 1);
    assert_eq!(d.app().values, [12]);
    d.advance_time(ms(2));
    assert_eq!(d.app().values, [12, 14, 99]);
}
#[test]
fn stream_emits_in_order_and_abort_stops_chain() -> Result<(), std::sync::mpsc::RecvTimeoutError> {
    let (mut d, _) = RuntimeDriver::<Log>::deterministic();
    let (tx, rx) = std::sync::mpsc::channel();
    let (task, abort) = Task::stream(move |out| async move {
        out.send(2);
        out.send(3);
        assert!(tx.send(out).is_ok());
        std::future::pending::<()>().await;
    })
    .map(|v| v + 10)
    .chain(Task::done(99))
    .abortable();
    d.submit_task(task);
    let out = rx.recv_timeout(Duration::from_secs(2))?;
    abort.abort();
    assert!(!out.send(4));
    d.step();
    assert_eq!(d.app().values, [12, 13]);
    Ok(())
}

#[test]
fn overflowing_fake_time_never_rewinds_or_poison_subsequent_steps() {
    let clock = FakeClock::new();
    let prior = clock.advance(Duration::from_secs(1));
    assert_eq!(clock.advance(Duration::MAX), prior);
    assert_eq!(clock.set_elapsed(Duration::MAX), prior);
    assert!(clock.advance(Duration::from_secs(1)) > prior);
}
#[test]
fn completed_stream_closes_escaped_endpoint() -> Result<(), std::sync::mpsc::RecvTimeoutError> {
    let (mut d, _) = RuntimeDriver::<Log>::deterministic();
    let (tx, rx) = std::sync::mpsc::channel();
    d.submit_task(
        Task::stream(move |out| async move {
            out.send(2);
            out.send(3);
            assert!(tx.send(out).is_ok());
        })
        .then(|v| Task::done(v + 10))
        .chain(Task::done(99)),
    );
    let out = rx.recv_timeout(Duration::from_secs(2))?;
    assert!(d.run_until(Duration::from_secs(2), |app| app.values.len() == 3));
    assert_eq!(d.app().values, [12, 13, 99]);
    assert!(!out.send(4));
    Ok(())
}

#[test]
fn very_large_representable_interval_fires_once_then_retires() {
    let (mut d, clock) = RuntimeDriver::<Log>::deterministic();
    let mut lo = 0_u64;
    let mut hi = u64::MAX;
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if clock.now().checked_add(Duration::from_secs(mid)).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let delay = Duration::from_secs(lo);
    d.app_mut().interval = Some(delay);
    d.send(2);
    d.step();
    assert_eq!(d.active_subscription_count(), 1);
    assert_eq!(d.advance_time(delay), 1);
    assert_eq!(d.app().values, [2, 88]);
    assert_eq!(d.next_deadline(), None);
    assert!(!d.has_pending_work());
}
