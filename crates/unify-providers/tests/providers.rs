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

#[test]
fn zypper_xml_records_only_installed_packages_and_keeps_edition_arch_origin() {
    let packages = unify_providers::parse_zypper(include_str!("fixtures/zypper.xml")).unwrap();
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0].native_id, "bash");
    assert_eq!(packages[0].version.as_deref(), Some("5.2.37-20.1"));
    assert_eq!(packages[0].architecture.as_deref(), Some("x86_64"));
    assert_eq!(packages[0].origin.as_deref(), Some("(System Packages)"));
    assert_eq!(packages[1].native_id, "kernel-default");
    assert!(unify_providers::parse_zypper(
        "<search-result><solvable status=\"installed\"/></search-result>"
    )
    .is_err());
}

#[test]
fn detects_opensuse_and_sles_as_zypper_hosts() {
    assert_eq!(
        Distribution::parse("ID=\"opensuse-tumbleweed\"\n"),
        Distribution::OpenSuse
    );
    assert_eq!(Distribution::parse("ID=\"sles\"\n"), Distribution::OpenSuse);
    assert_eq!(Distribution::OpenSuse.provider(), Some(ProviderId::Zypper));
}

#[test]
fn snap_json_preserves_revision_version_and_tracking_channel() {
    let snaps = unify_providers::parse_snaps(include_str!("fixtures/snap.json")).unwrap();
    assert_eq!(snaps.len(), 2);
    assert_eq!(snaps[0].native_id, "code");
    assert_eq!(snaps[0].locator, "code@172");
    assert_eq!(snaps[0].version.as_deref(), Some("1.95.2"));
    assert_eq!(snaps[0].origin.as_deref(), Some("latest/stable"));
    assert!(unify_providers::parse_snaps("{}").is_err());
}

#[test]
fn detects_named_debian_arch_and_atomic_variants_without_aliasing_the_distribution() {
    for (os_release, expected, provider) in [
        (
            "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n",
            "linuxmint",
            ProviderId::Apt,
        ),
        ("ID=zorin\nID_LIKE=ubuntu\n", "zorin", ProviderId::Apt),
        ("ID=cachyos\nID_LIKE=arch\n", "cachyos", ProviderId::Pacman),
        ("ID=manjaro\nID_LIKE=arch\n", "manjaro", ProviderId::Pacman),
        (
            "ID=fedora\nVARIANT_ID=silverblue\n",
            "fedora_atomic",
            ProviderId::Dnf,
        ),
    ] {
        let distribution = Distribution::parse(os_release);
        assert_eq!(serde_json::to_value(distribution).unwrap(), expected);
        assert_eq!(distribution.provider(), Some(provider));
    }
}

#[test]
fn native_query_declares_each_unsupported_lifecycle_operation_explicitly() {
    use unify_core::{Operation, Provider};

    let capabilities =
        unify_providers::NativeQuery::new(ProviderId::Apt, Scope::System).capabilities();
    assert!(capabilities.discovery);
    assert_eq!(capabilities.search, Operation::Unsupported);
    assert_eq!(capabilities.information, Operation::Unsupported);
    assert_eq!(capabilities.check_updates, Operation::Unsupported);
    assert_eq!(capabilities.install, Operation::Unsupported);
    assert_eq!(capabilities.update, Operation::Unsupported);
    assert_eq!(capabilities.remove, Operation::Unsupported);
    assert_eq!(capabilities.diagnose, Operation::Unsupported);
    assert_eq!(capabilities.repair, Operation::Unsupported);
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    assert_eq!(capabilities.integrity, Operation::Unsupported);
}
