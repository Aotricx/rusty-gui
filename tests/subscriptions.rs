//! Subscription reconciliation, identity preservation, cancellation, and mapping tests.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

use rusty_gui::event::{Event, Key, Modifiers, MouseButton};
use rusty_gui::geometry::Point;
use rusty_gui::runtime::{
    Executor, FakeClock, RuntimeEvent, RuntimeMailbox, Subscription, SubscriptionId,
    SubscriptionManager,
};

fn recv_within<T>(rx: &mpsc::Receiver<T>, timeout: Duration, label: &str) -> T {
    match rx.recv_timeout(timeout) {
        Ok(value) => value,
        Err(err) => panic!("{label}: failed to receive within {timeout:?}: {err}"),
    }
}

fn drain_messages<M>(mailbox: &RuntimeMailbox<M>) -> Vec<M> {
    mailbox
        .drain_budget(64)
        .into_iter()
        .filter_map(|event| match event {
            RuntimeEvent::Message(msg) => Some(msg),
            RuntimeEvent::Wake | RuntimeEvent::ExitRequested => None,
        })
        .collect()
}

#[test]
fn identity_is_preserved_across_repeated_reconciliations_without_duplication() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<String>::new();
    let mut manager =
        SubscriptionManager::new_deterministic(Arc::clone(&executor), clock, mailbox.sender());

    let starts = Arc::new(AtomicUsize::new(0));

    let make_sub = || {
        let starts = Arc::clone(&starts);
        Subscription::worker(SubscriptionId(10), move |_sender, cancel| {
            starts.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                cancel.cancelled().await;
            })
        })
    };

    let r1 = manager.reconcile(make_sub());
    assert_eq!(r1.started.len(), 1);
    assert!(r1.preserved.is_empty());
    assert!(r1.restarted.is_empty());
    assert!(r1.removed.is_empty());
    assert!(r1.diagnostics.is_empty());

    let gen1 = r1.started[0].1;
    assert_eq!(manager.generation(SubscriptionId(10)), Some(gen1));

    // Repeated reconciliations with same identity & fingerprint must preserve the worker.
    for _ in 0..5 {
        let r = manager.reconcile(make_sub());
        assert!(r.started.is_empty());
        assert_eq!(r.preserved, vec![(SubscriptionId(10), gen1)]);
        assert!(r.restarted.is_empty());
        assert!(r.removed.is_empty());
    }

    assert_eq!(
        starts.load(Ordering::SeqCst),
        1,
        "worker must only be started once across repeated reconciliations"
    );
}

#[test]
fn duplicate_subscription_id_emits_diagnostic_and_does_not_duplicate_worker() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<u32>::new();
    let mut manager =
        SubscriptionManager::new_deterministic(Arc::clone(&executor), clock, mailbox.sender());

    let starts = Arc::new(AtomicUsize::new(0));
    let s1 = Arc::clone(&starts);
    let s2 = Arc::clone(&starts);

    let sub = Subscription::batch([
        Subscription::worker(SubscriptionId(99), move |_, cancel| {
            s1.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { cancel.cancelled().await })
        }),
        Subscription::worker(SubscriptionId(99), move |_, cancel| {
            s2.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { cancel.cancelled().await })
        }),
    ]);

    let report = manager.reconcile(sub);
    assert_eq!(report.started.len(), 1);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].id, SubscriptionId(99));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[test]
fn config_change_restarts_subscription_with_fresh_generation_and_cancels_old() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<String>::new();
    let mut manager =
        SubscriptionManager::new_deterministic(Arc::clone(&executor), clock, mailbox.sender());

    let old_cancelled = Arc::new(AtomicBool::new(false));
    let old_cancelled_clone = Arc::clone(&old_cancelled);
    let (old_done_tx, old_done_rx) = mpsc::channel();

    let r1 = manager.reconcile(Subscription::worker_with_config(
        SubscriptionId(42),
        "config-v1",
        move |sender, cancel| {
            Box::pin(async move {
                let _ = sender.send("from-v1".to_string());
                cancel.cancelled().await;
                old_cancelled_clone.store(true, Ordering::SeqCst);
                // Attempt a late emission after cancellation — must be dropped!
                let accepted = sender.send("late-from-v1".to_string());
                let _ = old_done_tx.send(accepted);
            })
        },
    ));
    assert_eq!(r1.started.len(), 1);
    let gen1 = r1.started[0].1;

    assert!(mailbox.wait_for_event(Duration::from_secs(2)));
    assert_eq!(drain_messages(&mailbox), vec!["from-v1".to_string()]);

    // Reconcile with changed config on the same SubscriptionId.
    let r2 = manager.reconcile(Subscription::worker_with_config(
        SubscriptionId(42),
        "config-v2",
        move |sender, cancel| {
            Box::pin(async move {
                let _ = sender.send("from-v2".to_string());
                cancel.cancelled().await;
            })
        },
    ));
    assert_eq!(r2.restarted.len(), 1);
    let (id, old_g, new_g) = r2.restarted[0];
    assert_eq!(id, SubscriptionId(42));
    assert_eq!(old_g, gen1);
    assert!(new_g > old_g);

    let late_accepted = recv_within(
        &old_done_rx,
        Duration::from_secs(2),
        "old worker cancellation",
    );
    assert!(old_cancelled.load(Ordering::SeqCst));
    assert!(
        !late_accepted,
        "late emission from superseded generation must be rejected"
    );

    assert!(mailbox.wait_for_event(Duration::from_secs(2)));
    assert_eq!(drain_messages(&mailbox), vec!["from-v2".to_string()]);
}

#[test]
fn removal_cancels_worker_and_discards_late_emissions_even_through_map() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<String>::new();
    let mut manager =
        SubscriptionManager::new_deterministic(Arc::clone(&executor), clock, mailbox.sender());

    let started_barrier = Arc::new(Barrier::new(2));
    let b = Arc::clone(&started_barrier);
    let (late_result_tx, late_result_rx) = mpsc::channel();

    let worker_sub = Subscription::worker(SubscriptionId(7), move |sender, cancel| {
        Box::pin(async move {
            let _ = sender.send(1u32);
            b.wait();
            cancel.cancelled().await;
            let accepted = sender.send(999u32);
            let _ = late_result_tx.send(accepted);
        })
    })
    .map(|v| format!("mapped:{v}"));

    let r1 = manager.reconcile(worker_sub);
    assert_eq!(r1.started.len(), 1);

    started_barrier.wait();
    assert!(mailbox.wait_for_event(Duration::from_secs(2)));
    assert_eq!(drain_messages(&mailbox), vec!["mapped:1".to_string()]);

    let r2 = manager.reconcile(Subscription::none());
    assert_eq!(r2.removed.len(), 1);
    assert_eq!(r2.removed[0].0, SubscriptionId(7));

    let accepted = recv_within(
        &late_result_rx,
        Duration::from_secs(2),
        "worker shutdown after removal",
    );
    assert!(!accepted, "removed subscription must drop late emissions");
    assert!(drain_messages(&mailbox).is_empty());
}

#[test]
fn subscription_every_interval_change_and_map_work_deterministically() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<String>::new();
    let mut manager = SubscriptionManager::new_deterministic(
        Arc::clone(&executor),
        clock.clone(),
        mailbox.sender(),
    );

    let sub_100ms = Subscription::every(SubscriptionId(1), Duration::from_millis(100), |_| 1u32)
        .map(|n| format!("tick:{n}"));

    let r1 = manager.reconcile(sub_100ms);
    assert_eq!(r1.started.len(), 1);
    let gen1 = r1.started[0].1;

    // Advance 250ms -> should fire twice (at 100ms and 200ms).
    clock.advance(Duration::from_millis(250));
    manager.poll_deterministic_timers();
    assert_eq!(drain_messages(&mailbox), vec!["tick:1", "tick:1"]);

    // Change interval to 50ms -> must restart with fresh generation!
    let sub_50ms = Subscription::every(SubscriptionId(1), Duration::from_millis(50), |_| 2u32)
        .map(|n| format!("fast:{n}"));
    let r2 = manager.reconcile(sub_50ms);
    assert_eq!(r2.restarted.len(), 1);
    assert_eq!(r2.restarted[0].1, gen1);
    assert!(r2.restarted[0].2 > gen1);

    clock.advance(Duration::from_millis(160));
    manager.poll_deterministic_timers();
    assert_eq!(drain_messages(&mailbox), vec!["fast:2", "fast:2", "fast:2"]);
}

#[test]
fn subscription_events_keyboard_pointer_frames_and_with_config() {
    let executor = Arc::new(Executor::with_workers(2));
    let clock = FakeClock::new();
    let mailbox = RuntimeMailbox::<String>::new();
    let mut manager =
        SubscriptionManager::new_deterministic(Arc::clone(&executor), clock, mailbox.sender());

    let id_events = SubscriptionId::from_hash("global-events");
    assert_eq!(id_events, SubscriptionId::from_hash("global-events"));

    let sub = Subscription::batch([
        Subscription::events(id_events, |event| match event {
            Event::KeyDown {
                key: Key::Enter, ..
            } => Some("submit"),
            _ => None,
        })
        .map(|action| format!("ev:{action}")),
        Subscription::keyboard(SubscriptionId(11), |event| match event {
            Event::KeyDown {
                key: Key::Escape, ..
            } => Some("kb:esc".to_string()),
            _ => None,
        }),
        Subscription::pointer(SubscriptionId(12), |event| match event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => Some("ptr:left".to_string()),
            _ => None,
        }),
        Subscription::frames(SubscriptionId(13), |dt| format!("frame:{dt:.0}")),
    ]);

    let r = manager.reconcile(sub);
    assert_eq!(r.started.len(), 4);

    assert_eq!(
        manager.dispatch_event(&Event::KeyDown {
            keypad: false,
            key: Key::Enter,
            modifiers: Modifiers::default(),
        }),
        1
    );
    assert_eq!(
        manager.dispatch_event(&Event::KeyDown {
            keypad: false,
            key: Key::Escape,
            modifiers: Modifiers::default(),
        }),
        1
    );
    assert_eq!(
        manager.dispatch_event(&Event::PointerDown {
            pos: Point::new(10.0, 20.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }),
        1
    );
    assert_eq!(manager.dispatch_event(&Event::Tick { dt_ms: 16.0 }), 1);

    assert_eq!(
        drain_messages(&mailbox),
        vec!["ev:submit", "kb:esc", "ptr:left", "frame:16"]
    );

    // Changing `.with_config(...)` restarts the matching subscription with a new generation.
    let gen_before = manager.generation(SubscriptionId(13));
    let updated =
        Subscription::frames(SubscriptionId(13), |dt| format!("v2:{dt:.0}")).with_config("v2");
    let r2 = manager.reconcile(updated);
    assert_eq!(r2.restarted.len(), 1);
    assert_eq!(r2.removed.len(), 3);
    assert_ne!(manager.generation(SubscriptionId(13)), gen_before);
}
