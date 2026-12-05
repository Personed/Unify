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

fn planned_request(key: &str) -> String {
    let mut target = unify_core::Installation::new(
        unify_core::ProviderId::Pacman,
        unify_core::Scope::System,
        "bash",
        "bash",
    );
    target.version = Some("1.0-1".into());
    let plan = unify_core::build_plan(unify_core::PlanInput {
        action: unify_core::OperationAction::Install,
        target,
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        valid_for_secs: 600,
        to_version: Some("1.0-1".into()),
        effects: vec![unify_core::PlannedEffect {
            kind: "pacman_package".into(),
            description: "instalar bash".into(),
            reversible: false,
        }],
        preconditions: vec![],
        confidence: unify_core::PlanConfidence::ProviderReported,
    })
    .unwrap();
    let confirmation = unify_core::PlanConfirmation {
        plan_id: plan.id.clone(),
        effects_fingerprint: plan.effects_fingerprint.clone(),
        confirmed_at: plan.created_at,
    };
    serde_json::json!({
        "schema_version": 1,
        "idempotency_key": key,
        "plan": plan,
        "confirmation": confirmation,
        "resource_key": "pacman/system"
    })
    .to_string()
}

#[test]
fn planned_submission_requires_matching_confirmation_and_safe_unexpired_plan() {
    assert!(validate_planned_submit_json(&planned_request("planned-ok")).is_ok());
    let mut value: serde_json::Value =
        serde_json::from_str(&planned_request("planned-ok")).unwrap();
    value["confirmation"]["effects_fingerprint"] = "00".into();
    assert!(validate_planned_submit_json(&value.to_string()).is_err());
    let mut value: serde_json::Value =
        serde_json::from_str(&planned_request("planned-ok")).unwrap();
    value["plan"]["expires_at"] = 1.into();
    assert!(validate_planned_submit_json(&value.to_string()).is_err());
    let mut value: serde_json::Value =
        serde_json::from_str(&planned_request("planned-ok")).unwrap();
    value["command"] = "pacman -S evil".into();
    assert!(validate_planned_submit_json(&value.to_string()).is_err());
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
        .call("GetOperation", &(first.operation_id.clone(),))
        .await
        .unwrap();
    let view: OperationView = serde_json::from_str(&view).unwrap();
    assert_eq!(view.status, "Queued");
    let history: String = proxy.call("ListOperations", &("10",)).await.unwrap();
    let history: Vec<OperationHistoryView> = serde_json::from_str(&history).unwrap();
    assert!(history
        .iter()
        .any(|operation| operation.operation_id == first.operation_id));
}

#[tokio::test]
async fn real_session_bus_accepts_complete_planned_operation() {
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
    let first: String = proxy
        .call(
            "SubmitPlannedOperation",
            &(planned_request("planned-reconnect"),),
        )
        .await
        .unwrap();
    let first: SubmitOperationReply = serde_json::from_str(&first).unwrap();
    assert!(!first.duplicate);
    let second: String = proxy
        .call(
            "SubmitPlannedOperation",
            &(planned_request("planned-reconnect"),),
        )
        .await
        .unwrap();
    let second: SubmitOperationReply = serde_json::from_str(&second).unwrap();
    assert!(second.duplicate);
    assert_eq!(first.operation_id, second.operation_id);
    let cancel: String = proxy
        .call("CancelOperation", &(first.operation_id.clone(),))
        .await
        .unwrap();
    let cancel: CancelOperationReply = serde_json::from_str(&cancel).unwrap();
    assert_eq!(cancel.outcome, "cancelled");
}
