//! Measure the SQLite write critical section while provider discovery happens outside it.
use anyhow::{ensure, Result};
use std::{
    env, thread,
    time::{Duration, Instant},
};
use unify_core::{IdentityIndex, Installation, ProviderId, Scope, Source};
use unify_inventory::Inventory;

fn main() -> Result<()> {
    let count = env::args()
        .nth(1)
        .unwrap_or_else(|| "10000".to_owned())
        .parse::<usize>()?;
    let discovery_ms = env::args()
        .nth(2)
        .unwrap_or_else(|| "200".to_owned())
        .parse::<u64>()?;
    ensure!(
        count > 0 && count <= 1_000_000,
        "count must be between 1 and 1000000"
    );

    let directory = tempfile::tempdir()?;
    let database_path = directory.path().join("inventory.sqlite3");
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
    let scan_started = Instant::now();
    let reserve_started = Instant::now();
    let scan_sequence = inventory.reserve_scan()?;
    let reserve_ms = reserve_started.elapsed().as_millis();

    thread::sleep(Duration::from_millis(discovery_ms));
    let discovery_elapsed_ms = scan_started.elapsed().as_millis();

    let publish_started = Instant::now();
    ensure!(
        inventory.publish_source(scan_sequence, source, &rows, 1)?,
        "synthetic scan should not be superseded"
    );
    let publish_ms = publish_started.elapsed().as_millis();
    let total_ms = scan_started.elapsed().as_millis();

    let report = serde_json::json!({
        "inventory": "synthetic-scan-contention",
        "installations": count,
        "simulated_discovery_ms": discovery_ms,
        "reserve_ms": reserve_ms,
        "discovery_window_elapsed_ms": discovery_elapsed_ms,
        "publish_ms": publish_ms,
        "total_ms": total_ms,
        "lock_scope": "reserve/publish transactions only; simulated provider discovery slept outside SQLite",
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
