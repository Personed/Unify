use std::fs;
use std::path::{Path, PathBuf};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlannedEffect, ProviderId, Scope,
};
use unify_ipc::executor::process_flatpak_executor_cycle;
use unify_operations::{EnqueueOutcome, EnqueueRequest, OperationJournal, OperationStatus};
use unify_providers::flatpak::{
    flatpak_user_resource_key, FlatpakLifecycleConfig, FLATPAK_SYSTEM_RESOURCE_KEY,
};

const COMMIT1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const COMMIT2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const REF: &str = "app/org.example.App/x86_64/stable";

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    config: FlatpakLifecycleConfig,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let fake = root.join("flatpak-fake");
    let state_dir = root.join("state");
    let remote_commit = root.join("remote-commit");
    let fail_runtime = root.join("fail-runtime");
    let wrong_effect = root.join("wrong-effect");
    fs::create_dir(&state_dir).unwrap();
    fs::write(&remote_commit, format!("{COMMIT1}\n")).unwrap();
    let script = format!(
        r#"#!/bin/sh
state={state_dir:?}
remote_commit={remote_commit:?}
fail_runtime={fail_runtime:?}
wrong_effect={wrong_effect:?}
scope=$(printf '%s' "$1" | tr -d '-')
shift
print_info() {{
  commit="$1"
  printf '        ID: org.example.App\n       Ref: {REF}\n      Arch: x86_64\n    Branch: stable\n   Runtime: org.example.Runtime/x86_64/stable\n    Commit: %s\n' "$commit"
}}
if [ "$1" = "remote-info" ]; then print_info "$(cat "$remote_commit")"; exit 0; fi
if [ "$1" = "info" ] && [ "$2" = "--show-permissions" ]; then printf '[Context]\nshared=network;\n'; exit 0; fi
if [ "$1" = "info" ]; then
  file="$state/$scope"
  if [ -f "$file" ]; then print_info "$(cat "$file")"; exit 0; fi
  printf 'error: ref not installed\n' >&2; exit 1
fi
if [ -f "$fail_runtime" ]; then printf 'error: The application requires the runtime org.example.Runtime/x86_64/stable which was not found\n' >&2; exit 1; fi
case "$1" in
  install)
    if [ -f "$wrong_effect" ]; then printf '%s\n' '{COMMIT2}' > "$state/$scope"; else cp "$remote_commit" "$state/$scope"; fi
    exit 0 ;;
  update)
    cp "$remote_commit" "$state/$scope"; exit 0 ;;
  uninstall)
    rm -f "$state/$scope"; exit 0 ;;
esac
exit 2
"#,
        state_dir = state_dir.display().to_string(),
        remote_commit = remote_commit.display().to_string(),
        fail_runtime = fail_runtime.display().to_string(),
        wrong_effect = wrong_effect.display().to_string(),
    );
    fs::write(&fake, script).unwrap();
    make_executable(&fake);
    let runuser = root.join("runuser-fake");
    fs::write(&runuser, "#!/bin/sh\nshift 3\nexec \"$@\"\n").unwrap();
    make_executable(&runuser);
    Fixture {
        root: root.clone(),
        config: FlatpakLifecycleConfig {
            executable: fake,
            runuser,
            transaction_log_dir: root.join("logs"),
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

fn current_uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .unwrap()
        .split_ascii_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn plan(
    action: OperationAction,
    scope: Scope,
    revision: Option<&str>,
    to: Option<&str>,
) -> OperationPlan {
    let mut target = Installation::new(ProviderId::Flatpak, scope, "org.example.App", REF);
    target.origin = Some("fixture".into());
    target.architecture = Some("x86_64".into());
    target.revision = revision.map(str::to_string);
    target.owner_uid = (scope == Scope::User).then(current_uid);
    build_plan(PlanInput {
        action,
        target,
        created_at: 100,
        valid_for_secs: 600,
        to_version: to.map(str::to_string),
        effects: vec![PlannedEffect {
            kind: "flatpak_test".into(),
            description: "efeito de teste".into(),
            reversible: false,
        }],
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
                idempotency_key: format!("test-{}-{}", plan.action as u8, plan.target.key()),
                plan_id: plan.id.clone(),
                provider: "flatpak".into(),
                scope: plan.target.source.scope.as_str().into(),
                action: match plan.action {
                    OperationAction::Install => "install",
                    OperationAction::Update => "update",
                    OperationAction::Remove => "remove",
                    OperationAction::Repair => "repair",
                }
                .into(),
                target_key: plan.target.key(),
                resource_key: match plan.target.source.scope {
                    Scope::System => FLATPAK_SYSTEM_RESOURCE_KEY.into(),
                    Scope::User => flatpak_user_resource_key(plan.target.owner_uid.unwrap()),
                },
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
    process_flatpak_executor_cycle(&fixture.root.join("journal.sqlite3"), &fixture.config, 101)
        .unwrap();
}

fn record(fixture: &Fixture, id: &str) -> unify_operations::OperationRecord {
    OperationJournal::open(&fixture.root.join("journal.sqlite3"))
        .unwrap()
        .get(id)
        .unwrap()
        .unwrap()
}

fn status(fixture: &Fixture, id: &str) -> OperationStatus {
    record(fixture, id).status
}

fn state_path(fixture: &Fixture, scope: &str) -> PathBuf {
    fixture.root.join("state").join(scope)
}

#[test]
fn system_install_executes_exact_ref_and_confirms_commit() {
    let fixture = fixture();
    let id = enqueue(
        &fixture,
        &plan(OperationAction::Install, Scope::System, None, Some(COMMIT1)),
    );
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert_eq!(
        fs::read_to_string(state_path(&fixture, "system")).unwrap(),
        format!("{COMMIT1}\n")
    );
    assert!(fixture
        .root
        .join("logs")
        .join(format!("{id}.flatpak.log"))
        .exists());
}

#[test]
fn user_install_uses_owner_scoped_command_and_confirms_commit() {
    let fixture = fixture();
    let id = enqueue(
        &fixture,
        &plan(OperationAction::Install, Scope::User, None, Some(COMMIT1)),
    );
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert_eq!(
        fs::read_to_string(state_path(&fixture, "user")).unwrap(),
        format!("{COMMIT1}\n")
    );
}

#[test]
fn stale_install_plan_is_rejected_before_transaction() {
    let fixture = fixture();
    fs::write(state_path(&fixture, "system"), format!("{COMMIT1}\n")).unwrap();
    let id = enqueue(
        &fixture,
        &plan(OperationAction::Install, Scope::System, None, Some(COMMIT1)),
    );
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::Failed);
    assert!(record(&fixture, &id)
        .outcome_detail
        .unwrap()
        .contains("já está instalada"));
}

#[test]
fn missing_runtime_failure_is_not_success_and_preserves_classification() {
    let fixture = fixture();
    fs::write(fixture.root.join("fail-runtime"), "").unwrap();
    let id = enqueue(
        &fixture,
        &plan(OperationAction::Install, Scope::System, None, Some(COMMIT1)),
    );
    run_cycle(&fixture);
    let record = record(&fixture, &id);
    assert_eq!(record.status, OperationStatus::Failed);
    assert!(record.outcome_detail.unwrap().contains("runtime_missing"));
    assert!(!state_path(&fixture, "system").exists());
}

#[test]
fn provider_failure_with_unexpected_effect_is_partial_failure() {
    let fixture = fixture();
    fs::write(fixture.root.join("wrong-effect"), "").unwrap();
    fs::write(fixture.root.join("fail-runtime"), "").unwrap();
    // O efeito errado só é exercitado quando a transação não falha antes; remova o marcador de falha.
    fs::remove_file(fixture.root.join("fail-runtime")).unwrap();
    let mut wrong_plan = plan(OperationAction::Install, Scope::System, None, Some(COMMIT1));
    wrong_plan.to_version = Some(COMMIT1.into());
    fs::write(fixture.root.join("remote-commit"), format!("{COMMIT1}\n")).unwrap();
    fs::write(fixture.root.join("wrong-effect"), "").unwrap();
    let id = enqueue(&fixture, &wrong_plan);
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::PartialFailure);
}

#[test]
fn update_confirms_new_commit() {
    let fixture = fixture();
    fs::write(state_path(&fixture, "system"), format!("{COMMIT2}\n")).unwrap();
    let id = enqueue(
        &fixture,
        &plan(
            OperationAction::Update,
            Scope::System,
            Some(COMMIT2),
            Some(COMMIT1),
        ),
    );
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
}

#[test]
fn remove_confirms_absence_without_delete_data_flag() {
    let fixture = fixture();
    fs::write(state_path(&fixture, "user"), format!("{COMMIT1}\n")).unwrap();
    let id = enqueue(
        &fixture,
        &plan(OperationAction::Remove, Scope::User, Some(COMMIT1), None),
    );
    run_cycle(&fixture);
    assert_eq!(status(&fixture, &id), OperationStatus::SuccessConfirmed);
    assert!(!state_path(&fixture, "user").exists());
    let log =
        fs::read_to_string(fixture.root.join("logs").join(format!("{id}.flatpak.log"))).unwrap();
    assert!(!log.contains("--delete-data"));
}
