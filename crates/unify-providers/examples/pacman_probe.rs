use std::path::PathBuf;
use unify_providers::pacman::{
    query_package_info, query_sync_search, sync_database_state, SyncDatabaseState,
};

fn main() -> anyhow::Result<()> {
    let dbpath = std::env::args().nth(1).map(PathBuf::from);
    let package = std::env::args().nth(2).unwrap_or_else(|| "bash".into());
    let info = query_package_info(&package, dbpath.as_deref())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)?
        .as_secs();
    let state = if let Some(path) = &dbpath {
        sync_database_state(&path.join("sync"), now, 7 * 86_400)?
    } else {
        SyncDatabaseState::Missing
    };
    let rows = query_sync_search(&package, dbpath.as_deref())?;
    println!(
        "{}",
        serde_json::json!({"package":info,"database":format!("{:?}",state),"search_rows":rows})
    );
    Ok(())
}
