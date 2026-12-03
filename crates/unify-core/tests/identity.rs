use unify_core::{
    appstream_id, fallback_id, IdentityIndex, IdentityTrust, Installation, ProviderId, Scope,
};

#[test]
fn ambiguity_keeps_installation_local_until_an_exact_manifest_maps_it() {
    let mut index = IdentityIndex::default();
    index.add_package("editor", "org.example.Editor", Some("Editor"));
    index.add_package("editor", "org.example.Other", None);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    let unresolved = index.resolve(&install);
    assert_eq!(unresolved.id, fallback_id(&install));
    assert_eq!(unresolved.identity_trust, IdentityTrust::Unverified);
    index
        .load_manifest(
            r#"
[[mapping]]
provider = "apt"
scope = "system"
native_id = "editor"
appstream_id = "org.example.Editor"
"#,
        )
        .unwrap();
    let mapped = index.resolve(&install);
    assert_eq!(mapped.id, "appstream:org.example.Editor");
    assert_eq!(mapped.identity_trust, IdentityTrust::ExplicitMapping);
}

#[test]
fn appstream_package_identity_applies_to_zypper_installations() {
    let mut index = IdentityIndex::default();
    index.add_package("bash", "org.example.Shell", Some("Shell"));
    let mut install = Installation::new(ProviderId::Zypper, Scope::System, "bash", "bash.x86_64");
    install.version = Some("5.2".into());

    let application = index.resolve(&install);
    assert_eq!(application.id, "appstream:org.example.Shell");
    assert_eq!(application.name, "Shell");
    assert_eq!(
        application.evidence,
        unify_core::IdentityEvidence::AppStreamPackage
    );
    assert_eq!(application.identity_trust, IdentityTrust::CatalogMatched);
}

#[test]
fn snap_identity_uses_only_a_unique_exact_appstream_package_name() {
    let mut index = IdentityIndex::default();
    index.add_package("code", "com.visualstudio.code", Some("Visual Studio Code"));
    let snap = Installation::new(ProviderId::Snap, Scope::System, "code", "code@172");

    let mapped = index.resolve(&snap);
    assert_eq!(mapped.id, "appstream:com.visualstudio.code");
    assert_eq!(mapped.name, "Visual Studio Code");
    assert_eq!(
        mapped.evidence,
        unify_core::IdentityEvidence::AppStreamPackage
    );
    assert_eq!(mapped.identity_trust, IdentityTrust::CatalogMatched);

    let similar = Installation::new(
        ProviderId::Snap,
        Scope::System,
        "code-insiders",
        "code-insiders@173",
    );
    assert_eq!(index.resolve(&similar).id, fallback_id(&similar));

    index.add_package("code", "org.example.OtherEditor", Some("Other Editor"));
    let ambiguous = index.resolve(&snap);
    assert_eq!(ambiguous.id, fallback_id(&snap));
    assert_eq!(
        ambiguous.evidence,
        unify_core::IdentityEvidence::NativeInstallation
    );
    assert_eq!(ambiguous.identity_trust, IdentityTrust::Unverified);
}

#[test]
fn flatpak_identity_is_provider_reported_and_desktop_entry_stays_unverified() {
    let index = IdentityIndex::default();
    let flatpak = Installation::new(
        ProviderId::Flatpak,
        Scope::User,
        "org.example.Editor",
        "app/org.example.Editor/x86_64/stable",
    );
    assert_eq!(
        index.resolve(&flatpak).identity_trust,
        IdentityTrust::ProviderReported
    );

    let desktop = Installation::new(
        ProviderId::DesktopEntry,
        Scope::User,
        "/home/test/.local/share/applications/editor.desktop",
        "/home/test/.local/share/applications/editor.desktop",
    );
    assert_eq!(
        index.resolve(&desktop).identity_trust,
        IdentityTrust::Unverified
    );
}

#[test]
fn desktop_identity_uses_only_a_unique_exact_appstream_launchable() {
    let mut index = IdentityIndex::default();
    index.add_desktop_launchable(
        "org.example.Editor.desktop",
        "org.example.Editor",
        Some("Editor"),
    );
    let mut desktop = Installation::new(
        ProviderId::DesktopEntry,
        Scope::System,
        "/usr/share/applications/org.example.Editor.desktop",
        "/usr/share/applications/org.example.Editor.desktop",
    );
    desktop.desktop_entry_id = Some("org.example.Editor.desktop".into());
    let mapped = index.resolve(&desktop);
    assert_eq!(mapped.id, "appstream:org.example.Editor");
    assert_eq!(mapped.name, "Editor");
    assert_eq!(
        mapped.evidence,
        unify_core::IdentityEvidence::AppStreamLaunchable
    );
    assert_eq!(mapped.identity_trust, IdentityTrust::CatalogMatched);

    index.add_desktop_launchable(
        "org.example.Editor.desktop",
        "org.example.OtherEditor",
        Some("Other Editor"),
    );
    let ambiguous = index.resolve(&desktop);
    assert_eq!(ambiguous.id, fallback_id(&desktop));
    assert_eq!(
        ambiguous.evidence,
        unify_core::IdentityEvidence::DesktopEntry
    );
    assert_eq!(ambiguous.identity_trust, IdentityTrust::Unverified);

    let mut similar = desktop.clone();
    similar.desktop_entry_id = Some("org.example.Editor.desktop.bak".into());
    assert_eq!(index.resolve(&similar).id, fallback_id(&similar));
}

#[test]
fn ids_preserve_case_and_reject_path_syntax() {
    assert_eq!(
        appstream_id("org.example.Tool.desktop").unwrap(),
        "appstream:org.example.Tool.desktop"
    );
    assert!(appstream_id("../org.example.Tool").is_none());
    assert!(appstream_id("org.example.Tool\n").is_none());
}
