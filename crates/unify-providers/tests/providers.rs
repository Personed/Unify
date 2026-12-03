use std::{fs, os::unix::fs::symlink};
use unify_core::{Provider, ProviderId, Scope};
use unify_providers::{parse_packages, AppImages, Distribution};

#[test]
fn native_queries_preserve_versions_and_rpm_parallel_installations() {
    let apt = parse_packages(
        ProviderId::Apt,
        Scope::System,
        include_str!("fixtures/dpkg.tsv"),
    )
    .unwrap();
    assert_eq!(apt.len(), 1);
    assert_eq!(apt[0].version.as_deref(), Some("2:1.2-3"));
    assert_eq!(apt[0].locator, "editor:amd64");
    let rpm = parse_packages(
        ProviderId::Dnf,
        Scope::System,
        include_str!("fixtures/rpm.tsv"),
    )
    .unwrap();
    assert_eq!(rpm.len(), 3);
    assert_eq!(rpm[0].version.as_deref(), Some("2:1.2-3.fc44"));
    assert_ne!(rpm[1].key(), rpm[2].key());
    let pacman = parse_packages(
        ProviderId::Pacman,
        Scope::System,
        include_str!("fixtures/pacman.txt"),
    )
    .unwrap();
    assert_eq!(pacman[0].version.as_deref(), Some("1:1.2-3"));
    assert!(parse_packages(ProviderId::Apt, Scope::System, "editor\tamd64").is_err());
}

#[test]
fn flatpak_preserves_ref_and_keeps_versions_optional() {
    let apps = parse_packages(
        ProviderId::Flatpak,
        Scope::User,
        include_str!("fixtures/flatpak.tsv"),
    )
    .unwrap();
    assert_eq!(apps[0].native_id, "org.example.Editor");
    assert_eq!(apps[0].locator, "app/org.example.Editor/x86_64/stable");
    assert_eq!(apps[1].version, None);
}

#[test]
fn distribution_prefers_id_then_first_known_id_like() {
    assert_eq!(
        Distribution::parse("ID=fedora\nID_LIKE=debian\n"),
        Distribution::Fedora
    );
    assert_eq!(
        Distribution::parse("ID=custom\nID_LIKE=\"arch debian\"\n"),
        Distribution::Arch
    );
    assert_eq!(Distribution::parse("ID=unknown\n"), Distribution::Other);
}

#[test]
fn appimage_signature_ignores_symlinks_and_filename_only_matches() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("Editor.AppImage"),
        b"\x7fELF\x02\x01\x01\0AI\x02",
    )
    .unwrap();
    fs::write(root.path().join("Fake.AppImage"), b"#!/bin/sh\n").unwrap();
    symlink("Editor.AppImage", root.path().join("Alias.AppImage")).unwrap();
    let inventory = AppImages::new(vec![root.path().into()], true)
        .discover()
        .unwrap();
    assert_eq!(inventory.len(), 1);
    assert!(inventory[0].locator.ends_with("Editor.AppImage"));
}
