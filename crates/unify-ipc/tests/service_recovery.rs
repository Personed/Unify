use unify_ipc::{actionable_ipc_diagnostic, recover_interrupted_operations};
use unify_operations::{
    BeginOutcome, EnqueueOutcome, EnqueueRequest, OperationJournal, OperationPhase, OperationStatus,
};

fn enqueue_request() -> EnqueueRequest {
    EnqueueRequest {
        idempotency_key: "recovery-test".into(),
        plan_id: "plan-test".into(),
        provider: "pacman".into(),
        scope: "system".into(),
        action: "update".into(),
        target_key: "pacman/system/recovery-test".into(),
        resource_key: "pacman/system".into(),
        plan_json: None,
    }
}

#[test]
fn startup_recovery_marks_interrupted_dispatch_as_unknown_for_reconciliation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("operations.sqlite3");
    let mut journal = OperationJournal::open(&path).unwrap();
    let EnqueueOutcome::Queued(operation_id) = journal.enqueue(&enqueue_request(), 1).unwrap()
    else {
        panic!("operação não enfileirada");
    };
    assert_eq!(
        journal.begin_dispatch(&operation_id, &[], 2).unwrap(),
        BeginOutcome::Dispatching
    );
    drop(journal);

    assert_eq!(recover_interrupted_operations(&path).unwrap(), 1);
    let journal = OperationJournal::open(&path).unwrap();
    let record = journal.get(&operation_id).unwrap().unwrap();
    assert_eq!(record.status, OperationStatus::Unknown);
    assert_eq!(record.phase, OperationPhase::Verifying);
    assert_eq!(
        record.outcome_detail.as_deref(),
        Some("processo interrompido antes do resultado")
    );
    drop(journal);
    assert_eq!(recover_interrupted_operations(&path).unwrap(), 0);
}

#[test]
fn ipc_errors_have_actionable_diagnostics() {
    assert!(
        actionable_ipc_diagnostic("org.freedesktop.DBus.Error.ServiceUnknown")
            .contains("systemctl status unifyd")
    );
    assert!(actionable_ipc_diagnostic("authorization_agent_unavailable").contains("agente Polkit"));
    assert!(actionable_ipc_diagnostic("authorization_denied").contains("não tem permissão"));
    assert!(actionable_ipc_diagnostic("authorization_cancelled").contains("nenhuma operação"));
}
