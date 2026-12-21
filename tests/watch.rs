//! File watching: recursion, debouncing, deletion, shutdown and the event codec.
//! Runs live on macOS (FSEvents) and Linux (inotify); compiled for Windows.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use rusty_gui::platform::events::{ServiceEvent, channel_sink};
use rusty_gui::platform::watch::{WatchEvent, Watcher};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(150);

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-watch-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir.canonicalize().expect("canonical")
}

/// Collects events until one batch satisfies `done` or `timeout` passes.
fn collect(
    rx: &Receiver<WatchEvent>,
    timeout: Duration,
    done: impl Fn(&BTreeSet<PathBuf>) -> bool,
) -> (Vec<WatchEvent>, BTreeSet<PathBuf>) {
    let end = Instant::now() + timeout;
    let (mut batches, mut seen) = (Vec::new(), BTreeSet::new());
    while Instant::now() < end && !done(&seen) {
        if let Ok(e) = rx.recv_timeout(Duration::from_millis(100)) {
            seen.extend(e.paths.iter().cloned());
            batches.push(e);
        }
    }
    (batches, seen)
}

fn has(seen: &BTreeSet<PathBuf>, path: &Path) -> bool {
    seen.contains(path)
}

#[test]
fn reports_changes_deep_in_an_existing_tree() {
    let root = scratch("deep");
    fs::create_dir_all(root.join("a/b/c")).expect("tree");
    let (sink, rx) = channel_sink();
    let _watcher = Watcher::new(&root, DEBOUNCE, sink).expect("watch");
    let file = root.join("a/b/c/note.txt");
    fs::write(&file, "hi").expect("write");
    let (batches, seen) = collect(&rx, Duration::from_secs(10), |s| has(s, &file));
    assert!(has(&seen, &file), "missed {file:?}: {batches:?}");
    assert!(batches.iter().all(|b| b.root == root));
}

#[test]
fn directories_created_after_the_start_are_watched() {
    let root = scratch("new");
    let (sink, rx) = channel_sink();
    let _watcher = Watcher::new(&root, DEBOUNCE, sink).expect("watch");
    let dir = root.join("later/deeper");
    fs::create_dir_all(&dir).expect("mkdir");
    collect(&rx, Duration::from_secs(10), |s| has(s, &dir));
    // Let the first batch settle, then change something inside the new directory.
    std::thread::sleep(DEBOUNCE * 3);
    while rx.try_recv().is_ok() {}
    let file = dir.join("inside.txt");
    fs::write(&file, "x").expect("write");
    let (_, seen) = collect(&rx, Duration::from_secs(10), |s| has(s, &file));
    assert!(has(&seen, &file), "new directory is not watched: {seen:?}");
}

#[test]
fn bursts_are_debounced_into_few_batches_without_losing_paths() {
    let root = scratch("burst");
    let (sink, rx) = channel_sink();
    let _watcher = Watcher::new(&root, Duration::from_millis(300), sink).expect("watch");
    let files: Vec<PathBuf> = (0..40).map(|i| root.join(format!("f{i}.txt"))).collect();
    for f in &files {
        fs::write(f, "x").expect("write");
    }
    let (batches, seen) = collect(&rx, Duration::from_secs(15), |s| {
        files.iter().all(|f| s.contains(f))
    });
    for f in &files {
        assert!(seen.contains(f), "lost {f:?}");
    }
    assert!(
        batches.len() <= 4,
        "{} batches for one burst",
        batches.len()
    );
    for b in &batches {
        let sorted: Vec<_> = b
            .paths
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(sorted.len(), b.paths.len(), "paths repeat inside a batch");
    }
}

#[test]
fn removals_and_renames_are_reported() {
    let root = scratch("remove");
    let (a, b) = (root.join("a.txt"), root.join("b.txt"));
    fs::write(&a, "x").expect("write");
    let (sink, rx) = channel_sink();
    let _watcher = Watcher::new(&root, DEBOUNCE, sink).expect("watch");
    fs::rename(&a, &b).expect("rename");
    let (_, seen) = collect(&rx, Duration::from_secs(10), |s| has(s, &a) && has(s, &b));
    assert!(has(&seen, &a) && has(&seen, &b), "{seen:?}");
    std::thread::sleep(DEBOUNCE * 3);
    while rx.try_recv().is_ok() {}
    fs::remove_file(&b).expect("remove");
    let (_, seen) = collect(&rx, Duration::from_secs(10), |s| has(s, &b));
    assert!(has(&seen, &b), "{seen:?}");
}

#[test]
fn an_idle_tree_is_silent_and_dropping_stops_delivery() {
    let root = scratch("idle");
    let (sink, rx) = channel_sink();
    let watcher = Watcher::new(&root, DEBOUNCE, sink).expect("watch");
    // FSEvents can deliver the creation of the scratch directory itself
    // after the stream starts. Establish an ordered boundary with a real
    // change before measuring silence, and verify that the stream is live.
    let ready = root.join("ready.txt");
    fs::write(&ready, "ready").expect("write");
    let (batches, seen) = collect(&rx, Duration::from_secs(10), |s| has(s, &ready));
    assert!(
        has(&seen, &ready),
        "watcher never became ready: {batches:?}"
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(800)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout),
        "the idle watcher must stay connected and silent"
    );
    drop(watcher);
    fs::write(root.join("after.txt"), "x").expect("write");
    assert!(
        rx.recv_timeout(Duration::from_millis(800)).is_err(),
        "event after the watcher was dropped"
    );
}

#[test]
fn bad_roots_fail_cleanly() {
    let (sink, _rx) = channel_sink();
    let missing = scratch("bad").join("nope");
    let err = Watcher::new(missing, DEBOUNCE, sink).expect_err("missing root");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn watch_event_survives_the_user_event_codec() {
    let event = WatchEvent {
        root: PathBuf::from("/r"),
        paths: vec![PathBuf::from("/r/a"), PathBuf::from("/r/b c")],
        rescan: true,
    };
    assert_eq!(WatchEvent::decode(&event.encode()), Some(event));
}
