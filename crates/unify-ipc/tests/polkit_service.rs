use unify_ipc::{serve_system, Manager, SubmitOperationReply};

fn run_unprivileged_client(action: &str, target: &str, scope: &str) -> String {
    let output = std::process::Command::new("setpriv")
        .args([
            "--reuid=1000",
            "--regid=1000",
            "--clear-groups",
            env!("CARGO_BIN_EXE_ipc_test_client"),
            action,
            target,
            scope,
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if stdout.is_empty() {
        format!("stderr {}", String::from_utf8_lossy(&output.stderr).trim())
    } else {
        stdout
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_system_service_revalidates_native_identity_and_applies_polkit() {
    if !std::path::Path::new("/run/dbus/system_bus_socket").exists()
        || !std::path::Path::new("/usr/share/polkit-1/actions/dev.unify.test.policy").exists()
        || !std::path::Path::new("/etc/dbus-1/system.d/dev.unify.Manager1.conf").exists()
    {
        return;
    }
    let uid_output = std::process::Command::new("id").arg("-u").output().unwrap();
    if String::from_utf8_lossy(&uid_output.stdout).trim() != "0" {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("operations.sqlite3");
    let server = serve_system(Manager::new(journal).with_polkit_authorization())
        .await
        .unwrap();

    let allowed = run_unprivileged_client("update", "pacman/system/service-test-update", "system");
    assert!(
        allowed.starts_with("ok "),
        "unexpected allow result: {allowed}"
    );
    let reply: SubmitOperationReply =
        serde_json::from_str(allowed.strip_prefix("ok ").unwrap()).unwrap();
    assert!(reply.caller.starts_with(':'));
    assert!(!reply.duplicate);

    let denied = run_unprivileged_client("install", "pacman/system/service-test-install", "system");
    assert!(
        denied.contains("authorization_denied"),
        "unexpected deny result: {denied}"
    );

    let agentless =
        run_unprivileged_client("remove", "pacman/system/service-test-remove", "system");
    assert!(
        agentless.contains("authorization_agent_unavailable"),
        "unexpected agentless result: {agentless}"
    );

    let wrong_scope = run_unprivileged_client("update", "pacman/system/service-test-user", "user");
    assert!(
        wrong_scope.contains("escopo system"),
        "unexpected scope result: {wrong_scope}"
    );

    drop(server);
}
