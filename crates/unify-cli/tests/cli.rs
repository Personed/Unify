use std::{fs, process::Command};

fn isolated_unify(temp: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_unify"));
    command
        .env("HOME", temp.path().join("home"))
        .env("XDG_DATA_HOME", temp.path().join("xdg-data"))
        .env("XDG_DATA_DIRS", temp.path().join("xdg-system"));
    command
}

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
        isolated_unify(&temp)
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
        isolated_unify(&temp)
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
        isolated_unify(&temp)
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
    let output = isolated_unify(&temp)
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
    let output = isolated_unify(&temp)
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
    let output = isolated_unify(&temp)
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
    assert_eq!(report["schema_version"], 2);
    assert_eq!(report["integrity_check"], serde_json::json!(["ok"]));
    assert_eq!(report["source_count"], 0);
    assert_eq!(report["installation_count"], 0);
    assert!(report["page_count"].as_u64().unwrap() > 0);
    assert!(report["page_size"].as_u64().unwrap() > 0);
}

#[test]
fn scan_records_desktop_entries_without_executing_exec() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let data_home = temp.path().join("xdg-data");
    let user_apps = data_home.join("applications");
    let system_data = temp.path().join("system-data");
    let system_apps = system_data.join("applications");
    let images = temp.path().join("images");
    for path in [&home, &user_apps, &system_apps, &images] {
        fs::create_dir_all(path).unwrap();
    }

    let marker = temp.path().join("exec-was-run");
    fs::write(
        user_apps.join("org.example.Manual.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Manual Editor\nExec=/usr/bin/touch {}\n",
            marker.display()
        ),
    )
    .unwrap();
    fs::write(
        system_apps.join("org.example.System.desktop"),
        "[Desktop Entry]\nType=Application\nName=System Utility\nExec=/bin/false\n",
    )
    .unwrap();
    let catalog = temp.path().join("catalog.xml");
    fs::write(
        &catalog,
        "<components><component type='desktop-application'><id>org.example.CanonicalManual</id><name>Manual Editor</name><launchable type='desktop-id'>org.example.Manual.desktop</launchable></component></components>",
    )
    .unwrap();

    let database = temp.path().join("inventory.sqlite3");
    let output = isolated_unify(&temp)
        .arg("--db")
        .arg(&database)
        .arg("--json")
        .arg("scan")
        .arg("--appstream")
        .arg(&catalog)
        .arg("--appimage-dir")
        .arg(&images)
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_DATA_DIRS", &system_data)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "status: {}; stdout: {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let listed = isolated_unify(&temp)
        .arg("--db")
        .arg(&database)
        .arg("--json")
        .arg("list")
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(listed.status.success());
    let apps: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let app = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["application"]["name"] == "Manual Editor")
        .unwrap();
    assert_eq!(
        app["installations"][0]["identity_evidence"],
        "app_stream_launchable"
    );
    assert_eq!(app["installations"][0]["identity_trust"], "catalog_matched");
    assert_eq!(
        app["application"]["id"],
        "appstream:org.example.CanonicalManual"
    );
    assert_eq!(
        app["installations"][0]["installation"]["source"],
        serde_json::json!({"provider": "desktop_entry", "scope": "user"})
    );
    assert_eq!(
        app["installations"][0]["installation"]["display_name"],
        "Manual Editor"
    );
    assert!(
        !marker.exists(),
        "Exec must never be executed during discovery"
    );
    let system_app = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["application"]["name"] == "System Utility")
        .unwrap();
    assert_eq!(
        system_app["installations"][0]["installation"]["source"],
        serde_json::json!({"provider": "desktop_entry", "scope": "system"})
    );
    assert_eq!(
        system_app["installations"][0]["identity_trust"],
        "unverified"
    );

    let info = isolated_unify(&temp)
        .arg("--db")
        .arg(&database)
        .arg("info")
        .arg(app["application"]["id"].as_str().unwrap())
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(info.status.success());
    assert!(
        String::from_utf8_lossy(&info.stdout).contains("confiança da identidade catalog_matched")
    );
}
