use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct WatchLimits {
    pub poll_interval_ms: u64,
    pub debounce_ms: u64,
    pub max_batch_events: usize,
    pub max_roots: usize,
    pub max_depth: usize,
    pub max_entries: usize,
    pub max_path_bytes: usize,
}

impl Default for WatchLimits {
    fn default() -> Self {
        Self {
            poll_interval_ms: 2_000,
            debounce_ms: 750,
            max_batch_events: 256,
            max_roots: 16,
            max_depth: 8,
            max_entries: 20_000,
            max_path_bytes: 1024 * 1024,
        }
    }
}

impl WatchLimits {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.poll_interval_ms >= 100,
            "poll_interval_ms abaixo de 100 ms"
        );
        ensure!(self.debounce_ms >= 100, "debounce_ms abaixo de 100 ms");
        ensure!(
            self.max_batch_events > 0,
            "max_batch_events deve ser positivo"
        );
        ensure!(self.max_roots > 0, "max_roots deve ser positivo");
        ensure!(self.max_depth > 0, "max_depth deve ser positivo");
        ensure!(self.max_entries > 0, "max_entries deve ser positivo");
        ensure!(self.max_path_bytes > 0, "max_path_bytes deve ser positivo");
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchEventKind {
    Created,
    Changed,
    Removed,
    Renamed,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct WatchEvent {
    pub kind: WatchEventKind,
    pub path: PathBuf,
    pub renamed_from: Option<PathBuf>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct WatchObservation {
    pub events: Vec<WatchEvent>,
    pub reconcile_required: bool,
    pub dropped_events: usize,
    pub entries_seen: usize,
    pub path_bytes: usize,
    pub limit_exceeded: bool,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct EntryFingerprint {
    inode: u64,
    kind: EntryKind,
    len: u64,
    mtime_secs: i64,
    mtime_nanos: i64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum EntryKind {
    Directory,
    File,
    Other,
}

#[derive(Default)]
struct TreeScan {
    entries: BTreeMap<PathBuf, EntryFingerprint>,
    entries_seen: usize,
    path_bytes: usize,
    limit_exceeded: bool,
}

pub struct PollingWatcher {
    roots: Vec<PathBuf>,
    limits: WatchLimits,
    previous: Option<BTreeMap<PathBuf, EntryFingerprint>>,
    degraded: bool,
}

#[derive(Clone)]
pub struct WatchCancellation(Arc<AtomicBool>);

impl Default for WatchCancellation {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchCancellation {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl PollingWatcher {
    pub fn new(roots: Vec<PathBuf>, limits: WatchLimits) -> Result<Self> {
        limits.validate()?;
        ensure!(!roots.is_empty(), "observador sem raízes");
        ensure!(roots.len() <= limits.max_roots, "raízes excedem limite");
        let mut unique = BTreeSet::new();
        for root in &roots {
            ensure!(root.is_absolute(), "raiz do observador deve ser absoluta");
            ensure!(unique.insert(root.clone()), "raiz duplicada");
        }
        Ok(Self {
            roots,
            limits,
            previous: None,
            degraded: false,
        })
    }

    pub fn limits(&self) -> &WatchLimits {
        &self.limits
    }

    pub fn observe_once(&mut self) -> Result<WatchObservation> {
        let mut scan = TreeScan::default();
        for root in &self.roots {
            collect_tree(root, 0, &self.limits, &mut scan)
                .with_context(|| format!("observando {}", root.display()))?;
            if scan.limit_exceeded {
                break;
            }
        }
        let current = scan.entries;
        let Some(previous) = self.previous.take() else {
            self.previous = Some(current);
            return Ok(WatchObservation {
                events: Vec::new(),
                reconcile_required: scan.limit_exceeded,
                dropped_events: 0,
                entries_seen: scan.entries_seen,
                path_bytes: scan.path_bytes,
                limit_exceeded: scan.limit_exceeded,
            });
        };
        if scan.limit_exceeded {
            let first_degradation = !self.degraded;
            self.degraded = true;
            self.previous = Some(current);
            return Ok(WatchObservation {
                events: Vec::new(),
                reconcile_required: first_degradation,
                dropped_events: usize::MAX,
                entries_seen: scan.entries_seen,
                path_bytes: scan.path_bytes,
                limit_exceeded: true,
            });
        }
        let recovered_from_degradation = std::mem::replace(&mut self.degraded, false);

        let mut events = diff_trees(&previous, &current);
        let total_events = events.len();
        let dropped = total_events.saturating_sub(self.limits.max_batch_events);
        if dropped > 0 {
            events.truncate(self.limits.max_batch_events);
        }
        self.previous = Some(current);
        Ok(WatchObservation {
            events,
            reconcile_required: dropped > 0 || recovered_from_degradation,
            dropped_events: dropped,
            entries_seen: scan.entries_seen,
            path_bytes: scan.path_bytes,
            limit_exceeded: false,
        })
    }
}

fn collect_tree(
    path: &Path,
    depth: usize,
    limits: &WatchLimits,
    scan: &mut TreeScan,
) -> Result<()> {
    if scan.limit_exceeded || depth > limits.max_depth {
        if depth > limits.max_depth {
            scan.limit_exceeded = true;
        }
        return Ok(());
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    scan.entries_seen += 1;
    scan.path_bytes = scan.path_bytes.saturating_add(path.as_os_str().len());
    if scan.entries_seen > limits.max_entries || scan.path_bytes > limits.max_path_bytes {
        scan.limit_exceeded = true;
        return Ok(());
    }
    let kind = if metadata.is_dir() {
        EntryKind::Directory
    } else if metadata.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };
    scan.entries.insert(
        path.to_path_buf(),
        EntryFingerprint {
            inode: metadata.ino(),
            kind,
            len: metadata.len(),
            mtime_secs: metadata.mtime(),
            mtime_nanos: metadata.mtime_nsec(),
        },
    );
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            let child = entry?.path();
            collect_tree(&child, depth + 1, limits, scan)?;
            if scan.limit_exceeded {
                break;
            }
        }
    }
    Ok(())
}

fn diff_trees(
    previous: &BTreeMap<PathBuf, EntryFingerprint>,
    current: &BTreeMap<PathBuf, EntryFingerprint>,
) -> Vec<WatchEvent> {
    let mut events = Vec::new();
    let mut previous_inodes = BTreeMap::new();
    for (path, entry) in previous {
        previous_inodes.insert(entry.inode, path);
    }
    let mut moved_sources = BTreeSet::new();
    for (path, entry) in current {
        match previous.get(path) {
            None => {
                if let Some(source) = previous_inodes.get(&entry.inode).copied() {
                    if !current.contains_key(source) {
                        events.push(WatchEvent {
                            kind: WatchEventKind::Renamed,
                            path: path.clone(),
                            renamed_from: Some(source.to_path_buf()),
                        });
                        moved_sources.insert(source.to_path_buf());
                        continue;
                    }
                }
                events.push(WatchEvent {
                    kind: WatchEventKind::Created,
                    path: path.clone(),
                    renamed_from: None,
                });
            }
            Some(old) if old != entry => events.push(WatchEvent {
                kind: WatchEventKind::Changed,
                path: path.clone(),
                renamed_from: None,
            }),
            Some(_) => {}
        }
    }
    for path in previous.keys() {
        if !current.contains_key(path) && !moved_sources.contains(path) {
            events.push(WatchEvent {
                kind: WatchEventKind::Removed,
                path: path.clone(),
                renamed_from: None,
            });
        }
    }
    events
}

pub fn sleep_with_cancel(duration: Duration, cancellation: &WatchCancellation) -> bool {
    let step = Duration::from_millis(25);
    let mut elapsed = Duration::ZERO;
    while elapsed < duration {
        if cancellation.cancelled() {
            return true;
        }
        let remaining = duration - elapsed;
        std::thread::sleep(step.min(remaining));
        elapsed += step.min(remaining);
    }
    cancellation.cancelled()
}
