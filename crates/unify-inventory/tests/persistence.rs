use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use unify_core::{IdentityIndex, Installation, ProviderId, Scope, Source};
use unify_inventory::Inventory;

fn apt_editor() -> (Source, (unify_core::Application, Installation)) {
    let source = Source::new(ProviderId::Apt, Scope::System);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let app = IdentityIndex::default().resolve(&install);
    (source, (app, install))
}

#[test]
fn aborted_replacement_preserves_previous_snapshot_across_connections() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    let mut db = Inventory::open(&path).unwrap();
    let source = Source::new(ProviderId::Apt, Scope::System);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let app = IdentityIndex::default().resolve(&install);
    let mut tx = db.begin_scan().unwrap();
    tx.replace(source, &[(app, install)], 10).unwrap();
    tx.commit().unwrap();
    db.begin_scan().unwrap().replace(source, &[], 20).unwrap();
    drop(db);
    let mut db = Inventory::open(&path).unwrap();
    assert_eq!(db.list().unwrap()[0].installations[0].last_seen, 10);
    let mut tx = db.begin_scan().unwrap();
    tx.replace(source, &[], 30).unwrap();
    tx.commit().unwrap();
    assert!(db.list().unwrap().is_empty());
}

#[test]
fn refuses_a_schema_newer_than_this_binary() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    drop(Inventory::open(&path).unwrap());
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.pragma_update(None, "user_version", 999).unwrap();
    assert!(Inventory::open(&path)
        .err()
        .unwrap()
        .to_string()
        .contains("mais recente"));
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap(),
        999
    );
}

#[test]
fn migration_backfills_identity_trust_from_legacy_persisted_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(include_str!("../migrations/0001_inventory.sql"))
        .unwrap();
    let source = Source::new(ProviderId::Apt, Scope::System);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    connection
        .execute(
            "INSERT INTO inventory_installations
             (installation_key, source_key, app_id, application, installation, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, 10)",
            rusqlite::params![
                install.key(),
                source.key(),
                "appstream:org.example.Editor",
                r#"{"id":"appstream:org.example.Editor","name":"Editor","evidence":"app_stream_package"}"#,
                serde_json::to_string(&install).unwrap(),
            ],
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 1).unwrap();
    drop(connection);
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();

    let mut db = Inventory::open(&path).unwrap();
    let app = db.info("appstream:org.example.Editor").unwrap().unwrap();
    assert_eq!(db.diagnostics().unwrap().schema_version, 3);
    assert_eq!(
        app.application.identity_trust,
        unify_core::IdentityTrust::CatalogMatched
    );
    assert_eq!(
        app.installations[0].identity_trust,
        unify_core::IdentityTrust::CatalogMatched
    );

    let connection = rusqlite::Connection::open(&path).unwrap();
    let stored: String = connection
        .query_row(
            "SELECT application FROM inventory_installations WHERE app_id = ?1",
            ["appstream:org.example.Editor"],
            |row| row.get(0),
        )
        .unwrap();
    let stored: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored["identity_trust"], "catalog_matched");

    let scan = db.reserve_scan().unwrap();
    assert_eq!(scan, 1);
    assert!(db.publish_source(scan, source, &[], 20).unwrap());
    assert_eq!(db.last_success(source).unwrap(), Some(20));
}

#[test]
fn diagnostics_report_an_empty_inventory_without_modifying_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = Inventory::open(&dir.path().join("inventory.sqlite3")).unwrap();

    let diagnostics = db.diagnostics().unwrap();
    assert_eq!(diagnostics.schema_version, 3);
    assert_eq!(diagnostics.integrity_check, ["ok"]);
    assert!(diagnostics.page_count > 0);
    assert!(diagnostics.page_size > 0);
    assert_eq!(diagnostics.source_count, 0);
    assert_eq!(diagnostics.installation_count, 0);
    assert_eq!(diagnostics, db.diagnostics().unwrap());

    let json = serde_json::to_value(diagnostics).unwrap();
    assert_eq!(json["schema_version"], 3);
    assert_eq!(json["integrity_check"][0], "ok");
    assert_eq!(json["source_count"], 0);
    assert_eq!(json["installation_count"], 0);
}

#[test]
fn diagnostics_count_sources_and_installations_in_a_populated_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Inventory::open(&dir.path().join("inventory.sqlite3")).unwrap();
    let source = Source::new(ProviderId::Apt, Scope::System);
    let editor = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let viewer = Installation::new(ProviderId::Apt, Scope::System, "viewer", "viewer:amd64");
    let index = IdentityIndex::default();
    let rows = [
        (index.resolve(&editor), editor),
        (index.resolve(&viewer), viewer),
    ];
    let mut snapshot = db.begin_scan().unwrap();
    snapshot.replace(source, &rows, 10).unwrap();
    snapshot.commit().unwrap();

    let diagnostics = db.diagnostics().unwrap();
    assert_eq!(diagnostics.schema_version, 3);
    assert_eq!(diagnostics.integrity_check, ["ok"]);
    assert!(diagnostics.page_count > 0);
    assert!(diagnostics.page_size > 0);
    assert_eq!(diagnostics.source_count, 1);
    assert_eq!(diagnostics.installation_count, 2);
}

#[test]
fn failed_source_replacement_is_rolled_back_even_if_scan_commits() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Inventory::open(&dir.path().join("inventory.sqlite3")).unwrap();
    let source = Source::new(ProviderId::Apt, Scope::System);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let app = IdentityIndex::default().resolve(&install);
    let rows = [(app, install)];
    let mut tx = db.begin_scan().unwrap();
    tx.replace(source, &rows, 10).unwrap();
    tx.commit().unwrap();
    let mut tx = db.begin_scan().unwrap();
    assert!(tx.replace(source, &rows, u64::MAX).is_err());
    tx.commit().unwrap();
    assert_eq!(db.list().unwrap()[0].installations[0].last_seen, 10);
}

#[test]
fn groups_origins_without_losing_the_installation_specific_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Inventory::open(&dir.path().join("inventory.sqlite3")).unwrap();
    let mut index = IdentityIndex::default();
    index.add_package("editor", "org.example.Editor", Some("Editor"));
    let deb = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let flatpak = Installation::new(
        ProviderId::Flatpak,
        Scope::User,
        "org.example.Editor",
        "app/org.example.Editor/x86_64/stable",
    );
    let mut tx = db.begin_scan().unwrap();
    for install in [deb, flatpak] {
        tx.replace(install.source, &[(index.resolve(&install), install)], 10)
            .unwrap();
    }
    tx.commit().unwrap();

    let apps = db.list().unwrap();
    assert_eq!(apps.len(), 1);
    let rows = &apps[0].installations;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].identity_evidence,
        unify_core::IdentityEvidence::AppStreamPackage
    );
    assert_eq!(
        rows[0].identity_trust,
        unify_core::IdentityTrust::CatalogMatched
    );
    assert_eq!(
        rows[1].identity_evidence,
        unify_core::IdentityEvidence::FlatpakApplicationRef
    );
    assert_eq!(
        rows[1].identity_trust,
        unify_core::IdentityTrust::ProviderReported
    );

    let mut tx = db.begin_scan().unwrap();
    tx.replace(Source::new(ProviderId::Apt, Scope::System), &[], 20)
        .unwrap();
    tx.commit().unwrap();
    let app = db.info("appstream:org.example.Editor").unwrap().unwrap();
    assert_eq!(app.installations.len(), 1);
    assert_eq!(
        app.installations[0].installation.source.provider,
        ProviderId::Flatpak
    );
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_parent_directories_before_opening_sqlite() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let alias = dir.path().join("alias");
    symlink(&real, &alias).unwrap();
    let path = alias.join("inventory.sqlite3");

    assert!(Inventory::open(&path).is_err());
    assert!(!real.join("inventory.sqlite3").exists());
}

#[test]
fn concurrent_source_snapshots_serialize_and_observe_committed_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    let (source, row) = apt_editor();

    let mut first = Inventory::open(&path).unwrap();
    let mut initial = first.begin_scan().unwrap();
    initial
        .replace(source, std::slice::from_ref(&row), 10)
        .unwrap();
    initial.commit().unwrap();

    let mut first_snapshot = first.begin_scan().unwrap();
    first_snapshot.replace(source, &[row], 20).unwrap();

    let second_path = path.clone();
    let (attempting_tx, attempting_rx) = mpsc::channel();
    let (observed_tx, observed_rx) = mpsc::channel();
    let second = thread::spawn(move || {
        let mut second = Inventory::open(&second_path).unwrap();
        attempting_tx.send(()).unwrap();
        let snapshot = second.begin_scan().unwrap();
        let last_success = snapshot.last_success(source).unwrap();
        snapshot.commit().unwrap();
        observed_tx.send(last_success).unwrap();
    });

    attempting_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(
        observed_rx.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));

    first_snapshot.commit().unwrap();
    assert_eq!(
        observed_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        Some(20)
    );
    second.join().unwrap();
}

#[test]
fn newer_scan_commit_rejects_a_stale_inverse_order_publication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    let (source, old_row) = apt_editor();
    let mut stale_db = Inventory::open(&path).unwrap();
    let mut newer_db = Inventory::open(&path).unwrap();

    let stale_scan = stale_db.reserve_scan().unwrap();
    let newer_scan = newer_db.reserve_scan().unwrap();
    assert!(newer_scan > stale_scan);

    let newer_install =
        Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:new-arch");
    let newer_row = (
        IdentityIndex::default().resolve(&newer_install),
        newer_install,
    );
    assert!(newer_db
        .publish_source(newer_scan, source, std::slice::from_ref(&newer_row), 20)
        .unwrap());
    assert!(!stale_db
        .publish_source(stale_scan, source, std::slice::from_ref(&old_row), 10)
        .unwrap());

    let rows = stale_db.list().unwrap();
    assert_eq!(rows[0].installations.len(), 1);
    assert_eq!(rows[0].installations[0].last_seen, 20);
    assert_eq!(
        rows[0].installations[0].installation.locator,
        "editor:new-arch"
    );
    assert_eq!(stale_db.last_success(source).unwrap(), Some(20));

    drop(stale_db);
    drop(newer_db);
    let db = Inventory::open(&path).unwrap();
    assert_eq!(db.last_success(source).unwrap(), Some(20));
    assert_eq!(db.list().unwrap()[0].installations[0].last_seen, 20);
}

#[test]
fn failed_short_publication_preserves_the_previous_source_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Inventory::open(&dir.path().join("inventory.sqlite3")).unwrap();
    let (source, row) = apt_editor();
    let first_scan = db.reserve_scan().unwrap();
    assert!(db
        .publish_source(first_scan, source, std::slice::from_ref(&row), 10)
        .unwrap());

    let failed_scan = db.reserve_scan().unwrap();
    assert!(db
        .publish_source(failed_scan, source, std::slice::from_ref(&row), u64::MAX)
        .is_err());
    assert_eq!(db.last_success(source).unwrap(), Some(10));
    assert_eq!(db.list().unwrap()[0].installations[0].last_seen, 10);
}

#[test]
fn interrupted_writer_child_holds_an_uncommitted_snapshot() {
    let Ok(path) = std::env::var("UNIFY_TEST_INTERRUPTED_WRITER_DB") else {
        return;
    };

    let mut db = Inventory::open(std::path::Path::new(&path)).unwrap();
    let (source, row) = apt_editor();
    let mut snapshot = db.begin_scan().unwrap();
    snapshot.replace(source, &[row], 99).unwrap();
    println!("UNIFY_TEST_TRANSACTION_OPEN");
    std::io::stdout().flush().unwrap();
    loop {
        thread::park_timeout(Duration::from_secs(60));
    }
}

#[test]
fn abrupt_process_termination_keeps_the_last_committed_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.sqlite3");
    let (source, row) = apt_editor();
    let mut db = Inventory::open(&path).unwrap();
    let mut initial = db.begin_scan().unwrap();
    initial.replace(source, &[row], 10).unwrap();
    initial.commit().unwrap();
    drop(db);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("--nocapture")
        .arg("interrupted_writer_child_holds_an_uncommitted_snapshot")
        .env("UNIFY_TEST_INTERRUPTED_WRITER_DB", &path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut output = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = output.read_line(&mut line).unwrap();
        assert!(
            bytes > 0,
            "writer child exited before opening its transaction"
        );
        if line.contains("UNIFY_TEST_TRANSACTION_OPEN") {
            break;
        }
    }

    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    drop(output);

    let db = Inventory::open(&path).unwrap();
    let recovered = db.list().unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].installations[0].last_seen, 10);
}
