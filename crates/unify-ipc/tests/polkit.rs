use unify_ipc::polkit::*;

fn process_start_time(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let after_comm = stat.rsplit_once(") ").unwrap().1;
    after_comm
        .split_ascii_whitespace()
        .nth(19)
        .unwrap()
        .parse()
        .unwrap()
}

fn request(caller: &str, action: &str, fingerprint: &str) -> AuthorizationRequest {
    AuthorizationRequest {
        caller_bus_name: caller.into(),
        operation_action: action.into(),
        plan_id: "plan-test".into(),
        target_key: "pacman/system/bash".into(),
        effects_fingerprint: fingerprint.into(),
    }
}

#[test]
fn authorization_rejects_declared_uids_and_unsafe_plan_bindings() {
    let mut bad = request(":1.1", "update", "fp");
    bad.caller_bus_name = "1000".into();
    assert!(bad.action_id().is_err());
    bad.caller_bus_name = ":1.1".into();
    bad.effects_fingerprint = "bad\nfingerprint".into();
    assert!(bad.action_id().is_err());
    bad.effects_fingerprint = "fp".into();
    bad.operation_action = "shell".into();
    assert!(bad.action_id().is_err());
    assert_eq!(
        request(":1.1", "user.install", "fp").action_id().unwrap(),
        "dev.unify.operation.user.install"
    );
}

#[tokio::test]
async fn real_polkit_distinguishes_allow_deny_challenge_agent_and_cancel() {
    if !std::path::Path::new("/run/dbus/system_bus_socket").exists()
        || !std::path::Path::new("/usr/share/polkit-1/actions/dev.unify.test.policy").exists()
    {
        return;
    }
    let uid_output = std::process::Command::new("id").arg("-u").output().unwrap();
    if String::from_utf8_lossy(&uid_output.stdout).trim() != "0" {
        return;
    }
    let mut child = std::process::Command::new("setpriv")
        .args([
            "--reuid=1000",
            "--regid=1000",
            "--clear-groups",
            env!("CARGO_BIN_EXE_polkit_test_client"),
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Read;
    let stdout = child.stdout.as_mut().unwrap();
    let mut caller = String::new();
    while !caller.contains('\n') {
        let mut byte = [0u8; 1];
        if stdout.read(&mut byte).unwrap() == 0 {
            panic!("client exited")
        }
        caller.push(byte[0] as char);
    }
    let caller = caller.trim().to_string();
    assert!(caller.starts_with(':'));
    let connection = zbus::Connection::system().await.unwrap();
    let allow = check_authorization(&connection, &request(&caller, "update", "fp-a"), false)
        .await
        .unwrap();
    assert_eq!(allow, AuthorizationOutcome::Authorized);
    let deny = check_authorization(&connection, &request(&caller, "install", "fp-a"), false)
        .await
        .unwrap();
    assert_eq!(deny, AuthorizationOutcome::Denied);
    let challenge = check_authorization(&connection, &request(&caller, "remove", "fp-a"), false)
        .await
        .unwrap();
    assert_eq!(challenge, AuthorizationOutcome::ChallengeRequired);
    let interactive = check_authorization(&connection, &request(&caller, "remove", "fp-b"), true)
        .await
        .unwrap();
    println!("interactive={interactive:?}");
    assert_eq!(interactive, AuthorizationOutcome::AgentUnavailable);
    let mut agent_child = std::process::Command::new(env!("CARGO_BIN_EXE_polkit_test_agent"))
        .arg(child.id().to_string())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let agent_stdout = agent_child.stdout.as_mut().unwrap();
    let mut registration = String::new();
    while !registration.contains('\n') {
        let mut byte = [0u8; 1];
        if agent_stdout.read(&mut byte).unwrap() == 0 {
            panic!("agent exited")
        }
        registration.push(byte[0] as char);
    }
    let agent_caller = registration
        .trim()
        .strip_prefix("registered ")
        .unwrap()
        .to_string();
    let approved = check_unix_process_authorization_with_cancellation(
        &connection,
        child.id(),
        process_start_time(child.id()),
        &request(&agent_caller, "remove", "approve"),
        true,
        "",
    )
    .await
    .unwrap();
    assert_eq!(approved, AuthorizationOutcome::Authorized);

    let cancel_connection = connection.clone();
    let cancel_caller = agent_caller.clone();
    let target_pid = child.id();
    let pending = tokio::spawn(async move {
        check_unix_process_authorization_with_cancellation(
            &cancel_connection,
            target_pid,
            process_start_time(target_pid),
            &request(&cancel_caller, "remove", "cancelled-plan-fingerprint"),
            true,
            "unify-real-cancel",
        )
        .await
        .unwrap()
    });
    let cancelled = pending.await.unwrap();
    assert_eq!(cancelled, AuthorizationOutcome::Cancelled);
    agent_child.kill().unwrap();
    let _ = agent_child.wait();
    child.kill().unwrap();
    let _ = child.wait();
}
