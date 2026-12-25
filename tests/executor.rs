//! Executor, blocking worker pool, and deadline-ordered timer thread tests.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, PoisonError, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use rusty_gui::runtime::{AbortHandle, BlockingPool, Executor, TimerThread};

/// A future that stays pending until externally signaled from another thread.
struct ExternalSignalFuture {
    state: Arc<Mutex<SignalState>>,
    poll_count: Arc<AtomicUsize>,
    dropped: Arc<AtomicBool>,
}

struct SignalState {
    ready: bool,
    waker: Option<Waker>,
}

impl Future for ExternalSignalFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.poll_count.fetch_add(1, Ordering::SeqCst);
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.ready {
            Poll::Ready(())
        } else {
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

impl Drop for ExternalSignalFuture {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

/// A future that wakes itself *during* `poll` before returning `Poll::Pending`,
/// repeating `remaining` times before returning `Poll::Ready`.
struct SelfWakingFuture {
    remaining: usize,
    poll_count: Arc<AtomicUsize>,
    done_tx: Option<mpsc::Sender<usize>>,
}

impl Future for SelfWakingFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let count = self.poll_count.fetch_add(1, Ordering::SeqCst) + 1;
        if self.remaining == 0 {
            if let Some(tx) = self.done_tx.take() {
                let _ = tx.send(count);
            }
            return Poll::Ready(());
        }
        self.remaining -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

/// A future that verifies it is never polled concurrently across worker threads.
struct NoConcurrentPollFuture {
    in_poll: Arc<AtomicBool>,
    overlap_detected: Arc<AtomicBool>,
    remaining: usize,
    done_tx: Option<mpsc::Sender<()>>,
}

impl Future for NoConcurrentPollFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.in_poll.swap(true, Ordering::SeqCst) {
            self.overlap_detected.store(true, Ordering::SeqCst);
        }

        // Trigger wakes from another thread while still inside `poll`.
        let waker = cx.waker().clone();
        if self.remaining > 0 {
            self.remaining -= 1;
            let handle = thread::spawn(move || {
                waker.wake();
            });
            thread::yield_now();
            let _ = handle.join();
            self.in_poll.store(false, Ordering::SeqCst);
            return Poll::Pending;
        }

        self.in_poll.store(false, Ordering::SeqCst);
        if let Some(tx) = self.done_tx.take() {
            let _ = tx.send(());
        }
        Poll::Ready(())
    }
}

/// A future that parks with an externally retained `Waker` (like a real I/O or channel waiter),
/// holds a Drop probe, and never completes on its own.
struct NeverReadyFuture {
    polled_tx: Option<mpsc::Sender<()>>,
    external_waker: Arc<Mutex<Option<Waker>>>,
    dropped: Arc<AtomicBool>,
    drop_signal: Arc<(Mutex<bool>, Condvar)>,
}

impl Future for NeverReadyFuture {
    type Output = ();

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

impl Drop for NeverReadyFuture {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        let (lock, cvar) = &*self.drop_signal;
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = true;
        cvar.notify_all();
    }
}

fn recv_within<T>(rx: &mpsc::Receiver<T>, timeout: Duration, label: &str) -> T {
    match rx.recv_timeout(timeout) {
        Ok(value) => value,
        Err(err) => panic!("{label}: failed to receive within {timeout:?}: {err}"),
    }
}

#[test]
fn future_waking_from_another_thread_completes() {
    let executor = Executor::with_workers(2);
    let state = Arc::new(Mutex::new(SignalState {
        ready: false,
        waker: None,
    }));
    let poll_count = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel();

    let fut = ExternalSignalFuture {
        state: Arc::clone(&state),
        poll_count: Arc::clone(&poll_count),
        dropped: Arc::clone(&dropped),
    };

    let handle = executor.spawn(async move {
        fut.await;
        let _ = done_tx.send(());
    });

    // Wait until the first poll has registered the waker.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let has_waker = {
            let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
            guard.waker.is_some()
        };
        if has_waker {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for initial poll"
        );
        thread::sleep(Duration::from_millis(2));
    }

    // Wake from an external thread.
    let state_clone = Arc::clone(&state);
    let t = thread::spawn(move || {
        let waker = {
            let mut guard = state_clone.lock().unwrap_or_else(PoisonError::into_inner);
            guard.ready = true;
            guard.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    });
    assert!(t.join().is_ok(), "waker thread should finish cleanly");

    recv_within(&done_rx, Duration::from_secs(2), "external wake completion");
    assert_eq!(poll_count.load(Ordering::SeqCst), 2);
    assert!(dropped.load(Ordering::SeqCst));

    // Wait briefly for runnable status to transition to COMPLETE.
    let complete_deadline = Instant::now() + Duration::from_secs(1);
    while !handle.is_complete() && Instant::now() < complete_deadline {
        thread::yield_now();
    }
    assert!(handle.is_complete());
}

#[test]
fn future_waking_during_poll_is_never_lost() {
    let executor = Executor::with_workers(2);
    let poll_count = Arc::new(AtomicUsize::new(0));
    let (done_tx, done_rx) = mpsc::channel();

    executor.spawn(SelfWakingFuture {
        remaining: 8,
        poll_count: Arc::clone(&poll_count),
        done_tx: Some(done_tx),
    });

    let final_polls = recv_within(
        &done_rx,
        Duration::from_secs(2),
        "self-waking future completion",
    );
    assert_eq!(final_polls, 9);
    assert_eq!(poll_count.load(Ordering::SeqCst), 9);
}

#[test]
fn future_is_never_polled_concurrently() {
    let executor = Executor::with_workers(4);
    let in_poll = Arc::new(AtomicBool::new(false));
    let overlap = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel();

    executor.spawn(NoConcurrentPollFuture {
        in_poll,
        overlap_detected: Arc::clone(&overlap),
        remaining: 12,
        done_tx: Some(done_tx),
    });

    recv_within(
        &done_rx,
        Duration::from_secs(3),
        "no-concurrent-poll future",
    );
    assert!(
        !overlap.load(Ordering::SeqCst),
        "future was polled concurrently!"
    );
}

#[test]
fn completed_future_is_never_repolled_even_if_waker_fired_again() {
    struct CaptureWakerAndComplete {
        waker_tx: Option<mpsc::Sender<Waker>>,
        polls: Arc<AtomicUsize>,
    }

    impl Future for CaptureWakerAndComplete {
        type Output = ();

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            self.polls.fetch_add(1, Ordering::SeqCst);
            if let Some(tx) = self.waker_tx.take() {
                let _ = tx.send(cx.waker().clone());
            }
            Poll::Ready(())
        }
    }

    let executor = Executor::with_workers(2);
    let polls = Arc::new(AtomicUsize::new(0));
    let (waker_tx, waker_rx) = mpsc::channel();

    executor.spawn(CaptureWakerAndComplete {
        waker_tx: Some(waker_tx),
        polls: Arc::clone(&polls),
    });

    let captured_waker = recv_within(&waker_rx, Duration::from_secs(2), "captured waker");

    // Fire the cloned waker repeatedly after completion.
    for _ in 0..10 {
        captured_waker.wake_by_ref();
    }
    captured_waker.wake();

    // Give workers a brief moment to process anything erroneously queued.
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        polls.load(Ordering::SeqCst),
        1,
        "completed future must never be repolled"
    );
}

#[test]
fn cancellation_drops_pending_future_promptly() {
    let executor = Executor::with_workers(2);
    let dropped = Arc::new(AtomicBool::new(false));
    let drop_signal = Arc::new((Mutex::new(false), Condvar::new()));
    let external_waker = Arc::new(Mutex::new(None));
    let (polled_tx, polled_rx) = mpsc::channel();
    let abort = AbortHandle::new();

    let handle = executor.spawn_abortable(
        NeverReadyFuture {
            polled_tx: Some(polled_tx),
            external_waker: Arc::clone(&external_waker),
            dropped: Arc::clone(&dropped),
            drop_signal: Arc::clone(&drop_signal),
        },
        abort.clone(),
    );

    recv_within(&polled_rx, Duration::from_secs(2), "initial poll");
    // Give the worker thread a moment to settle into STATE_IDLE; external waker keeps Runnable alive.
    thread::sleep(Duration::from_millis(10));
    assert!(
        !dropped.load(Ordering::SeqCst),
        "pending future must stay alive while parked in STATE_IDLE"
    );

    abort.abort();
    assert!(abort.is_aborted());
    assert!(handle.is_aborted());

    let (lock, cvar) = &*drop_signal;
    let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let (guard, _) = cvar
        .wait_timeout_while(guard, Duration::from_secs(2), |was_dropped| !*was_dropped)
        .unwrap_or_else(PoisonError::into_inner);
    assert!(
        *guard && dropped.load(Ordering::SeqCst),
        "aborted pending future must be dropped promptly even while external waker is retained"
    );

    // Firing the retained waker after cancellation must be a safe no-op.
    if let Some(waker) = external_waker
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
    {
        waker.wake();
    }
}

#[test]
fn concurrent_wake_and_abort_race_drops_every_future_exactly_once() {
    struct DropCountingYield {
        remaining: usize,
        drops: Arc<AtomicUsize>,
    }

    impl Future for DropCountingYield {
        type Output = ();

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            if self.remaining == 0 {
                return Poll::Ready(());
            }
            self.remaining -= 1;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }

    impl Drop for DropCountingYield {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    const TOTAL: usize = 120;
    let drops = Arc::new(AtomicUsize::new(0));
    {
        let executor = Executor::with_workers(4);
        let mut handles = Vec::with_capacity(TOTAL);
        for i in 0..TOTAL {
            let fut = DropCountingYield {
                remaining: (i % 15) + 5,
                drops: Arc::clone(&drops),
            };
            handles.push(executor.spawn(fut));
        }

        // Race cancellations against active self-waking polls.
        for (idx, handle) in handles.iter().enumerate() {
            if idx % 2 == 0 {
                handle.abort();
            }
        }

        let deadline = Instant::now() + Duration::from_secs(3);
        while drops.load(Ordering::SeqCst) < TOTAL && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(
        drops.load(Ordering::SeqCst),
        TOTAL,
        "every future must be dropped exactly once under wake/abort races"
    );
}

#[test]
fn panicking_future_does_not_kill_executor_workers() {
    let executor = Executor::with_workers(1);
    executor.spawn(async {
        panic!("intentional test panic inside future");
    });

    let (tx, rx) = mpsc::channel();
    executor.spawn(async move {
        let _ = tx.send("still alive");
    });

    let msg = recv_within(&rx, Duration::from_secs(2), "post-panic future");
    assert_eq!(msg, "still alive");
}

#[test]
fn blocking_pool_offloads_work_across_bounded_workers_and_recovers_from_panics() {
    let pool = BlockingPool::new(2);
    assert_eq!(pool.worker_count(), 2);

    let barrier = Arc::new(Barrier::new(2));
    let (tx, rx) = mpsc::channel();

    for idx in 0..2 {
        let b = Arc::clone(&barrier);
        let tx = tx.clone();
        pool.spawn(move || {
            b.wait();
            let _ = tx.send((idx, thread::current().id()));
        });
    }

    let first = recv_within(&rx, Duration::from_secs(2), "blocking job 1");
    let second = recv_within(&rx, Duration::from_secs(2), "blocking job 2");
    assert_ne!(
        first.1, second.1,
        "two jobs should run concurrently on separate worker threads"
    );
    assert_ne!(first.1, thread::current().id());

    // Verify bounded concurrency & panic resilience across a burst of jobs.
    pool.spawn(|| {
        panic!("intentional test panic in blocking worker");
    });

    let peak_concurrent = Arc::new(AtomicUsize::new(0));
    let current = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let (done_tx, done_rx) = mpsc::channel();

    for _ in 0..16 {
        let peak = Arc::clone(&peak_concurrent);
        let cur = Arc::clone(&current);
        let comp = Arc::clone(&completed);
        let done_tx = done_tx.clone();
        pool.spawn(move || {
            let now_active = cur.fetch_add(1, Ordering::SeqCst) + 1;
            let mut prev_peak = peak.load(Ordering::SeqCst);
            while now_active > prev_peak {
                match peak.compare_exchange_weak(
                    prev_peak,
                    now_active,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                ) {
                    Ok(_) => break,
                    Err(actual) => prev_peak = actual,
                }
            }
            thread::sleep(Duration::from_millis(2));
            cur.fetch_sub(1, Ordering::SeqCst);
            if comp.fetch_add(1, Ordering::SeqCst) + 1 == 16 {
                let _ = done_tx.send(());
            }
        });
    }

    recv_within(&done_rx, Duration::from_secs(3), "blocking burst");
    assert!(
        peak_concurrent.load(Ordering::SeqCst) <= 2,
        "blocking pool must never exceed configured worker bound"
    );
}

#[test]
fn timer_thread_wakes_immediately_for_earlier_deadline_and_supports_cancellation() {
    let timer = TimerThread::new();
    let (tx, rx) = mpsc::channel();

    // Schedule a far-future timer first (5s) that should be cancelled.
    let tx_cancelled = tx.clone();
    let cancelled_id = timer.schedule_after(Duration::from_secs(5), move |_| {
        let _ = tx_cancelled.send("cancelled");
    });

    // Schedule a medium timer (60ms).
    let tx_second = tx.clone();
    let _second_id = timer.schedule_after(Duration::from_millis(60), move |_| {
        let _ = tx_second.send("second");
    });

    // Schedule an earlier timer (15ms) AFTER the longer ones — must wake immediately!
    let tx_first = tx.clone();
    let _first_id = timer.schedule_after(Duration::from_millis(15), move |_| {
        let _ = tx_first.send("first");
    });

    assert!(timer.cancel(cancelled_id));

    let a = recv_within(&rx, Duration::from_secs(1), "earlier timer");
    let b = recv_within(&rx, Duration::from_secs(1), "later timer");
    assert_eq!(a, "first");
    assert_eq!(b, "second");

    // Repeating timer returning false stops itself cleanly.
    let ticks = Arc::new(AtomicUsize::new(0));
    let ticks_clone = Arc::clone(&ticks);
    let (rep_tx, rep_rx) = mpsc::channel();
    let _rep = timer.schedule_repeating(
        Instant::now() + Duration::from_millis(5),
        Duration::from_millis(5),
        move |_| {
            let n = ticks_clone.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 3 {
                let _ = rep_tx.send(n);
                false
            } else {
                true
            }
        },
    );
    assert_eq!(
        recv_within(&rep_rx, Duration::from_secs(1), "repeating self-stop"),
        3
    );

    // Dropping TimerThread must return quickly without waiting for cancelled timers.
    let drop_start = Instant::now();
    drop(timer);
    assert!(
        drop_start.elapsed() < Duration::from_secs(1),
        "TimerThread drop must join promptly"
    );
}

#[test]
fn executor_and_blocking_pool_drop_cleanly_without_hanging() {
    let start = Instant::now();
    {
        let executor = Executor::with_workers(3);
        let pool = BlockingPool::new(2);
        let (tx, rx) = mpsc::channel();

        executor.spawn(async move {
            let _ = tx.send(42);
        });
        assert_eq!(recv_within(&rx, Duration::from_secs(2), "exec job"), 42);

        let (btx, brx) = mpsc::channel();
        pool.spawn(move || {
            let _ = btx.send(7);
        });
        assert_eq!(recv_within(&brx, Duration::from_secs(2), "pool job"), 7);
    }
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "executor and pool drop should join promptly"
    );
}

#[test]
fn a_stopped_timer_rejects_late_requests() {
    use rusty_gui::runtime::TimerId;
    let timer = TimerThread::new();
    timer.shutdown();
    let delay = Duration::from_secs(1);
    assert_eq!(timer.schedule_after(delay, |_| {}), TimerId::DISABLED);
    assert_eq!(
        timer.schedule_repeating(Instant::now(), delay, |_| true),
        TimerId::DISABLED
    );
    assert_eq!(timer.active_count(), 0);
}

#[test]
fn workers_can_shut_down_their_own_runtime() {
    let executor = Arc::new(Executor::with_workers(1));
    let worker = executor.clone();
    let (done, result) = mpsc::channel();
    executor.spawn(async move {
        worker.shutdown();
        let _ = done.send(());
    });
    assert!(result.recv().is_ok());

    let timer = Arc::new(TimerThread::new());
    let worker = timer.clone();
    let (done, result) = mpsc::channel();
    timer.schedule_after(Duration::ZERO, move |_| {
        worker.shutdown();
        let _ = done.send(());
    });
    assert!(result.recv().is_ok());
}

#[test]
fn dropping_a_pending_callback_can_cancel_its_companion_timer() {
    struct Guard(Arc<TimerThread>, rusty_gui::runtime::TimerId);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.cancel(self.1);
        }
    }

    for shutdown in [false, true] {
        let timer = Arc::new(TimerThread::new());
        let later = Duration::from_secs(3600);
        let guard = Guard(timer.clone(), timer.schedule_after(later, |_| {}));
        let id = timer.schedule_after(later, move |_| drop(guard));
        if shutdown {
            timer.shutdown();
        } else {
            assert!(timer.cancel(id));
        }
        assert_eq!(timer.active_count(), 0);
    }
}
