use std::fs;
use std::path::{Path, PathBuf};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlannedEffect, ProviderId, Scope,
};
use unify_ipc::executor::process_pacman_executor_cycle;
use unify_operations::{EnqueueOutcome, EnqueueRequest, OperationJournal, OperationStatus};
use unify_providers::pacman::{PacmanLifecycleConfig, PACMAN_SYSTEM_RESOURCE_KEY};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    config: PacmanLifecycleConfig,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let fake = root.join("pacman-fake");
    let state = root.join("installed-version");
    let sync = root.join("sync-version");
    let fail = root.join("fail-transaction");
    let wrong = root.join("install-wrong-version");
    fs::write(&sync, "1.0-1\n").unwrap();
    let script = format!(
        r#"#!/bin/sh
state={state:?}
sync={sync:?}
fail={fail:?}
wrong={wrong:?}
if [ "$1" = "--sync" ] && [ "$2" = "--info" ]; then
  v=$(cat "$sync")
  printf 'Repository     : core\nName           : pkg\nVersion        : %s\nDescription    : test\nArchitecture   : x86_64\nDepends On     : glibc\n' "$v"
  exit 0
fi
if [ "$1" = "--query" ] && [ "$2" = "--upgrades" ]; then
  if [ -f "$state" ] && [ "$(cat "$state")" != "$(cat "$sync")" ]; then printf 'pkg 1.0-1 -> 1.1-1\n'; fi
  exit 0
fi
if [ "$1" = "--query" ]; then
  if [ -f "$state" ]; then printf 'pkg %s\n' "$(cat "$state")"; exit 0; fi
  printf "error: package 'pkg' not found\n" >&2; exit 1
fi
if [ -f "$fail" ]; then exit 1; fi
if [ "$1" = "--remove" ]; then rm -f "$state"; exit 0; fi
if [ "$1" = "--sync" ] && [ "$2" = "--refresh" ]; then cp "$sync" "$state"; exit 0; fi
if [ "$1" = "--sync" ]; then
  if [ -f "$wrong" ]; then printf 'wrong\n' > "$state"; else cp "$sync" "$state"; fi
  exit 0
fi
exit 2
"#,
        state = state.display().to_string(),
        sync = sync.display().to_string(),
        fail = fail.display().to_string(),
        wrong = wrong.display().to_string(),
    );
    fs::write(&fake, script).unwrap();
    make_executable(&fake);
    Fixture {
        root: root.clone(),
        config: PacmanLifecycleConfig {
            executable: fake,
            lock_path: root.join("db.lck"),
            transaction_log_dir: root.join("logs"),
            supported_host: true,
        },
        _dir: dir,
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

fn plan(action: OperationAction, from_version: Option<&str>) -> OperationPlan {
    let mut target = Installation::new(ProviderId::Pacman, Scope::System, "pkg", "pkg");
    target.version = from_version.map(str::to_string);
    build_plan(PlanInput {
        action,
        target,
        created_at: 100,
        valid_for_secs: 600,
        to_version: Some("1.0-1".into()),
        effects: vec![PlannedEffect {
            kind: "pacman_system_consistency".into(),
            description: "base completa".into(),
            reversible: false,
        }],
        preconditions: vec![],
        confidence: PlanConfidence::ProviderReported,
    })
    .unwrap()
}

fn update_plan(from_version: &str) -> OperationPlan {
    let mut target = Installation::new(ProviderId::Pacman, Scope::System, "pkg", "pkg");
    target.version = Some(from_version.into());
    build_plan(PlanInput {
        action: OperationAction::Update,
        target,
        created_at: 100,
        valid_for_secs: 600,
        to_version: Some("1.0-1".into()),
        effects: vec![
            PlannedEffect {
                kind: "pacman_system_consistency".into(),
                description: "base completa".into(),
                reversible: false,
            },
            PlannedEffect {
                kind: "pacman_full_system_upgrade".into(),
                description: "transação completa pacman -Syu".into(),
                reversible: false,
            },
        ],
        preconditions: vec![],
        confidence: PlanConfidence::ProviderReported,
    })
    .unwrap()
}

fn enqueue(fixture: &Fixture, plan: &OperationPlan) -> String {
    let path = fixture.root.join("journal.sqlite3");
    let mut journal = OperationJournal::open(&path).unwrap();
    let outcome = journal
        .enqueue(
            &EnqueueRequest {
                idempotency_key: format!("test-{}", plan.action as u8),
                plan_id: plan.id.clone(),
                provider: "pacman".into(),
                scope: "system".into(),
                action: match plan.action {
                    OperationAction::Install => "install",
                    OperationAction::Update => "update",
                    OperationAction::Remove => "remove",
                    OperationAction::Repair => "repair",
                }
                .into(),
                target_key: plan.target.key(),
                resource_key: PACMAN_SYSTEM_RESOURCE_KEY.into(),
                plan_json: Some(serde_json::to_string(plan).unwrap()),
            },
            100,
        )
        .unwrap();
    let EnqueueOutcome::Queued(id) = outcome else {
        panic!("enqueue falhou: {outcome:?}")
    };
    id
}

fn run_cycle(fixture: &Fixture) {
    process_pacman_executor_cycle(&fixture.root.join("journal.sqlite3"), &fixture.config, 101)
        .unwrap();
}

fn status(fixture: &Fixture, id: &str) -> OperationStatus {
    OperationJournal::open(&fixture.root.join("journal.sqlite3"))
        .unwrap()
        .get(id)
        .unwrap()
        .unwrap()
        .status
}

#[test]
fn install_is_executed_and_confirmed_by_new_native_query() {
    let fixture = fixture();
    let id = enqueue(&fixture, &plan(OperationAction::Install, None));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert_eq!(
        fs::read_to_string(fixture.root.join("installed-version")).unwrap(),
        "1.0-1\n"
    );
    assert!(fixture
        .root
        .join("logs")
        .join(format!("{id}.pacman.log"))
        .exists());
}

#[test]
fn external_lock_leaves_operation_queued_and_lock_untouched() {
    let fixture = fixture();
    fs::write(&fixture.config.lock_path, b"native-owner").unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Install, None));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::Queued);
    assert_eq!(
        fs::read(&fixture.config.lock_path).unwrap(),
        b"native-owner"
    );
    assert!(!fixture.root.join("installed-version").exists());
}

#[test]
fn stale_install_plan_is_rejected_before_transaction() {
    let fixture = fixture();
    fs::write(fixture.root.join("installed-version"), "0.9-1\n").unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Install, None));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::Failed);
    assert_eq!(
        fs::read_to_string(fixture.root.join("installed-version")).unwrap(),
        "0.9-1\n"
    );
}

#[test]
fn provider_failure_with_unchanged_state_is_terminal_failure_not_success() {
    let fixture = fixture();
    fs::write(fixture.root.join("fail-transaction"), "").unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Install, None));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::Failed);
    assert!(!fixture.root.join("installed-version").exists());
}

#[test]
fn provider_failure_with_unexpected_effect_is_partial_failure() {
    let fixture = fixture();
    fs::write(fixture.root.join("install-wrong-version"), "").unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Install, None));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::PartialFailure);
    assert_eq!(
        fs::read_to_string(fixture.root.join("installed-version")).unwrap(),
        "wrong\n"
    );
}

#[test]
fn update_executes_full_system_command_and_confirms_new_version() {
    let fixture = fixture();
    fs::write(
        fixture.root.join("installed-version"),
        "0.9-1
",
    )
    .unwrap();
    let id = enqueue(&fixture, &update_plan("0.9-1"));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert_eq!(
        fs::read_to_string(fixture.root.join("installed-version")).unwrap(),
        "1.0-1
"
    );
}

#[test]
fn update_plan_without_full_system_effect_is_rejected_before_transaction() {
    let fixture = fixture();
    fs::write(
        fixture.root.join("installed-version"),
        "0.9-1
",
    )
    .unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Update, Some("0.9-1")));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::Failed);
    assert_eq!(
        fs::read_to_string(fixture.root.join("installed-version")).unwrap(),
        "0.9-1
"
    );
}

#[test]
fn remove_executes_exact_package_and_confirms_absence() {
    let fixture = fixture();
    fs::write(
        fixture.root.join("installed-version"),
        "1.0-1
",
    )
    .unwrap();
    let id = enqueue(&fixture, &plan(OperationAction::Remove, Some("1.0-1")));
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert!(!fixture.root.join("installed-version").exists());
}
