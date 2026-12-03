use unify_core::{IdentityIndex, Installation, ProviderId, Scope, Source};
use unify_inventory::Inventory;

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
        rows[1].identity_evidence,
        unify_core::IdentityEvidence::FlatpakApplicationRef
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
