//! Deterministic seeded test scheduler: reproducible interleavings, virtual time, deadlock
//! detection, and `RuntimeDriver` integration.
#![allow(clippy::unwrap_used, clippy::let_and_return)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusty_gui::runtime::{
    ReactiveApp, RuntimeDriver, SchedulerError, Task, TestScheduler, failing_seeds, for_each_seed,
    seeds, with_scheduler,
};

/// Three tasks that each log a label across several yields.
fn interleave(s: &TestScheduler) -> Vec<(u8, u8)> {
    let log = Arc::new(Mutex::new(Vec::new()));
    for id in 0..3u8 {
        let (log, s2) = (Arc::clone(&log), s.clone());
        s.spawn(async move {
            for step in 0..4u8 {
                log.lock().unwrap().push((id, step));
                s2.yield_now().await;
            }
        });
    }
    s.run_until_parked().unwrap();
    let out = log.lock().unwrap().clone();
    out
}

#[test]
fn same_seed_same_interleaving() {
    for seed in [0, 7, 42, 9999] {
        let (a, b) = (TestScheduler::new(seed), TestScheduler::new(seed));
        assert_eq!(interleave(&a), interleave(&b));
        assert_eq!(a.trace(), b.trace());
        assert_eq!(a.trace_hash(), b.trace_hash());
        assert_eq!(a.trace_string(), b.trace_string());
    }
}

#[test]
fn different_seeds_explore_different_orders() {
    let hashes: std::collections::HashSet<u64> = (0..32)
        .map(|seed| {
            let s = TestScheduler::new(seed);
            interleave(&s);
            s.trace_hash()
        })
        .collect();
    assert!(hashes.len() > 8, "only {} distinct schedules", hashes.len());
}

/// A reader checks a two-step update that a writer performs across yields.
/// In plain FIFO order the reader always arrives after the update finished.
fn racy_fixture(s: &TestScheduler) {
    let stage = Arc::new(AtomicUsize::new(0));
    let (w, s1) = (Arc::clone(&stage), s.clone());
    s.spawn(async move {
        s1.yield_now().await;
        w.store(1, Ordering::SeqCst); // half-written
        s1.yield_now().await;
        w.store(2, Ordering::SeqCst); // complete
    });
    let torn = Arc::new(AtomicUsize::new(0));
    let (r, t, s2) = (Arc::clone(&stage), Arc::clone(&torn), s.clone());
    s.spawn(async move {
        s2.yield_now().await;
        s2.yield_now().await;
        t.store(usize::from(r.load(Ordering::SeqCst) == 1), Ordering::SeqCst);
    });
    s.run_until_parked().unwrap();
    // Task panics are contained by the executor, so assert on the harness side.
    assert_eq!(
        torn.load(Ordering::SeqCst),
        0,
        "observed a half-written update"
    );
}

#[test]
fn seeded_search_finds_race_fifo_misses() {
    racy_fixture(&TestScheduler::fifo());
    let failing = failing_seeds(0..64, |seed| racy_fixture(&TestScheduler::new(seed)));
    assert!(!failing.is_empty(), "no seed exposed the race");
    assert!(failing.len() < 64, "race should not fire on every schedule");
    // A failing seed replays identically.
    let seed = failing[0];
    assert_eq!(
        failing_seeds([seed, seed], |s| racy_fixture(&TestScheduler::new(s))).len(),
        2
    );
}

#[test]
fn timers_fire_in_virtual_time() {
    with_scheduler(|s| {
        let order = Arc::new(Mutex::new(Vec::new()));
        for (name, ms) in [("c", 300u64), ("a", 100), ("b", 200)] {
            let (o, s2) = (Arc::clone(&order), s.clone());
            s.spawn(async move {
                s2.sleep(Duration::from_millis(ms)).await;
                o.lock().unwrap().push((name, s2.clock().elapsed()));
            });
        }
        let wall = std::time::Instant::now();
        s.run_until_parked().unwrap();
        assert!(
            order.lock().unwrap().is_empty(),
            "time must not move by itself"
        );
        let q = s.run_to_completion().unwrap();
        assert_eq!(q.virtual_elapsed, Duration::from_millis(300));
        assert!(wall.elapsed() < Duration::from_secs(5));
        let got = order.lock().unwrap().clone();
        let names: Vec<_> = got.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(got[1].1, Duration::from_millis(200));
    });
}

#[test]
fn advance_only_fires_due_timers() {
    let s = TestScheduler::new(1);
    let hits = Arc::new(AtomicUsize::new(0));
    for ms in [10u64, 20, 500] {
        let (h, s2) = (Arc::clone(&hits), s.clone());
        s.spawn(async move {
            s2.sleep(Duration::from_millis(ms)).await;
            h.fetch_add(1, Ordering::SeqCst);
        });
    }
    s.advance(Duration::from_millis(25)).unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert_eq!(s.pending_timers(), 1);
    s.advance(Duration::from_secs(1)).unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 3);
}

#[test]
fn deadlock_is_reported() {
    let s = TestScheduler::new(3);
    // Parked forever: a future that never wakes.
    s.spawn(std::future::pending());
    s.spawn(std::future::pending());
    assert_eq!(
        s.run_to_completion(),
        Err(SchedulerError::Deadlock { live_tasks: 2 })
    );
    let r = TestScheduler::new(3).block_on(std::future::pending::<()>());
    assert!(matches!(r, Err(SchedulerError::Deadlock { .. })));
}

#[test]
fn livelock_hits_step_limit() {
    let s = TestScheduler::new(0);
    s.set_step_limit(100);
    let s2 = s.clone();
    s.spawn(async move {
        loop {
            s2.yield_now().await;
        }
    });
    assert_eq!(
        s.run_until_parked(),
        Err(SchedulerError::StepLimit { limit: 100 })
    );
}

#[test]
fn block_on_returns_value_and_blocking_jobs_run() {
    with_scheduler(|s| {
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = Arc::clone(&n);
        s.spawn_blocking(move || {
            n2.fetch_add(5, Ordering::SeqCst);
        });
        let s2 = s.clone();
        let v = s
            .block_on(async move {
                s2.sleep(Duration::from_secs(2)).await;
                41 + 1
            })
            .unwrap();
        assert_eq!(v, 42);
        assert_eq!(n.load(Ordering::SeqCst), 5);
    });
}

#[test]
fn seeds_default_list_is_small_and_fixed() {
    if std::env::var("SEED").is_err() && std::env::var("ITERATIONS").is_err() {
        assert_eq!(seeds(), (0..16).collect::<Vec<u64>>());
    }
    let seen = Mutex::new(0usize);
    for_each_seed(|_| *seen.lock().unwrap() += 1);
    assert_eq!(*seen.lock().unwrap(), seeds().len());
}

#[test]
fn for_each_seed_names_failing_seed() {
    let err = std::panic::catch_unwind(|| {
        for_each_seed(|seed| assert_ne!(seed, seeds()[0], "boom"));
    })
    .unwrap_err();
    let text = err.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(text.contains("replay with SEED="), "{text}");
}

// ---- RuntimeDriver integration ----

#[derive(Debug, Clone, PartialEq, Eq)]
enum Msg {
    Start,
    Got(&'static str),
}
struct App {
    log: Vec<&'static str>,
}
impl ReactiveApp for App {
    type Message = Msg;
    fn new() -> (Self, Task<Msg>) {
        (Self { log: vec![] }, Task::done(Msg::Start))
    }
    fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Start => Task::batch([
                Task::perform(async { "async" }, Msg::Got),
                Task::blocking(|| Msg::Got("blocking")),
                Task::after(Duration::from_secs(30), Msg::Got("timer")),
            ]),
            Msg::Got(s) => {
                self.log.push(s);
                Task::none()
            }
        }
    }
}

#[test]
fn driver_runs_tasks_blocking_and_timers_deterministically() {
    let mut runs = Vec::new();
    for seed in [0u64, 1, 2, 3] {
        let (mut d, sched) = RuntimeDriver::<App>::deterministic_seeded(seed);
        d.drain_until_idle(64);
        assert_eq!(
            d.app().log.len(),
            2,
            "timer must not fire before time moves"
        );
        d.advance_time(Duration::from_secs(29));
        assert_eq!(d.app().log.len(), 2);
        d.advance_time(Duration::from_secs(1));
        assert_eq!(d.app().log.last(), Some(&"timer"));
        assert_eq!(d.app().log.len(), 3);
        runs.push((d.app().log.clone(), sched.trace_hash()));
        // Replay.
        let (mut d2, s2) = RuntimeDriver::<App>::deterministic_seeded(seed);
        d2.drain_until_idle(64);
        d2.advance_time(Duration::from_secs(30));
        assert_eq!(d2.app().log, runs.last().unwrap().0);
        assert_eq!(s2.trace_hash(), sched.trace_hash());
    }
}

#[test]
fn race_report_lists_seeds() {
    let failing = failing_seeds(0..64, |seed| racy_fixture(&TestScheduler::new(seed)));
    println!("racy seeds: {failing:?}");
    assert!(!failing.contains(&0), "seed 0 is expected to hide the race");
}

// ---- Ported from timing-dependent thread tests: no sleeps, no flakiness ----

#[test]
fn abort_drops_pending_task_promptly() {
    with_scheduler(|s| {
        let dropped = Arc::new(AtomicUsize::new(0));
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let guard = Guard(Arc::clone(&dropped));
        let s2 = s.clone();
        let handle = s.spawn(async move {
            let _guard = guard;
            s2.sleep(Duration::from_secs(3600)).await;
        });
        s.run_until_parked().unwrap();
        assert_eq!(dropped.load(Ordering::SeqCst), 0);
        handle.abort();
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
        assert_eq!(
            s.run_to_completion().unwrap().virtual_elapsed,
            Duration::ZERO
        );
    });
}

#[test]
fn wake_during_poll_is_not_lost() {
    with_scheduler(|s| {
        let n = Arc::new(AtomicUsize::new(0));
        let (n2, s2) = (Arc::clone(&n), s.clone());
        s.spawn(async move {
            for _ in 0..50 {
                s2.yield_now().await;
                n2.fetch_add(1, Ordering::SeqCst);
            }
        });
        s.run_to_completion().unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 50);
    });
}
