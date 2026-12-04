use std::{fs, time::Duration};
use unify_inventory::watch::{
    sleep_with_cancel, PollingWatcher, WatchCancellation, WatchEventKind, WatchLimits,
};

fn limits() -> WatchLimits {
    WatchLimits {
        poll_interval_ms: 100,
        debounce_ms: 100,
        max_batch_events: 4,
        max_roots: 4,
        max_depth: 4,
        max_entries: 100,
        max_path_bytes: 100_000,
    }
}

#[test]
fn create_change_remove_and_rename_are_reported() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let mut watcher = PollingWatcher::new(vec![root.clone()], limits()).unwrap();
    assert!(watcher.observe_once().unwrap().events.is_empty());

    let file = root.join("Editor.AppImage");
    fs::write(&file, b"one").unwrap();
    let observation = watcher.observe_once().unwrap();
    assert!(observation
        .events
        .iter()
        .any(|event| event.kind == WatchEventKind::Created));

    fs::write(&file, b"two-two").unwrap();
    let observation = watcher.observe_once().unwrap();
    assert!(observation
        .events
        .iter()
        .any(|event| event.kind == WatchEventKind::Changed));

    let renamed = root.join("Renamed.AppImage");
    fs::rename(&file, &renamed).unwrap();
    let observation = watcher.observe_once().unwrap();
    assert!(observation
        .events
        .iter()
        .any(|event| event.kind == WatchEventKind::Renamed));

    fs::remove_file(&renamed).unwrap();
    let observation = watcher.observe_once().unwrap();
    assert!(observation
        .events
        .iter()
        .any(|event| event.kind == WatchEventKind::Removed));
}

#[test]
fn changes_during_reconciliation_remain_visible_in_next_observation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let mut watcher = PollingWatcher::new(vec![root.clone()], limits()).unwrap();
    watcher.observe_once().unwrap();

    fs::write(root.join("first"), b"1").unwrap();
    let first = watcher.observe_once().unwrap();
    assert!(!first.events.is_empty());
    fs::write(root.join("during-scan"), b"2").unwrap();
    let second = watcher.observe_once().unwrap();
    assert!(second
        .events
        .iter()
        .any(|event| event.path.ends_with("during-scan")));
}

#[test]
fn event_burst_is_capped_and_requires_reconciliation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let mut watcher = PollingWatcher::new(vec![root.clone()], limits()).unwrap();
    watcher.observe_once().unwrap();
    for index in 0..8 {
        fs::write(root.join(format!("file-{index}")), b"x").unwrap();
    }
    let observation = watcher.observe_once().unwrap();
    assert_eq!(observation.events.len(), 4);
    assert_eq!(observation.dropped_events, 4);
    assert!(observation.reconcile_required);
}

#[test]
fn scan_limit_requires_reconciliation_instead_of_unbounded_memory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    for index in 0..6 {
        fs::write(root.join(format!("file-{index}")), b"x").unwrap();
    }
    let mut limited = limits();
    limited.max_entries = 3;
    let mut watcher = PollingWatcher::new(vec![root], limited).unwrap();
    let observation = watcher.observe_once().unwrap();
    assert!(observation.limit_exceeded);
    assert!(observation.reconcile_required);
}

#[test]
fn cancellation_interrupts_sleep_observably() {
    let cancellation = WatchCancellation::new();
    let clone = cancellation.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        clone.cancel();
    });
    let started = std::time::Instant::now();
    assert!(sleep_with_cancel(Duration::from_secs(5), &cancellation));
    assert!(started.elapsed() < Duration::from_secs(1));
    thread.join().unwrap();
}
