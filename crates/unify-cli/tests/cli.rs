use std::{fs, process::Command};

#[test]
fn cli_merges_appstream_catalog_and_exact_appimage_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let images = temp.path().join("images");
    fs::create_dir(&images).unwrap();
    let image = images.join("Editor.AppImage");
    fs::write(&image, b"\x7fELF\x02\x01\x01\0AI\x02").unwrap();
    let manifest = temp.path().join("identity.toml");
    fs::write(&manifest, format!("[[mapping]]\nprovider = \"appimage\"\nscope = \"user\"\nnative_id = {:?}\nappstream_id = \"org.example.Editor\"\n", image.to_str().unwrap())).unwrap();
    let catalog = temp.path().join("catalog.xml");
    fs::write(&catalog, "<components><component type='desktop-application'><id>org.example.Editor</id><name>Editor &amp; Notes</name></component></components>").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_unify"))
            .arg("--db")
            .arg(temp.path().join("inventory.sqlite3"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };
    let output = run(&[
        "scan",
        "--appimage-dir",
        images.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--appstream",
        catalog.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "status: {}; stdout: {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(&["info", "appstream:org.example.Editor"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let app: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(app["application"]["name"], "Editor & Notes");
    assert_eq!(
        app["installations"][0]["installation"]["source"]["provider"],
        "appimage"
    );
    assert!(run(&["list"]).status.success());
    assert!(!run(&["info", "appstream:org.example.Missing"])
        .status
        .success());
}

#[test]
fn scan_failure_does_not_drop_last_appimage_observation() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("inventory.sqlite3");
    let image = temp.path().join("Kept.AppImage");
    fs::write(&image, b"\x7fELF\x02\x01\x01\0AI\x02").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_unify"))
            .arg("--db")
            .arg(&db)
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        run(&["scan", "--appimage-dir", temp.path().to_str().unwrap()])
            .status
            .success()
    );
    let failed = run(&[
        "scan",
        "--appimage-dir",
        temp.path().join("missing").to_str().unwrap(),
    ]);
    assert_eq!(failed.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    let image_source = report["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"]["provider"] == "appimage")
        .unwrap();
    assert_eq!(image_source["status"], "failed");
    assert!(image_source["last_success"].is_number());
    let list: serde_json::Value = serde_json::from_slice(&run(&["list"]).stdout).unwrap();
    assert!(list
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["application"]["name"] == "Kept"));
}

#[test]
fn search_finds_installed_applications_by_case_insensitive_name() {
    let temp = tempfile::tempdir().unwrap();
    let images = temp.path().join("images");
    fs::create_dir(&images).unwrap();
    fs::write(
        images.join("CodeEditor.AppImage"),
        b"\x7fELF\x02\x01\x01\0AI\x02",
    )
    .unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_unify"))
            .arg("--db")
            .arg(temp.path().join("inventory.sqlite3"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["scan", "--appimage-dir", images.to_str().unwrap()])
        .status
        .success());

    let output = run(&["search", "editor"]);
    assert!(output.status.success());
    let results: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(results.as_array().unwrap().len(), 1);
    assert_eq!(results[0]["application"]["name"], "CodeEditor");
}

#[test]
fn providers_command_reports_read_only_capabilities_as_structured_data() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_unify"))
        .arg("--db")
        .arg(temp.path().join("inventory.sqlite3"))
        .arg("--json")
        .arg("providers")
        .output()
        .unwrap();
    assert!(output.status.success());
    let providers: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let apt = providers
        .as_array()
        .unwrap()
        .iter()
        .find(|provider| provider["provider"] == "apt")
        .unwrap();
    assert!(apt["executable_installed"].is_boolean());
    assert_eq!(apt["capabilities"]["discovery"], true);
    assert_eq!(apt["capabilities"]["search"], "unsupported");
    assert_eq!(apt["capabilities"]["check_updates"], "unsupported");
    assert_eq!(apt["capabilities"]["install"], "unsupported");
    assert_eq!(apt["capabilities"]["update"], "unsupported");
    assert_eq!(apt["capabilities"]["remove"], "unsupported");
    assert_eq!(apt["capabilities"]["diagnose"], "unsupported");
    assert_eq!(apt["capabilities"]["repair"], "unsupported");
    assert_eq!(apt["capabilities"]["rollback"], "unsupported");
    assert_eq!(apt["capabilities"]["integrity"], "unsupported");
    assert_eq!(apt["capabilities"]["update_semantics"], "unsupported");
}

#[test]
fn providers_text_displays_the_full_capability_contract() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_unify"))
        .arg("--db")
        .arg(temp.path().join("inventory.sqlite3"))
        .arg("providers")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for field in [
        "discovery=",
        "search=",
        "info=",
        "check_updates=",
        "install=",
        "update=",
        "remove=",
        "diagnose=",
        "repair=",
        "rollback=",
        "integrity=",
        "update_semantics=",
    ] {
        assert!(
            text.contains(field),
            "missing {field} from providers output"
        );
    }
}

#[test]
fn doctor_reports_real_sqlite_integrity_and_inventory_counts() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_unify"))
        .arg("--db")
        .arg(temp.path().join("inventory.sqlite3"))
        .arg("--json")
        .arg("doctor")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["integrity_check"], serde_json::json!(["ok"]));
    assert_eq!(report["source_count"], 0);
    assert_eq!(report["installation_count"], 0);
    assert!(report["page_count"].as_u64().unwrap() > 0);
    assert!(report["page_size"].as_u64().unwrap() > 0);
}
