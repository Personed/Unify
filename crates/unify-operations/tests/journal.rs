use std::{fs, thread};
use unify_operations::*;

fn request(key: &str, target: &str, resource: &str) -> EnqueueRequest {
    EnqueueRequest {
        idempotency_key: key.into(),
        plan_id: "plan-test".into(),
        provider: "pacman".into(),
        scope: "system".into(),
        action: "update".into(),
        target_key: target.into(),
        resource_key: resource.into(),
        plan_json: None,
    }
}

#[test]
fn idempotent_retry_returns_the_same_operation_and_conflicts_block_active_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite3");
    let mut journal = OperationJournal::open(&path).unwrap();
    let first = journal
        .enqueue(
            &request("retry-1", "pacman/system/bash", "pacman/system"),
            10,
        )
        .unwrap();
    let EnqueueOutcome::Queued(id) = first else {
        panic!("first enqueue failed")
    };
    assert_eq!(
        journal
            .enqueue(
                &request("retry-1", "pacman/system/bash", "pacman/system"),
                11
            )
            .unwrap(),
        EnqueueOutcome::AlreadyQueued(id.clone())
    );
    assert!(matches!(
        journal
            .enqueue(&request("other", "pacman/system/bash", "pacman/system"), 12)
            .unwrap(),
        EnqueueOutcome::Conflict { .. }
    ));
    assert!(matches!(
        journal
            .enqueue(
                &request("other-target", "pacman/system/zsh", "pacman/system"),
                12
            )
            .unwrap(),
        EnqueueOutcome::Conflict { .. }
    ));
    assert_eq!(
        journal.begin_dispatch(&id, &[], 13).unwrap(),
        BeginOutcome::Dispatching
    );
    assert!(journal.mark_provider_started(&id, 14).unwrap());
    assert!(journal.mark_failed(&id, "falha controlada", 15).unwrap());
    assert!(matches!(
        journal
            .enqueue(
                &request("after-terminal", "pacman/system/zsh", "pacman/system"),
                16
            )
            .unwrap(),
        EnqueueOutcome::Queued(_)
    ));
}

#[test]
fn concurrent_idempotent_enqueue_commits_one_operation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite3");
    OperationJournal::open(&path).unwrap();
    let mut threads = Vec::new();
    for _ in 0..4 {
        let path = path.clone();
        threads.push(thread::spawn(move || {
            let mut journal = OperationJournal::open(&path).unwrap();
            journal
                .enqueue(&request("same-key", "target", "resource"), 20)
                .unwrap()
        }));
    }
    let outcomes: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    let ids: std::collections::BTreeSet<_> = outcomes
        .iter()
        .map(|outcome| match outcome {
            EnqueueOutcome::Queued(id) | EnqueueOutcome::AlreadyQueued(id) => id.clone(),
            other => panic!("unexpected outcome: {other:?}"),
        })
        .collect();
    assert_eq!(ids.len(), 1);
}

#[test]
fn external_lock_blocks_dispatch_without_removing_or_modifying_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("pacman-db.lck");
    fs::write(&lock, b"native-owner").unwrap();
    let path = dir.path().join("journal.sqlite3");
    let mut journal = OperationJournal::open(&path).unwrap();
    let EnqueueOutcome::Queued(id) = journal
        .enqueue(&request("lock", "target", "resource"), 30)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        journal.begin_dispatch(&id, &[&lock], 31).unwrap(),
        BeginOutcome::ExternalLockBusy(lock.clone())
    );
    assert_eq!(fs::read(&lock).unwrap(), b"native-owner");
    assert_eq!(
        journal.get(&id).unwrap().unwrap().status,
        OperationStatus::Queued
    );
    fs::remove_file(&lock).unwrap();
    assert_eq!(
        journal.begin_dispatch(&id, &[&lock], 32).unwrap(),
        BeginOutcome::Dispatching
    );
}

#[test]
fn controlled_crash_becomes_unknown_and_reconciliation_confirms_or_marks_partial() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite3");
    let id = {
        let mut journal = OperationJournal::open(&path).unwrap();
        let EnqueueOutcome::Queued(id) = journal
            .enqueue(&request("crash", "target", "resource"), 40)
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            journal.begin_dispatch(&id, &[], 41).unwrap(),
            BeginOutcome::Dispatching
        );
        assert!(journal.mark_provider_started(&id, 42).unwrap());
        id
    };
    let mut reopened = OperationJournal::open(&path).unwrap();
    assert_eq!(reopened.recover_interrupted(43).unwrap(), 1);
    assert_eq!(
        reopened.get(&id).unwrap().unwrap().status,
        OperationStatus::Unknown
    );
    assert!(reopened
        .reconcile(&id, VerificationResult::PartialFailure, 44)
        .unwrap());
    assert_eq!(
        reopened.get(&id).unwrap().unwrap().status,
        OperationStatus::PartialFailure
    );
    assert!(reopened
        .reconcile(&id, VerificationResult::ConfirmedSuccess, 45)
        .unwrap());
    assert_eq!(
        reopened.get(&id).unwrap().unwrap().status,
        OperationStatus::SuccessConfirmed
    );
}

#[test]
fn cancellation_depends_on_phase_and_never_kills_a_provider_transaction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite3");
    let mut journal = OperationJournal::open(&path).unwrap();
    let EnqueueOutcome::Queued(id) = journal
        .enqueue(&request("cancel", "target", "resource"), 50)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        journal
            .cancel(&id, CancelCapability::NotSupported, 51)
            .unwrap(),
        CancelOutcome::Rejected("provider não oferece cancelamento")
    );
    assert_eq!(
        journal
            .cancel(&id, CancelCapability::BeforeProviderStart, 52)
            .unwrap(),
        CancelOutcome::Cancelled
    );

    let EnqueueOutcome::Queued(id2) = journal
        .enqueue(&request("cancel2", "target2", "resource2"), 53)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        journal.begin_dispatch(&id2, &[], 54).unwrap(),
        BeginOutcome::Dispatching
    );
    assert!(journal.mark_provider_started(&id2, 55).unwrap());
    assert_eq!(
        journal
            .cancel(&id2, CancelCapability::BeforeProviderStart, 56)
            .unwrap(),
        CancelOutcome::Rejected("transação nativa em andamento")
    );
    assert_eq!(
        journal
            .cancel(&id2, CancelCapability::Cooperative, 57)
            .unwrap(),
        CancelOutcome::Deferred
    );
    let record = journal.get(&id2).unwrap().unwrap();
    assert!(record.cancel_requested);
    assert_eq!(record.status, OperationStatus::ProviderStarted);
}

#[test]
fn existing_v1_journal_migrates_and_preserves_operations_without_plan_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite3");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_operation_journal.sql"))
            .unwrap();
        conn.execute(
            "INSERT INTO operation_journal (operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,created_at,updated_at) VALUES ('op-legacy','legacy','plan','pacman','system','install','target','resource','queued','queued',0,NULL,1,1)",
            [],
        )
        .unwrap();
    }
    let journal = OperationJournal::open(&path).unwrap();
    let record = journal.get("op-legacy").unwrap().unwrap();
    assert_eq!(record.idempotency_key, "legacy");
    assert_eq!(record.plan_json, None);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
}
