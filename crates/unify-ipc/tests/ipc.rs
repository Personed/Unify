use unify_ipc::*;

fn valid_request(key: &str) -> String {
    serde_json::json!({
        "schema_version": 1,
        "idempotency_key": key,
        "plan_id": "plan-test",
        "provider": "pacman",
        "scope": "system",
        "action": "update",
        "target_key": "pacman/system/bash",
        "resource_key": "pacman/system"
    })
    .to_string()
}

#[test]
fn malformed_messages_versions_limits_and_unsafe_fields_are_rejected() {
    assert!(validate_submit_json("{}").is_err());
    assert!(validate_submit_json(&valid_request("ok")).is_ok());
    let mut value: serde_json::Value = serde_json::from_str(&valid_request("ok")).unwrap();
    value["schema_version"] = 2.into();
    assert!(validate_submit_json(&value.to_string()).is_err());
    value["schema_version"] = 1.into();
    value["target_key"] = "bad\ntarget".into();
    assert!(validate_submit_json(&value.to_string()).is_err());
    assert!(validate_submit_json(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
    let mut cross_user: serde_json::Value = serde_json::from_str(&valid_request("ok")).unwrap();
    cross_user["target_uid"] = 0.into();
    assert!(validate_submit_json(&cross_user.to_string()).is_err());

    let first: SubmitOperationRequest = serde_json::from_str(&valid_request("first")).unwrap();
    let second: SubmitOperationRequest = serde_json::from_str(&valid_request("second")).unwrap();
    assert_eq!(
        submit_effects_fingerprint(&first),
        submit_effects_fingerprint(&second),
        "campos idempotentes não alteram o vínculo do plano"
    );
    let mut altered = second.clone();
    altered.target_key = "pacman/system/altered".into();
    assert_ne!(
        submit_effects_fingerprint(&second),
        submit_effects_fingerprint(&altered),
        "alvo alterado deve alterar o vínculo"
    );
}

#[tokio::test]
async fn real_session_bus_submits_idempotently_and_exposes_bus_caller_identity() {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("operations.sqlite3");
    let _server = serve_session(Manager::new(journal)).await.unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(&connection, IPC_NAME, IPC_PATH, IPC_NAME)
        .await
        .unwrap();
    let negotiated: u16 = proxy.call("Ping", &(1u16)).await.unwrap();
    assert_eq!(negotiated, 1);
    let first: String = proxy
        .call("SubmitOperation", &(valid_request("reconnect-key"),))
        .await
        .unwrap();
    let first: SubmitOperationReply = serde_json::from_str(&first).unwrap();
    assert!(!first.duplicate);
    assert!(
        first.caller.starts_with(':'),
        "caller must be the bus unique name: {}",
        first.caller
    );
    let second: String = proxy
        .call("SubmitOperation", &(valid_request("reconnect-key"),))
        .await
        .unwrap();
    let second: SubmitOperationReply = serde_json::from_str(&second).unwrap();
    assert!(second.duplicate);
    assert_eq!(first.operation_id, second.operation_id);
    let view: String = proxy
        .call("GetOperation", &(first.operation_id,))
        .await
        .unwrap();
    let view: OperationView = serde_json::from_str(&view).unwrap();
    assert_eq!(view.status, "Queued");
}
