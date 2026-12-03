use unify_core::{appstream_id, fallback_id, IdentityIndex, Installation, ProviderId, Scope};

#[test]
fn ambiguity_keeps_installation_local_until_an_exact_manifest_maps_it() {
    let mut index = IdentityIndex::default();
    index.add_package("editor", "org.example.Editor", Some("Editor"));
    index.add_package("editor", "org.example.Other", None);
    let install = Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
    assert_eq!(index.resolve(&install).id, fallback_id(&install));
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
    assert_eq!(index.resolve(&install).id, "appstream:org.example.Editor");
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
