//! Measure SQLite storage and process RSS for a synthetic inventory.
use anyhow::{ensure, Result};
use std::{env, fs, time::Instant};
use unify_core::{IdentityIndex, Installation, ProviderId, Scope, Source};
use unify_inventory::Inventory;

fn main() -> Result<()> {
    let count = env::args()
        .nth(1)
        .unwrap_or_else(|| "10000".to_owned())
        .parse::<usize>()?;
    ensure!(
        count > 0 && count <= 1_000_000,
        "count must be between 1 and 1000000"
    );

    let directory = tempfile::tempdir()?;
    let database_path = directory.path().join("inventory.sqlite3");
    let rss_before_kib = rss_kib();
    let started = Instant::now();

    let source = Source::new(ProviderId::Apt, Scope::System);
    let identity = IdentityIndex::default();
    let rows: Vec<_> = (0..count)
        .map(|index| {
            let name = format!("synthetic-{index}");
            let install = Installation::new(
                ProviderId::Apt,
                Scope::System,
                &name,
                &format!("{name}:amd64"),
            );
            (identity.resolve(&install), install)
        })
        .collect();

    let mut inventory = Inventory::open(&database_path)?;
    let mut snapshot = inventory.begin_scan()?;
    snapshot.replace(source, &rows, 1)?;
    snapshot.commit()?;

    let diagnostics = inventory.diagnostics()?;
    let elapsed_ms = started.elapsed().as_millis();
    let sqlite_file_bytes = fs::metadata(&database_path)?.len();
    let rss_after_kib = rss_kib();
    let report = serde_json::json!({
        "inventory": "synthetic",
        "installations": diagnostics.installation_count,
        "sources": diagnostics.source_count,
        "integrity_check": diagnostics.integrity_check,
        "elapsed_ms": elapsed_ms,
        "sqlite_file_bytes": sqlite_file_bytes,
        "sqlite_bytes_per_installation": sqlite_file_bytes / count as u64,
        "rss_before_kib": rss_before_kib,
        "rss_after_kib": rss_after_kib,
        "rss_delta_kib": rss_before_kib.zip(rss_after_kib).map(|(before, after)| after.saturating_sub(before)),
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn rss_kib() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok())
    })
}
