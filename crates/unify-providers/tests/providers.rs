use std::{fs, os::unix::fs::symlink};
use unify_core::{
    IdentityEvidence, IdentityIndex, Installation, Provider, ProviderId, Scope, Source,
};
use unify_providers::{
    native_capabilities_for_compatibility, native_write_compatibility, parse_packages,
    AppImageDiscoveryLimits, AppImages, DesktopDiscoveryLimits, DesktopEntries, Distribution,
    NativeWriteCompatibility,
};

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
    assert_eq!(apps[0].architecture.as_deref(), Some("x86_64"));
    assert_eq!(apps[0].origin.as_deref(), Some("flathub"));
    assert_eq!(apps[0].source.scope, Scope::User);
    assert_eq!(apps[1].architecture.as_deref(), Some("aarch64"));
    assert_eq!(apps[1].origin.as_deref(), Some("local"));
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
fn image_based_fedora_blocks_traditional_native_writes_and_ambiguity_stays_unknown() {
    let bootc_fixture = include_str!("fixtures/fedora-bootc-os-release");
    assert_eq!(
        native_write_compatibility(bootc_fixture, true),
        NativeWriteCompatibility::BlockedImmutable
    );
    assert_eq!(
        native_write_compatibility(bootc_fixture, false),
        NativeWriteCompatibility::Unknown
    );
    assert_eq!(
        native_write_compatibility(
            "ID=fedora
VARIANT_ID=bootc
",
            false
        ),
        NativeWriteCompatibility::BlockedImmutable
    );
    assert_eq!(
        native_write_compatibility(
            "ID=fedora
VARIANT_ID=silverblue
",
            false
        ),
        NativeWriteCompatibility::BlockedImmutable
    );
    assert_eq!(
        native_write_compatibility(
            "ID=fedora
VARIANT_ID=workstation
",
            false
        ),
        NativeWriteCompatibility::Traditional
    );
    assert_eq!(
        native_write_compatibility(
            "ID=fedora
VARIANT_ID=cloud
",
            false
        ),
        NativeWriteCompatibility::Traditional
    );
    assert_eq!(
        native_write_compatibility(
            "ID=linuxmint
ID_LIKE=ubuntu
",
            false
        ),
        NativeWriteCompatibility::Unknown
    );
    assert_eq!(
        native_write_compatibility(
            "ID=opensuse-microos
",
            false
        ),
        NativeWriteCompatibility::BlockedImmutable
    );
}

#[test]
fn capabilities_explain_blocked_or_unknown_native_write_models() {
    let blocked = native_capabilities_for_compatibility(
        ProviderId::Dnf,
        NativeWriteCompatibility::BlockedImmutable,
    );
    assert!(blocked
        .write_operations_note
        .as_deref()
        .unwrap()
        .contains("imutável"));
    let unknown =
        native_capabilities_for_compatibility(ProviderId::Dnf, NativeWriteCompatibility::Unknown);
    assert!(unknown
        .write_operations_note
        .as_deref()
        .unwrap()
        .contains("não assume"));
    let traditional = native_capabilities_for_compatibility(
        ProviderId::Dnf,
        NativeWriteCompatibility::Traditional,
    );
    assert!(traditional
        .write_operations_note
        .as_deref()
        .unwrap()
        .contains("DNF/RPM"));
    assert_eq!(blocked.install, unify_core::Operation::Unsupported);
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
fn pacman_sync_catalog_is_distinct_from_installed_inventory_and_plans_native_effects() {
    let info =
        unify_providers::pacman::parse_sync_info(include_str!("fixtures/pacman-si-bash.txt"))
            .unwrap();
    assert_eq!(info.repository, "core");
    assert_eq!(info.architecture, "x86_64");
    assert!(info.depends_on.contains(&"libreadline.so=8-64".into()));
    let search = unify_providers::pacman::parse_sync_search(
        "core/bash 5.3.20-1 [installed]\n    shell\nextra/argbash 2.11.0-1\n    generator\n",
    )
    .unwrap();
    assert!(search[0].installed);
    assert!(!search[1].installed);
    let mut target = Installation::new(ProviderId::Pacman, Scope::System, "bash", "bash");
    target.version = Some("5.3.19-1".into());
    let plan = unify_providers::pacman::build_package_plan(
        &info,
        unify_core::OperationAction::Update,
        target,
        100,
        unify_providers::pacman::SyncDatabaseState::Current {
            oldest_age_secs: 10,
        },
    )
    .unwrap();
    assert_eq!(plan.to_version.as_deref(), Some("5.3.20-1"));
    assert!(plan
        .effects
        .iter()
        .any(|effect| effect.kind == "pacman_dependency"));
    assert!(plan
        .effects
        .iter()
        .any(|effect| effect.kind == "pacman_system_consistency"));
    assert!(matches!(
        unify_providers::pacman::build_full_system_upgrade_plan(
            100,
            unify_providers::pacman::SyncDatabaseState::Missing
        ),
        Err(unify_providers::pacman::PacmanPlanError::MissingSyncDatabase)
    ));
    let full = unify_providers::pacman::build_full_system_upgrade_plan(
        100,
        unify_providers::pacman::SyncDatabaseState::Current { oldest_age_secs: 1 },
    )
    .unwrap();
    assert!(full
        .effects
        .iter()
        .any(|effect| effect.kind == "pacman_full_system_upgrade"));
}

#[test]
fn pacman_sync_database_age_distinguishes_missing_current_and_stale() {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        unify_providers::pacman::sync_database_state(dir.path(), 1_000, 60).unwrap(),
        unify_providers::pacman::SyncDatabaseState::Missing
    );
    let db = dir.path().join("core.db");
    std::fs::write(&db, b"db").unwrap();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(matches!(
        unify_providers::pacman::sync_database_state(dir.path(), now, 86_400).unwrap(),
        unify_providers::pacman::SyncDatabaseState::Current { .. }
    ));
    let times =
        std::fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(100));
    std::fs::File::options()
        .write(true)
        .open(&db)
        .unwrap()
        .set_times(times)
        .unwrap();
    assert!(matches!(
        unify_providers::pacman::sync_database_state(dir.path(), now, 60).unwrap(),
        unify_providers::pacman::SyncDatabaseState::Stale {
            oldest_age_secs: 100
        }
    ));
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
    assert_eq!(snaps.len(), 3);
    assert_eq!(snaps[0].native_id, "code");
    assert_eq!(snaps[0].locator, "code@172");
    assert_eq!(snaps[0].version.as_deref(), Some("1.95.2"));
    assert_eq!(snaps[0].origin.as_deref(), Some("latest/stable"));
    assert_eq!(snaps[2].origin.as_deref(), Some("local"));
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
fn apt_lifecycle_capabilities_are_explicit_by_compatibility_model() {
    use unify_core::{Operation, UpdateSemantics};

    let capabilities = unify_providers::native_capabilities_for_compatibility(
        ProviderId::Apt,
        unify_providers::NativeWriteCompatibility::Traditional,
    );
    assert!(capabilities.discovery);
    assert_eq!(capabilities.search, Operation::Unprivileged);
    assert_eq!(capabilities.information, Operation::Unprivileged);
    assert_eq!(capabilities.check_updates, Operation::Unsupported);
    assert_eq!(capabilities.install, Operation::RequiresAuthorization);
    assert_eq!(capabilities.update, Operation::RequiresAuthorization);
    assert_eq!(capabilities.remove, Operation::RequiresAuthorization);
    assert_eq!(capabilities.diagnose, Operation::Unprivileged);
    assert_eq!(capabilities.repair, Operation::Unsupported);
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    assert_eq!(capabilities.integrity, Operation::Unsupported);
    assert_eq!(
        capabilities.update_semantics,
        UpdateSemantics::Transactional
    );

    for compatibility in [
        unify_providers::NativeWriteCompatibility::BlockedImmutable,
        unify_providers::NativeWriteCompatibility::Unknown,
    ] {
        let capabilities =
            unify_providers::native_capabilities_for_compatibility(ProviderId::Apt, compatibility);
        assert_eq!(capabilities.install, Operation::Unsupported);
        assert_eq!(capabilities.update, Operation::Unsupported);
        assert_eq!(capabilities.remove, Operation::Unsupported);
    }
}

#[test]
fn pacman_lifecycle_capabilities_require_authorization_without_rollback_promise() {
    use unify_core::{Operation, UpdateSemantics};
    let capabilities = unify_providers::native_capabilities_for_compatibility(
        ProviderId::Pacman,
        unify_providers::NativeWriteCompatibility::Traditional,
    );
    assert_eq!(capabilities.install, Operation::RequiresAuthorization);
    assert_eq!(capabilities.update, Operation::RequiresAuthorization);
    assert_eq!(capabilities.remove, Operation::RequiresAuthorization);
    assert_eq!(
        capabilities.update_semantics,
        UpdateSemantics::Transactional
    );
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    assert!(capabilities
        .write_operations_note
        .as_deref()
        .unwrap()
        .contains("não há rollback"));
}

#[test]
fn flatpak_lifecycle_capabilities_distinguish_scoped_authorization_without_rollback() {
    use unify_core::{Operation, UpdateSemantics};
    let capabilities = unify_providers::native_capabilities_for_compatibility(
        ProviderId::Flatpak,
        unify_providers::NativeWriteCompatibility::Traditional,
    );
    assert_eq!(capabilities.install, Operation::RequiresAuthorization);
    assert_eq!(capabilities.update, Operation::RequiresAuthorization);
    assert_eq!(capabilities.remove, Operation::RequiresAuthorization);
    assert_eq!(capabilities.search, Operation::Unprivileged);
    assert_eq!(capabilities.information, Operation::Unprivileged);
    assert_eq!(
        capabilities.update_semantics,
        UpdateSemantics::Transactional
    );
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    let note = capabilities.write_operations_note.as_deref().unwrap();
    assert!(note.contains("escopos user/system"));
    assert!(note.contains("não há rollback"));
}

#[test]
fn desktop_entries_discover_safe_local_installs_without_resolving_exec_fields() {
    let root = tempfile::tempdir().unwrap();
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/desktop-entry");
    let fixture = fixtures.join("valid.desktop");
    fs::copy(&fixture, root.path().join("Editor.desktop")).unwrap();
    fs::copy(&fixture, root.path().join("Editor-copy.desktop")).unwrap();
    fs::create_dir(root.path().join("nested")).unwrap();
    fs::copy(&fixture, root.path().join("nested/Deep.desktop")).unwrap();
    fs::copy(
        fixtures.join("hidden.desktop"),
        root.path().join("Hidden.desktop"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("nodisplay.desktop"),
        root.path().join("NoDisplay.desktop"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("malformed.desktop"),
        root.path().join("Malformed.desktop"),
    )
    .unwrap();
    symlink("Editor.desktop", root.path().join("Symlink.desktop")).unwrap();
    let external = tempfile::tempdir().unwrap();
    fs::copy(&fixture, external.path().join("External.desktop")).unwrap();
    symlink(external.path(), root.path().join("LinkedDirectory")).unwrap();

    let mut oversized =
        b"[Desktop Entry]\nType=Application\nName=Oversized\nExec=never-run\n#".to_vec();
    oversized.resize(1024 * 1024 + 1, b'x');
    fs::write(root.path().join("Oversized.desktop"), oversized).unwrap();

    let source = Source::new(ProviderId::DesktopEntry, Scope::User);
    let provider = DesktopEntries::new(source, vec![root.path().to_path_buf()]);
    assert_eq!(provider.source(), source);
    assert_eq!(
        serde_json::to_value(source.provider).unwrap(),
        "desktop_entry"
    );
    let installations = provider.discover().unwrap();
    assert_eq!(installations.len(), 3);
    assert!(installations
        .iter()
        .all(|installation| installation.display_name.as_deref() == Some("Code Editor")));
    assert!(installations.iter().all(|installation| {
        installation
            .path
            .as_deref()
            .is_some_and(|path| path.is_absolute())
            && installation.native_id == installation.path.as_ref().unwrap().to_str().unwrap()
            && installation.locator == installation.native_id
    }));
    let desktop_ids: std::collections::BTreeSet<_> = installations
        .iter()
        .filter_map(|installation| installation.desktop_entry_id.as_deref())
        .collect();
    assert_eq!(
        desktop_ids,
        [
            "Editor-copy.desktop",
            "Editor.desktop",
            "nested-Deep.desktop"
        ]
        .into_iter()
        .collect()
    );
    assert_ne!(installations[0].native_id, installations[1].native_id);

    let index = IdentityIndex::default();
    let applications = installations
        .iter()
        .map(|installation| index.resolve(installation))
        .collect::<Vec<_>>();
    assert!(applications
        .iter()
        .all(|application| application.evidence == IdentityEvidence::DesktopEntry));
    assert!(applications
        .iter()
        .all(|application| application.name == "Code Editor"));
    assert_ne!(applications[0].id, applications[1].id);
}

#[test]
fn manual_discovery_limits_are_enforced_without_executing_desktop_exec() {
    let root = tempfile::tempdir().unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/desktop-entry/valid.desktop");
    fs::create_dir_all(root.path().join("one/two/three")).unwrap();
    fs::copy(&fixture, root.path().join("one/two/three/Deep.desktop")).unwrap();
    fs::copy(&fixture, root.path().join("Root.desktop")).unwrap();
    let source = Source::new(ProviderId::DesktopEntry, Scope::User);
    let mut limits = DesktopDiscoveryLimits {
        max_depth: 2,
        ..DesktopDiscoveryLimits::default()
    };
    let provider = DesktopEntries::with_limits(source, vec![root.path().to_path_buf()], limits);
    let error = provider.discover().unwrap_err().to_string();
    assert!(error.contains("profundidade"), "{error}");

    limits.max_depth = 3;
    let provider = DesktopEntries::with_limits(source, vec![root.path().to_path_buf()], limits);
    let entries = provider.discover().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        provider.capabilities().remove,
        unify_core::Operation::Unsupported
    );

    let zero_roots = DesktopEntries::with_limits(
        source,
        vec![root.path().to_path_buf()],
        DesktopDiscoveryLimits {
            max_roots: 0,
            ..DesktopDiscoveryLimits::default()
        },
    );
    assert!(zero_roots
        .discover()
        .unwrap_err()
        .to_string()
        .contains("raízes"));
}

#[test]
fn appimage_discovery_limits_are_enforced_and_lifecycle_is_scoped() {
    let root = tempfile::tempdir().unwrap();
    for name in ["One.AppImage", "Two.AppImage"] {
        fs::write(root.path().join(name), b"ELF AI").unwrap();
    }
    let inventory = AppImages::new(vec![root.path().into()], true)
        .discover()
        .unwrap();
    assert_eq!(inventory.len(), 2);
    let capabilities = AppImages::new(vec![root.path().into()], true).capabilities();
    assert_eq!(
        capabilities.install,
        unify_core::Operation::RequiresAuthorization
    );
    assert_eq!(
        capabilities.remove,
        unify_core::Operation::RequiresAuthorization
    );
    assert_eq!(
        capabilities.update,
        unify_core::Operation::RequiresAuthorization
    );
    assert!(capabilities
        .write_operations_note
        .as_deref()
        .unwrap_or_default()
        .contains("posse verificável"));

    let limited = AppImages::with_limits(
        vec![root.path().into()],
        true,
        AppImageDiscoveryLimits {
            max_candidates: 1,
            ..AppImageDiscoveryLimits::default()
        },
    );
    assert!(limited
        .discover()
        .unwrap_err()
        .to_string()
        .contains("candidatos"));
    let byte_limited = AppImages::with_limits(
        vec![root.path().into()],
        true,
        AppImageDiscoveryLimits {
            max_probe_bytes: 0,
            ..AppImageDiscoveryLimits::default()
        },
    );
    assert!(byte_limited
        .discover()
        .unwrap_err()
        .to_string()
        .contains("bytes"));
    let root_limited = AppImages::with_limits(
        vec![root.path().into()],
        true,
        AppImageDiscoveryLimits {
            max_roots: 0,
            ..AppImageDiscoveryLimits::default()
        },
    );
    assert!(root_limited
        .discover()
        .unwrap_err()
        .to_string()
        .contains("raízes"));

    let linked_root = root.path().join("linked-root");
    symlink(root.path(), &linked_root).unwrap();
    assert!(AppImages::new(vec![linked_root], true)
        .discover()
        .unwrap_err()
        .to_string()
        .contains("diretório real"));
}

#[test]
fn old_serialized_installations_deserialize_without_a_display_name() {
    let installation = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let mut serialized = serde_json::to_value(installation).unwrap();
    assert!(!serialized.as_object().unwrap().contains_key("display_name"));
    assert!(!serialized
        .as_object()
        .unwrap()
        .contains_key("desktop_entry_id"));
    serialized.as_object_mut().unwrap().remove("display_name");
    let deserialized: Installation = serde_json::from_value(serialized).unwrap();
    assert_eq!(deserialized.display_name, None);
}

#[test]
fn dnf_lifecycle_capabilities_are_explicit_by_compatibility_model() {
    use unify_core::{Operation, UpdateSemantics};

    let capabilities = unify_providers::native_capabilities_for_compatibility(
        ProviderId::Dnf,
        unify_providers::NativeWriteCompatibility::Traditional,
    );
    assert!(capabilities.discovery);
    assert_eq!(capabilities.search, Operation::Unprivileged);
    assert_eq!(capabilities.information, Operation::Unprivileged);
    assert_eq!(capabilities.install, Operation::RequiresAuthorization);
    assert_eq!(capabilities.update, Operation::RequiresAuthorization);
    assert_eq!(capabilities.remove, Operation::RequiresAuthorization);
    assert_eq!(capabilities.diagnose, Operation::Unprivileged);
    assert_eq!(capabilities.repair, Operation::Unsupported);
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    assert_eq!(
        capabilities.update_semantics,
        UpdateSemantics::Transactional
    );

    for compatibility in [
        unify_providers::NativeWriteCompatibility::BlockedImmutable,
        unify_providers::NativeWriteCompatibility::Unknown,
    ] {
        let capabilities =
            unify_providers::native_capabilities_for_compatibility(ProviderId::Dnf, compatibility);
        assert_eq!(capabilities.install, Operation::Unsupported);
        assert_eq!(capabilities.update, Operation::Unsupported);
        assert_eq!(capabilities.remove, Operation::Unsupported);
    }
}

#[test]
fn zypper_lifecycle_capabilities_are_explicit_by_compatibility_model() {
    use unify_core::{Operation, UpdateSemantics};

    let capabilities = unify_providers::native_capabilities_for_compatibility(
        ProviderId::Zypper,
        unify_providers::NativeWriteCompatibility::Traditional,
    );
    assert_eq!(capabilities.search, Operation::Unprivileged);
    assert_eq!(capabilities.information, Operation::Unprivileged);
    assert_eq!(capabilities.install, Operation::RequiresAuthorization);
    assert_eq!(capabilities.update, Operation::RequiresAuthorization);
    assert_eq!(capabilities.remove, Operation::RequiresAuthorization);
    assert_eq!(capabilities.diagnose, Operation::Unprivileged);
    assert_eq!(capabilities.repair, Operation::Unsupported);
    assert_eq!(capabilities.rollback, Operation::Unsupported);
    assert_eq!(
        capabilities.update_semantics,
        UpdateSemantics::Transactional
    );

    for compatibility in [
        unify_providers::NativeWriteCompatibility::BlockedImmutable,
        unify_providers::NativeWriteCompatibility::Unknown,
    ] {
        let capabilities = unify_providers::native_capabilities_for_compatibility(
            ProviderId::Zypper,
            compatibility,
        );
        assert_eq!(capabilities.install, Operation::Unsupported);
        assert_eq!(capabilities.update, Operation::Unsupported);
        assert_eq!(capabilities.remove, Operation::Unsupported);
    }
}
