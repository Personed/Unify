use std::{
    fs,
    process::{Command, Stdio},
};

fn isolated_unify(temp: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_unify"));
    command
        .env("HOME", temp.path().join("home"))
        .env("XDG_DATA_HOME", temp.path().join("xdg-data"))
        .env("XDG_DATA_DIRS", temp.path().join("xdg-system"));
    command
}

fn assert_scan_success_or_only_host_snap_failure(output: &std::process::Output) {
    if output.status.success() {
        return;
    }
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "partial_failure");
    let errors = report["errors"].as_array().unwrap();
    assert!(!errors.is_empty());
    for error in errors {
        assert_eq!(error["source"]["provider"], "snap");
    }
}

fn assert_matches_json_contract(value: &serde_json::Value) {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/json/unify-cli-response.schema.json"
    ))
    .unwrap();
    if let Err(error) = jsonschema::validate(&schema, value) {
        panic!("JSON contract violation: {error}");
    }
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
    assert_scan_success_or_only_host_snap_failure(&output);
    let output = run(&["info", "appstream:org.example.Editor"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let app: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&app);
    assert_eq!(app["data"]["application"]["name"], "Editor & Notes");
    assert_eq!(
        app["data"]["installations"][0]["installation"]["source"]["provider"],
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
    assert_scan_success_or_only_host_snap_failure(&run(&[
        "scan",
        "--appimage-dir",
        temp.path().to_str().unwrap(),
    ]));
    let failed = run(&[
        "scan",
        "--appimage-dir",
        temp.path().join("missing").to_str().unwrap(),
    ]);
    assert_eq!(failed.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_matches_json_contract(&report);
    let image_source = report["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"]["provider"] == "appimage")
        .unwrap();
    assert_eq!(image_source["status"], "failed");
    assert!(image_source["last_success"].is_number());
    let list: serde_json::Value = serde_json::from_slice(&run(&["list"]).stdout).unwrap();
    assert!(list["data"]["applications"]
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
    assert_scan_success_or_only_host_snap_failure(&run(&[
        "scan",
        "--appimage-dir",
        images.to_str().unwrap(),
    ]));

    let output = run(&["search", "codeeditor"]);
    assert!(output.status.success());
    let results: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&results);
    let applications = results["data"]["applications"].as_array().unwrap();
    assert_eq!(applications.len(), 1);
    assert_eq!(applications[0]["application"]["name"], "CodeEditor");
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
    assert_matches_json_contract(&providers);
    assert_eq!(providers["contract"]["name"], "unify.cli");
    assert_eq!(providers["contract"]["version"], 1);
    assert_eq!(providers["command"], "providers");
    assert_eq!(providers["status"], "ok");
    assert_eq!(providers["errors"], serde_json::json!([]));
    let rows = providers["data"]["providers"].as_array().unwrap();
    let apt = rows
        .iter()
        .find(|provider| provider["source"]["provider"] == "apt")
        .unwrap();
    assert_eq!(apt["source"]["scope"], "system");
    assert!(matches!(
        apt["availability"]["state"].as_str().unwrap(),
        "unknown" | "tool_missing"
    ));
    assert_eq!(apt["backend"]["executable"], "/usr/bin/dpkg-query");
    assert_eq!(apt["capabilities"]["discovery"], true);
    let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let apt_host = os_release.contains("ID=ubuntu") || os_release.contains("ID=debian");
    let write = if apt_host {
        "requires_authorization"
    } else {
        "unsupported"
    };
    let read = if apt_host {
        "unprivileged"
    } else {
        "unsupported"
    };
    let semantics = if apt_host {
        "transactional"
    } else {
        "unsupported"
    };
    assert_eq!(apt["capabilities"]["search"], read);
    assert_eq!(apt["capabilities"]["check_updates"], "unsupported");
    assert_eq!(apt["capabilities"]["install"], write);
    assert_eq!(apt["capabilities"]["update"], write);
    assert_eq!(apt["capabilities"]["remove"], write);
    assert_eq!(apt["capabilities"]["diagnose"], read);
    assert_eq!(apt["capabilities"]["repair"], "unsupported");
    assert_eq!(apt["capabilities"]["rollback"], "unsupported");
    assert_eq!(apt["capabilities"]["integrity"], "unsupported");
    assert_eq!(apt["capabilities"]["update_semantics"], semantics);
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
    assert_matches_json_contract(&report);
    assert_eq!(report["data"]["schema_version"], 3);
    assert_eq!(report["data"]["integrity_check"], serde_json::json!(["ok"]));
    assert_eq!(report["data"]["source_count"], 0);
    assert_eq!(report["data"]["installation_count"], 0);
    assert!(report["data"]["page_count"].as_u64().unwrap() > 0);
    assert!(report["data"]["page_size"].as_u64().unwrap() > 0);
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
    assert_scan_success_or_only_host_snap_failure(&output);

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
    let app_rows = apps["data"]["applications"].as_array().unwrap();
    let app = app_rows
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
    let system_app = app_rows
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

#[test]
fn fatal_json_errors_use_the_versioned_envelope_and_documented_exit_codes() {
    let temp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        isolated_unify(&temp)
            .arg("--db")
            .arg(temp.path().join("inventory.sqlite3"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };

    let missing = run(&["info", "appstream:org.example.Missing"]);
    assert_eq!(missing.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(envelope["contract"]["name"], "unify.cli");
    assert_eq!(envelope["contract"]["version"], 1);
    assert_eq!(envelope["command"], "info");
    assert_eq!(envelope["status"], "failed");
    assert!(envelope["data"].is_null());
    assert_eq!(envelope["errors"][0]["code"], "not_found");
    assert_eq!(envelope["errors"][0]["retryable"], false);
    assert!(missing.stderr.is_empty());

    let invalid = run(&["search", "   "]);
    assert_eq!(invalid.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(envelope["status"], "failed");
    assert_eq!(envelope["errors"][0]["code"], "invalid_usage");
}

#[test]
fn contract_examples_keep_the_versioned_envelope_and_distinct_states() {
    for (command, example) in [
        (
            "scan",
            include_str!("../../../contracts/examples/scan-partial-failure.json"),
        ),
        (
            "providers",
            include_str!("../../../contracts/examples/providers.json"),
        ),
        (
            "providers",
            include_str!("../../../contracts/examples/providers-immutable-ambiguous.json"),
        ),
        (
            "info",
            include_str!("../../../contracts/examples/info-flatpak.json"),
        ),
        (
            "info",
            include_str!("../../../contracts/examples/fatal-error.json"),
        ),
    ] {
        let value: serde_json::Value = serde_json::from_str(example).unwrap();
        assert_eq!(value["contract"]["name"], "unify.cli");
        assert_eq!(value["contract"]["version"], 1);
        assert_eq!(value["command"], command);
        assert!(matches!(
            value["status"].as_str().unwrap(),
            "ok" | "partial_failure" | "failed"
        ));
        assert!(value.as_object().unwrap().contains_key("data"));
        assert!(value["errors"].is_array());
        assert_matches_json_contract(&value);
    }

    let scan: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/examples/scan-partial-failure.json"
    ))
    .unwrap();
    assert_eq!(scan["errors"][0]["code"], "provider_service_unavailable");
    let unavailable = scan["data"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["status"] == "unavailable")
        .unwrap();
    assert_eq!(unavailable["availability"]["state"], "tool_missing");

    let info: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/examples/info-flatpak.json"
    ))
    .unwrap();
    let installation = &info["data"]["installations"][0]["installation"];
    assert_eq!(installation["source"]["scope"], "user");
    assert_eq!(
        installation["locator"],
        "app/org.example.Editor/x86_64/stable"
    );
    assert_eq!(installation["architecture"], "x86_64");
    assert_eq!(installation["origin"], "flathub");
}

#[test]
fn contract_compatibility_ignores_additive_fields_but_rejects_version_or_shape_breaks() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/json/unify-cli-response.schema.json"
    ))
    .unwrap();
    let mut example: serde_json::Value =
        serde_json::from_str(include_str!("../../../contracts/examples/providers.json")).unwrap();

    example["consumer_extension"] = serde_json::json!({"future": true});
    example["data"]["providers"][0]["future_field"] = serde_json::json!(true);
    assert!(
        jsonschema::is_valid(&schema, &example),
        "additive optional fields must remain compatible"
    );

    let mut wrong_version = example.clone();
    wrong_version["contract"]["version"] = serde_json::json!(2);
    assert!(!jsonschema::is_valid(&schema, &wrong_version));

    let mut wrong_shape = example;
    wrong_shape["data"]["providers"][0]
        .as_object_mut()
        .unwrap()
        .remove("capabilities");
    assert!(!jsonschema::is_valid(&schema, &wrong_shape));
}

#[test]
fn watch_coalesces_removal_and_reconciles_without_losing_snapshot_contract() {
    let temp = tempfile::tempdir().unwrap();
    let images = temp.path().join("images");
    fs::create_dir(&images).unwrap();
    let image = images.join("Watched.AppImage");
    fs::write(&image, b"\x7fELF\x02\x01\x01\0AI\x02").unwrap();
    let db = temp.path().join("inventory.sqlite3");
    let mut command = isolated_unify(&temp);
    command
        .arg("--db")
        .arg(&db)
        .arg("--json")
        .arg("watch")
        .arg("--appimage-dir")
        .arg(images.to_str().unwrap())
        .arg("--poll-interval-ms")
        .arg("100")
        .arg("--debounce-ms")
        .arg("100")
        .arg("--max-batch-events")
        .arg("2")
        .arg("--max-cycles")
        .arg("20");
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command.spawn().unwrap();
    // Aguarde a primeira reconciliação/scan inicial em workers de CI lentos,
    // mas ainda deixe ciclos suficientes para observar a remoção.
    std::thread::sleep(std::time::Duration::from_millis(500));
    fs::remove_file(&image).unwrap();
    let output = child.wait_with_output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&report);
    assert_eq!(report["command"], "watch");
    assert!(report["data"]["reconciliations"].as_u64().unwrap() >= 1);
    assert!(report["data"]["events_observed"].as_u64().unwrap() >= 1);

    let list = isolated_unify(&temp)
        .arg("--db")
        .arg(&db)
        .arg("--json")
        .arg("list")
        .output()
        .unwrap();
    let list: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap_or_else(|e| {
        panic!(
            "list stdout inválido: {e}; stderr={} status={}",
            String::from_utf8_lossy(&list.stderr),
            list.status
        )
    });
    assert!(!list["data"]["applications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["application"]["name"] == "Watched"));
}

#[test]
fn watch_sigint_cancels_and_reports_final_counters() {
    let temp = tempfile::tempdir().unwrap();
    let images = temp.path().join("images");
    fs::create_dir(&images).unwrap();
    let mut command = isolated_unify(&temp);
    command
        .arg("--db")
        .arg(temp.path().join("inventory.sqlite3"))
        .arg("--json")
        .arg("watch")
        .arg("--appimage-dir")
        .arg(images.to_str().unwrap())
        .arg("--poll-interval-ms")
        .arg("100")
        .arg("--debounce-ms")
        .arg("100");
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command.spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::INT).unwrap();
    let output = child.wait_with_output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&report);
    assert_eq!(report["data"]["cancelled"], true);
    assert!(report["data"]["observations"].as_u64().unwrap() >= 1);
}

fn write_appimage_fixture(path: &std::path::Path) {
    let mut bytes = vec![0u8; 64];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[8..10].copy_from_slice(b"AI");
    bytes[10] = 2;
    bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
    fs::write(path, bytes).unwrap();
}

#[test]
fn management_commands_are_discoverable_in_help() {
    let temp = tempfile::tempdir().unwrap();
    let output = isolated_unify(&temp).arg("--help").output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for command in ["catalog", "plan", "submit", "operation", "diagnose"] {
        assert!(text.contains(command), "missing command {command}");
    }
}

#[test]
fn diagnose_json_distinguishes_inventory_installation_source_service_and_repair() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp.path().join("home")).unwrap();
    let output = isolated_unify(&temp)
        .arg("--db")
        .arg(temp.path().join("inventory.sqlite3"))
        .arg("--json")
        .arg("diagnose")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&envelope);
    assert_eq!(envelope["command"], "diagnose");
    assert!(envelope["data"]["inventory"]["integrity_check"].is_array());
    assert!(envelope["data"]["service"]["status"].is_string());
    let providers = envelope["data"]["providers"].as_array().unwrap();
    for key in ["installation", "source_health", "repair", "rollback"] {
        assert!(
            providers.iter().all(|row| row[key]["status"].is_string()),
            "missing {key}"
        );
    }
    let flatpak = providers
        .iter()
        .find(|row| row["source"]["provider"] == "flatpak")
        .unwrap();
    assert_eq!(flatpak["repair"]["status"], "unsupported");
    assert!(envelope["data"]["providers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| {
            row["source"]["provider"] == "pacman"
                && ["requires_authorization", "unsupported"]
                    .contains(&row["repair"]["status"].as_str().unwrap())
        }));
}

#[test]
fn appimage_plan_json_is_explicit_and_contract_shaped() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("Managed.AppImage");
    write_appimage_fixture(&image);
    let output = isolated_unify(&temp)
        .arg("--json")
        .args(["plan", "appimage", "install"])
        .arg(&image)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&envelope);
    assert_eq!(envelope["command"], "plan");
    let plan = &envelope["data"]["plan"];
    assert_eq!(plan["target"]["source"]["provider"], "appimage");
    assert_eq!(plan["target"]["source"]["scope"], "user");
    assert_eq!(plan["action"], "install");
    assert_eq!(plan["target"]["native_id"].as_str().unwrap().len(), 64);
    assert!(plan["target"]["owner_uid"].is_number());
    assert!(plan["target"]["locator"]
        .as_str()
        .unwrap()
        .starts_with("managed/"));
    assert!(plan["target"]["origin"]
        .as_str()
        .unwrap()
        .starts_with("filehex:"));
}

#[test]
fn noninteractive_submit_requires_confirmation_before_contact_with_service() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("Managed.AppImage");
    write_appimage_fixture(&image);
    let plan_output = isolated_unify(&temp)
        .arg("--json")
        .args(["plan", "appimage", "install"])
        .arg(&image)
        .output()
        .unwrap();
    assert!(plan_output.status.success());
    let plan_file = temp.path().join("plan.json");
    fs::write(&plan_file, &plan_output.stdout).unwrap();

    let output = isolated_unify(&temp)
        .arg("--json")
        .arg("submit")
        .arg(&plan_file)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_matches_json_contract(&envelope);
    assert_eq!(envelope["status"], "failed");
    assert_eq!(envelope["errors"][0]["code"], "invalid_usage");
    assert!(envelope["errors"][0]["message"]
        .as_str()
        .unwrap()
        .contains("--yes"));
}

#[test]
fn expired_or_unsupported_plans_fail_before_service_submission() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("Managed.AppImage");
    write_appimage_fixture(&image);
    let plan_output = isolated_unify(&temp)
        .arg("--json")
        .args(["plan", "appimage", "install"])
        .arg(&image)
        .output()
        .unwrap();
    assert!(plan_output.status.success());
    let mut envelope: serde_json::Value = serde_json::from_slice(&plan_output.stdout).unwrap();
    envelope["data"]["plan"]["expires_at"] = serde_json::json!(1);
    let expired_file = temp.path().join("expired.json");
    fs::write(&expired_file, serde_json::to_vec(&envelope).unwrap()).unwrap();
    let expired = isolated_unify(&temp)
        .arg("--json")
        .arg("submit")
        .arg(&expired_file)
        .arg("--yes")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(expired.status.code(), Some(2));
    let expired_json: serde_json::Value = serde_json::from_slice(&expired.stdout).unwrap();
    assert_eq!(expired_json["errors"][0]["code"], "invalid_usage");
    assert!(expired_json["errors"][0]["message"]
        .as_str()
        .unwrap()
        .contains("expirado"));

    let mut unsupported = envelope.clone();
    unsupported["data"]["plan"]["expires_at"] = serde_json::json!(4_000_000_000u64);
    unsupported["data"]["plan"]["target"]["source"]["provider"] = serde_json::json!("apt");
    let unsupported_file = temp.path().join("unsupported.json");
    fs::write(&unsupported_file, serde_json::to_vec(&unsupported).unwrap()).unwrap();
    let output = isolated_unify(&temp)
        .arg("--json")
        .arg("submit")
        .arg(&unsupported_file)
        .arg("--yes")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["errors"][0]["code"], "invalid_usage");
    assert!(json["errors"][0]["message"]
        .as_str()
        .unwrap()
        .contains("não possui execução CLI validada"));
}
