use anyhow::Result;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::Duration;
use unify_core::{OperationPlan, ProviderId, Scope};
use unify_operations::{BeginOutcome, OperationJournal, OperationRecord, VerificationResult};
use unify_providers::appimage_managed::{
    appimage_user_resource_key, execute_appimage_transaction, validate_appimage_plan,
    verify_appimage_plan_state, AppImageLifecycleConfig, AppImageStateVerification,
};
use unify_providers::apt::{
    apt_locks_busy, execute_lifecycle_transaction as execute_apt_lifecycle_transaction,
    validate_lifecycle_plan as validate_apt_lifecycle_plan,
    verify_lifecycle_state as verify_apt_lifecycle_state, AptLifecycleConfig, AptStateVerification,
    APT_LOCK_ARCHIVES, APT_LOCK_DPKG, APT_LOCK_FRONTEND, APT_LOCK_LISTS, APT_SYSTEM_RESOURCE_KEY,
};
use unify_providers::dnf::{
    dnf_locks_busy, execute_lifecycle_transaction as execute_dnf_lifecycle_transaction,
    validate_lifecycle_plan as validate_dnf_lifecycle_plan,
    verify_lifecycle_state as verify_dnf_lifecycle_state, DnfLifecycleConfig, DnfStateVerification,
    DNF_SYSTEM_REPO_LOCKS, DNF_SYSTEM_RESOURCE_KEY,
};
use unify_providers::flatpak::{
    execute_lifecycle_transaction as execute_flatpak_lifecycle_transaction,
    validate_lifecycle_plan as validate_flatpak_lifecycle_plan,
    verify_lifecycle_state as verify_flatpak_lifecycle_state, FlatpakLifecycleConfig,
    FlatpakStateVerification,
};
use unify_providers::pacman::{
    execute_lifecycle_transaction, validate_lifecycle_plan, verify_lifecycle_state,
    PacmanLifecycleConfig, PacmanStateVerification, PACMAN_SYSTEM_RESOURCE_KEY,
};
use unify_providers::snap_lifecycle::{
    execute_lifecycle_transaction as execute_snap_lifecycle_transaction,
    extract_change_id_from_log, query_change_with_socket, snap_changes_busy_with_socket,
    snap_log_path, validate_lifecycle_plan as validate_snap_lifecycle_plan,
    verify_lifecycle_state as verify_snap_lifecycle_state, SnapLifecycleConfig,
    SnapStateVerification, SNAP_SYSTEM_RESOURCE_KEY,
};
use unify_providers::zypper_lifecycle::{
    execute_lifecycle_transaction as execute_zypper_lifecycle_transaction,
    validate_lifecycle_plan as validate_zypper_lifecycle_plan,
    verify_lifecycle_state as verify_zypper_lifecycle_state, zypper_locks_busy,
    ZypperLifecycleConfig, ZypperStateVerification, ZYPPER_SYSTEM_LOCKS,
    ZYPPER_SYSTEM_RESOURCE_KEY,
};

pub fn spawn_pacman_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) = process_pacman_executor_cycle(
            &journal_path,
            &PacmanLifecycleConfig::default(),
            unix_now(),
        ) {
            eprintln!("executor Pacman: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_pacman_executor_cycle(
    journal_path: &std::path::Path,
    config: &PacmanLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending =
        journal.operations_pending_verification_for_provider(ProviderId::Pacman.as_str())?;
    for record in pending {
        worked = true;
        reconcile_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Pacman.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn reconcile_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &PacmanLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    let verification = if unify_providers::pacman_external::is_external_package_plan(&plan) {
        match unify_providers::pacman_external::verify_external_package_state(&plan, config) {
            Ok(value) => value,
            Err(error) => PacmanStateVerification::Inconclusive(error),
        }
    } else {
        verify_lifecycle_state(&plan, config)
    };
    match verification {
        PacmanStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        PacmanStateVerification::DesiredState | PacmanStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        PacmanStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado nativo não mudou",
                now,
            );
        }
        PacmanStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn transaction_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("unable to lock database") || text.contains("database is locked") {
        "external_lock"
    } else if text.contains("no space left on device")
        || text.contains("disk full")
        || text.contains("too full")
        || text.contains("not enough free disk space")
    {
        "disk_full"
    } else if text.contains("conflicting files") || text.contains("file conflict") {
        "file_conflict"
    } else if text.contains("failed retrieving")
        || text.contains("could not resolve")
        || text.contains("connection reset")
        || text.contains("network is unreachable")
        || text.contains("temporary failure in name resolution")
    {
        "network_interruption"
    } else {
        "provider_error"
    }
}

fn transaction_reached_mutation(log_path: &std::path::Path) -> Option<bool> {
    let bytes = std::fs::read(log_path).ok()?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    Some(text.contains("processing package changes"))
}

fn parse_stored_plan(record: &OperationRecord) -> Option<OperationPlan> {
    serde_json::from_str(record.plan_json.as_deref()?).ok()
}

fn fail_queued(journal: &mut OperationJournal, record: &OperationRecord, detail: &str, now: u64) {
    let _ = journal.mark_failed(&record.operation_id, detail, now);
}

fn dispatch_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &PacmanLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Pacman.as_str()
        || record.scope != Scope::System.as_str()
        || record.resource_key != PACMAN_SYSTEM_RESOURCE_KEY
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente pacman/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    let validation = if unify_providers::pacman_external::is_external_package_plan(&plan) {
        unify_providers::pacman_external::validate_external_package_plan(&plan, now, config)
    } else {
        validate_lifecycle_plan(&plan, now, config)
    };
    if let Err(error) = validation {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[config.lock_path.as_path()], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome = execute_lifecycle_transaction(&plan, &record.operation_id, config, move || {
        started_callback.store(true, Ordering::SeqCst);
        if let Ok(mut callback_journal) = OperationJournal::open(&journal_path) {
            let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
        }
    });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.status.success() {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_pending_record(journal, record, config, unix_now(), true);
            } else if transaction_reached_mutation(&output.log_path) == Some(false) {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!(
                        "{}: pacman saiu com {} antes da fase de mutação; nova consulta não é necessária para confirmar ausência de efeito (log {})",
                        transaction_failure_class(&output.log_path),
                        output.status,
                        output.log_path.display()
                    ),
                    unix_now(),
                );
            } else {
                let verification =
                    if unify_providers::pacman_external::is_external_package_plan(&plan) {
                        match unify_providers::pacman_external::verify_external_package_state(
                            &plan, config,
                        ) {
                            Ok(value) => value,
                            Err(error) => PacmanStateVerification::Inconclusive(error),
                        }
                    } else {
                        verify_lifecycle_state(&plan, config)
                    };
                match verification {
                    PacmanStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: pacman saiu com {}; nova consulta confirmou ausência de efeito (log {})",
                                transaction_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    PacmanStateVerification::DesiredState
                    | PacmanStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: pacman saiu com {} e a nova consulta não confirmou falta de efeito (log {})",
                                transaction_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    PacmanStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do pacman: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da transação nativa perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn spawn_flatpak_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) = process_flatpak_executor_cycle(
            &journal_path,
            &FlatpakLifecycleConfig::default(),
            unix_now(),
        ) {
            eprintln!("executor Flatpak: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_flatpak_executor_cycle(
    journal_path: &std::path::Path,
    config: &FlatpakLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending =
        journal.operations_pending_verification_for_provider(ProviderId::Flatpak.as_str())?;
    for record in pending {
        worked = true;
        reconcile_flatpak_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Flatpak.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_flatpak_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn reconcile_flatpak_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &FlatpakLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    match verify_flatpak_lifecycle_state(&plan, config) {
        FlatpakStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        FlatpakStateVerification::DesiredState | FlatpakStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        FlatpakStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado Flatpak não mudou",
                now,
            );
        }
        FlatpakStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn flatpak_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("requires the runtime")
        || text.contains("runtime") && text.contains("not found")
    {
        "runtime_missing"
    } else if text.contains("no space left on device") || text.contains("disk full") {
        "disk_full"
    } else if text.contains("could not resolve")
        || text.contains("temporary failure in name resolution")
        || text.contains("network is unreachable")
        || text.contains("connection reset")
        || text.contains("couldn't connect")
        || text.contains("could not connect")
    {
        "network_interruption"
    } else if text.contains("authentication")
        || text.contains("polkit")
        || text.contains("not authorized")
    {
        "authorization_failed"
    } else if text.contains("no remote refs found")
        || text.contains("no such ref")
        || text.contains("remote") && text.contains("not found")
    {
        "remote_or_ref_missing"
    } else {
        "provider_error"
    }
}

fn dispatch_flatpak_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &FlatpakLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Flatpak.as_str()
        || !matches!(record.scope.as_str(), "user" | "system")
        || !record.resource_key.starts_with("flatpak/")
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente flatpak/user ou flatpak/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if let Err(error) = validate_flatpak_lifecycle_plan(&plan, now, config) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome =
        execute_flatpak_lifecycle_transaction(&plan, &record.operation_id, config, move || {
            started_callback.store(true, Ordering::SeqCst);
            if let Ok(mut callback_journal) = OperationJournal::open(&journal_path) {
                let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
            }
        });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.status.success() {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_flatpak_pending_record(journal, record, config, unix_now(), true);
            } else {
                match verify_flatpak_lifecycle_state(&plan, config) {
                    FlatpakStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: flatpak saiu com {}; nova consulta confirmou ausência de efeito (log {})",
                                flatpak_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    FlatpakStateVerification::DesiredState
                    | FlatpakStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: flatpak saiu com {} e a nova consulta não confirmou falta de efeito (log {})",
                                flatpak_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    FlatpakStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do Flatpak: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da transação nativa perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

pub fn spawn_appimage_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) = process_appimage_executor_cycle(
            &journal_path,
            &AppImageLifecycleConfig::default(),
            unix_now(),
        ) {
            eprintln!("executor AppImage: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_appimage_executor_cycle(
    journal_path: &std::path::Path,
    config: &AppImageLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending =
        journal.operations_pending_verification_for_provider(ProviderId::AppImage.as_str())?;
    for record in pending {
        worked = true;
        reconcile_appimage_pending_record(&mut journal, &record, now, true);
    }
    let Some(record) = journal.next_queued_for_provider(ProviderId::AppImage.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_appimage_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn appimage_plan_home(plan: &OperationPlan) -> Result<PathBuf, String> {
    let uid = plan
        .target
        .owner_uid
        .filter(|uid| *uid != 0)
        .ok_or_else(|| "appimage/user exige owner_uid não-root".to_string())?;
    Ok(unify_providers::flatpak::lookup_host_user_account(uid)?.home)
}

fn reconcile_appimage_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    now: u64,
    success_is_confirmed: bool,
) {
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        return;
    };
    let verification = match appimage_plan_home(&plan) {
        Ok(home) => verify_appimage_plan_state(&plan, &home),
        Err(error) => AppImageStateVerification::Inconclusive(error),
    };
    match verification {
        AppImageStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        AppImageStateVerification::DesiredState | AppImageStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        AppImageStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova verificação confirmou que o estado gerenciado não mudou",
                now,
            );
        }
        AppImageStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn appimage_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("substituído") || text.contains("digest") {
        "artifact_changed"
    } else if text.contains("launcher") || text.contains("arquivos externos") {
        "ownership_conflict"
    } else if text.contains("no space left on device") || text.contains("disk full") {
        "disk_full"
    } else if text.contains("failed to connect")
        || text.contains("could not resolve")
        || text.contains("connection reset")
        || text.contains("network is unreachable")
        || text.contains("connection timed out")
    {
        "network_interruption"
    } else if text.contains("permission denied") {
        "permission_denied"
    } else {
        "provider_error"
    }
}

fn dispatch_appimage_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &AppImageLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::AppImage.as_str()
        || record.scope != Scope::User.as_str()
        || !record.resource_key.starts_with("appimage/user/")
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente appimage/user",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if plan
        .target
        .owner_uid
        .map(|uid| record.resource_key != appimage_user_resource_key(uid))
        .unwrap_or(true)
    {
        fail_queued(
            journal,
            record,
            "resource_key diverge do owner_uid do plano",
            now,
        );
        return Ok(());
    }
    let home = match appimage_plan_home(&plan) {
        Ok(home) => home,
        Err(error) => {
            fail_queued(
                journal,
                record,
                &format!("conta do proprietário inválida: {error}"),
                now,
            );
            return Ok(());
        }
    };
    if let Err(error) = validate_appimage_plan(&plan, &home, now) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da mutação: {error:#}"),
            now,
        );
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let journal_path_owned = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome = execute_appimage_transaction(&plan, &record.operation_id, config, move || {
        started_callback.store(true, Ordering::SeqCst);
        if let Ok(mut callback_journal) = OperationJournal::open(&journal_path_owned) {
            let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
        }
    });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.status.success() {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo helper",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_appimage_pending_record(journal, record, unix_now(), true);
            } else {
                match verify_appimage_plan_state(&plan, &home) {
                    AppImageStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: helper saiu com {}; nova verificação confirmou ausência de efeito (log {})",
                                appimage_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    AppImageStateVerification::DesiredState
                    | AppImageStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: helper saiu com {} e a nova verificação não confirmou falta de efeito (log {})",
                                appimage_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    AppImageStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do helper: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da mutação gerenciada perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("mutação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

pub fn spawn_apt_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) =
            process_apt_executor_cycle(&journal_path, &AptLifecycleConfig::default(), unix_now())
        {
            eprintln!("executor APT: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_apt_executor_cycle(
    journal_path: &std::path::Path,
    config: &AptLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending = journal.operations_pending_verification_for_provider(ProviderId::Apt.as_str())?;
    for record in pending {
        worked = true;
        reconcile_apt_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Apt.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_apt_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn reconcile_apt_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &AptLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    if apt_locks_busy(&[
        std::path::Path::new(APT_LOCK_FRONTEND),
        std::path::Path::new(APT_LOCK_DPKG),
        std::path::Path::new(APT_LOCK_LISTS),
        std::path::Path::new(APT_LOCK_ARCHIVES),
    ])
    .is_some()
    {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    }
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    match verify_apt_lifecycle_state(&plan, config) {
        AptStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        AptStateVerification::DesiredState | AptStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        AptStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado nativo não mudou",
                now,
            );
        }
        AptStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn apt_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("could not get lock")
        || text.contains("dpkg frontend is locked")
        || text.contains("dpkg database is locked")
        || text.contains("unable to acquire the dpkg frontend lock")
    {
        "external_lock"
    } else if text.contains("no space left on device")
        || text.contains("disk full")
        || text.contains("write error")
    {
        "disk_full"
    } else if text.contains("failed to fetch")
        || text.contains("temporary failure resolving")
        || text.contains("could not resolve")
        || text.contains("connection failed")
        || text.contains("network is unreachable")
    {
        "network_interruption"
    } else if text.contains("script") && text.contains("failed") {
        "partial_failure"
    } else if text.contains("unmet dependencies")
        || text.contains("broken packages")
        || text.contains("held broken packages")
    {
        "dependency_conflict"
    } else if text.contains("conffile") || text.contains("debconf") {
        "configuration"
    } else {
        "provider_error"
    }
}

fn apt_transaction_reached_mutation(log_path: &std::path::Path) -> Option<bool> {
    let bytes = std::fs::read(log_path).ok()?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    Some(text.contains("unpacking") || text.contains("setting up") || text.contains("removing"))
}

fn dispatch_apt_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &AptLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Apt.as_str()
        || record.scope != Scope::System.as_str()
        || record.resource_key != APT_SYSTEM_RESOURCE_KEY
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente apt/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if let Err(error) = validate_apt_lifecycle_plan(&plan, now, config) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }
    if apt_locks_busy(&[
        std::path::Path::new(APT_LOCK_FRONTEND),
        std::path::Path::new(APT_LOCK_DPKG),
        std::path::Path::new(APT_LOCK_LISTS),
        std::path::Path::new(APT_LOCK_ARCHIVES),
    ])
    .is_some()
    {
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let callback_journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome =
        execute_apt_lifecycle_transaction(&plan, &record.operation_id, config, move || {
            started_callback.store(true, Ordering::SeqCst);
            if let Ok(mut callback_journal) = OperationJournal::open(&callback_journal_path) {
                let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
            }
        });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.status.success() {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_apt_pending_record(journal, record, config, unix_now(), true);
            } else if apt_transaction_reached_mutation(&output.log_path) == Some(false) {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!(
                        "{}: apt-get saiu com {} antes da fase de mutação; nova consulta não é necessária para confirmar ausência de efeito (log {})",
                        apt_failure_class(&output.log_path),
                        output.status,
                        output.log_path.display()
                    ),
                    unix_now(),
                );
            } else {
                match verify_apt_lifecycle_state(&plan, config) {
                    AptStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: apt-get saiu com {}; nova consulta confirmou ausência de efeito (log {})",
                                apt_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    AptStateVerification::DesiredState
                    | AptStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: apt-get saiu com {} e a nova consulta não confirmou falta de efeito (log {})",
                                apt_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    AptStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do apt-get: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da transação nativa perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

pub fn spawn_dnf_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) =
            process_dnf_executor_cycle(&journal_path, &DnfLifecycleConfig::default(), unix_now())
        {
            eprintln!("executor DNF: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_dnf_executor_cycle(
    journal_path: &std::path::Path,
    config: &DnfLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending = journal.operations_pending_verification_for_provider(ProviderId::Dnf.as_str())?;
    for record in pending {
        worked = true;
        reconcile_dnf_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Dnf.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_dnf_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn reconcile_dnf_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &DnfLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    if dnf_locks_busy(&DNF_SYSTEM_REPO_LOCKS.map(std::path::Path::new)).is_some() {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    }
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    match verify_dnf_lifecycle_state(&plan, config) {
        DnfStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        DnfStateVerification::DesiredState | DnfStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        DnfStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado nativo não mudou",
                now,
            );
        }
        DnfStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn dnf_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("waiting for a lock on the system repository")
        || text.contains("system repository") && text.contains("lock")
    {
        "external_lock"
    } else if text.contains("no space left on device")
        || text.contains("disk full")
        || text.contains("write error")
    {
        "disk_full"
    } else if text.contains("failed to download")
        || text.contains("cannot download")
        || text.contains("curl error")
        || text.contains("temporary failure resolving")
        || text.contains("could not resolve")
        || text.contains("network is unreachable")
    {
        "network_interruption"
    } else if text.contains("script") && text.contains("failed") {
        "partial_failure"
    } else if text.contains("unmet dependencies")
        || text.contains("broken dependencies")
        || text.contains("conflicting requests")
        || text.contains("nothing provides")
    {
        "dependency_conflict"
    } else if text.contains("scriptlet")
        || text.contains("%config")
        || text.contains("configuration")
    {
        "configuration"
    } else {
        "provider_error"
    }
}

fn dnf_transaction_reached_mutation(log_path: &std::path::Path) -> Option<bool> {
    let bytes = std::fs::read(log_path).ok()?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    Some(text.contains("running transaction"))
}

fn dispatch_dnf_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &DnfLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Dnf.as_str()
        || record.scope != Scope::System.as_str()
        || record.resource_key != DNF_SYSTEM_RESOURCE_KEY
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente dnf/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if let Err(error) = validate_dnf_lifecycle_plan(&plan, now, config) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }
    if dnf_locks_busy(&DNF_SYSTEM_REPO_LOCKS.map(std::path::Path::new)).is_some() {
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let callback_journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome =
        execute_dnf_lifecycle_transaction(&plan, &record.operation_id, config, move || {
            started_callback.store(true, Ordering::SeqCst);
            if let Ok(mut callback_journal) = OperationJournal::open(&callback_journal_path) {
                let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
            }
        });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.status.success() {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_dnf_pending_record(journal, record, config, unix_now(), true);
            } else if dnf_transaction_reached_mutation(&output.log_path) == Some(false) {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!(
                        "{}: dnf saiu com {} antes da fase de mutação; nova consulta não é necessária para confirmar ausência de efeito (log {})",
                        dnf_failure_class(&output.log_path),
                        output.status,
                        output.log_path.display()
                    ),
                    unix_now(),
                );
            } else {
                match verify_dnf_lifecycle_state(&plan, config) {
                    DnfStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: dnf saiu com {}; nova consulta confirmou ausência de efeito (log {})",
                                dnf_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    DnfStateVerification::DesiredState
                    | DnfStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: dnf saiu com {} e a nova consulta não confirmou falta de efeito (log {})",
                                dnf_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    DnfStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do dnf: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da transação nativa perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

pub fn spawn_zypper_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) = process_zypper_executor_cycle(
            &journal_path,
            &ZypperLifecycleConfig::default(),
            unix_now(),
        ) {
            eprintln!("executor ZYPPER: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_zypper_executor_cycle(
    journal_path: &std::path::Path,
    config: &ZypperLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending =
        journal.operations_pending_verification_for_provider(ProviderId::Zypper.as_str())?;
    for record in pending {
        worked = true;
        reconcile_zypper_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Zypper.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_zypper_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn reconcile_zypper_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &ZypperLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    if zypper_locks_busy(&ZYPPER_SYSTEM_LOCKS.map(std::path::Path::new)).is_some() {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    }
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    match verify_zypper_lifecycle_state(&plan, config) {
        ZypperStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        ZypperStateVerification::DesiredState | ZypperStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        ZypperStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado nativo não mudou",
                now,
            );
        }
        ZypperStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn zypper_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("system management is locked")
        || text.contains("zypp") && text.contains("locked")
    {
        "external_lock"
    } else if text.contains("no space left on device")
        || text.contains("disk full")
        || text.contains("write error")
    {
        "disk_full"
    } else if text.contains("failed to download")
        || text.contains("cannot download")
        || text.contains("curl error")
        || text.contains("temporary failure resolving")
        || text.contains("could not resolve")
        || text.contains("network is unreachable")
    {
        "network_interruption"
    } else if text.contains("script") && text.contains("failed") {
        "partial_failure"
    } else if text.contains("unmet dependencies")
        || text.contains("broken dependencies")
        || text.contains("conflicting requests")
        || text.contains("nothing provides")
    {
        "dependency_conflict"
    } else if text.contains("scriptlet")
        || text.contains("%config")
        || text.contains("configuration")
    {
        "configuration"
    } else {
        "provider_error"
    }
}

fn zypper_transaction_reported_complete(status: &std::process::ExitStatus) -> bool {
    // 102/103 são códigos informativos de sucesso documentados. 104/106 são
    // informações de incapacidade/repos ignorados e 107 indica script RPM com
    // falha; esses passam pela verificação de falha/parcial, nunca como sucesso direto.
    status.success() || matches!(status.code(), Some(102 | 103))
}

fn zypper_transaction_reached_mutation(log_path: &std::path::Path) -> Option<bool> {
    let bytes = std::fs::read(log_path).ok()?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    Some(text.contains("id=\"install-resolvable\"") || text.contains("id=\"remove-resolvable\""))
}

fn dispatch_zypper_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &ZypperLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Zypper.as_str()
        || record.scope != Scope::System.as_str()
        || record.resource_key != ZYPPER_SYSTEM_RESOURCE_KEY
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente zypper/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if zypper_locks_busy(&ZYPPER_SYSTEM_LOCKS.map(std::path::Path::new)).is_some() {
        return Ok(());
    }
    if let Err(error) = validate_zypper_lifecycle_plan(&plan, now, config) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let callback_journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let outcome =
        execute_zypper_lifecycle_transaction(&plan, &record.operation_id, config, move || {
            started_callback.store(true, Ordering::SeqCst);
            if let Ok(mut callback_journal) = OperationJournal::open(&callback_journal_path) {
                let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
            }
        });

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if zypper_transaction_reported_complete(&output.status) {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_zypper_pending_record(journal, record, config, unix_now(), true);
            } else if zypper_transaction_reached_mutation(&output.log_path) == Some(false) {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!(
                        "{}: zypper saiu com {} antes da fase de mutação; nova consulta não é necessária para confirmar ausência de efeito (log {})",
                        zypper_failure_class(&output.log_path),
                        output.status,
                        output.log_path.display()
                    ),
                    unix_now(),
                );
            } else {
                match verify_zypper_lifecycle_state(&plan, config) {
                    ZypperStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: zypper saiu com {}; nova consulta confirmou ausência de efeito (log {})",
                                zypper_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    ZypperStateVerification::DesiredState
                    | ZypperStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: zypper saiu com {} e a nova consulta não confirmou falta de efeito (log {})",
                                zypper_failure_class(&output.log_path),
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    ZypperStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha do zypper: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da transação nativa perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}

pub fn spawn_snap_lifecycle_executor(journal_path: PathBuf) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if let Err(error) =
            process_snap_executor_cycle(&journal_path, &SnapLifecycleConfig::default(), unix_now())
        {
            eprintln!("executor SNAP: {error:#}");
        }
        thread::sleep(Duration::from_millis(500));
    })
}

pub fn process_snap_executor_cycle(
    journal_path: &std::path::Path,
    config: &SnapLifecycleConfig,
    now: u64,
) -> Result<bool> {
    let mut worked = false;
    let mut journal = OperationJournal::open(journal_path)?;
    let pending =
        journal.operations_pending_verification_for_provider(ProviderId::Snap.as_str())?;
    for record in pending {
        worked = true;
        reconcile_snap_pending_record(&mut journal, &record, config, now, true);
    }

    let Some(record) = journal.next_queued_for_provider(ProviderId::Snap.as_str())? else {
        return Ok(worked);
    };
    worked = true;
    dispatch_snap_record(&mut journal, journal_path, &record, config, now)?;
    Ok(worked)
}

fn snap_change_in_progress(config: &SnapLifecycleConfig, record: &OperationRecord) -> bool {
    let log_path = snap_log_path(config, &record.operation_id);
    let Some(change_id) = extract_change_id_from_log(&log_path) else {
        return false;
    };
    let Ok(change) = query_change_with_socket(&config.socket, &change_id) else {
        return false;
    };
    change
        .get("result")
        .and_then(|result| result.get("ready"))
        .and_then(serde_json::Value::as_bool)
        == Some(false)
}

fn reconcile_snap_pending_record(
    journal: &mut OperationJournal,
    record: &OperationRecord,
    config: &SnapLifecycleConfig,
    now: u64,
    success_is_confirmed: bool,
) {
    if snap_change_in_progress(config, record) {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    }
    if snap_changes_busy_with_socket(&config.socket).unwrap_or(true) {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    }
    let Some(plan) = parse_stored_plan(record) else {
        let _ = journal.reconcile(
            record.operation_id.as_str(),
            VerificationResult::Inconclusive,
            now,
        );
        return;
    };
    match verify_snap_lifecycle_state(&plan, config) {
        SnapStateVerification::DesiredState if success_is_confirmed => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::ConfirmedSuccess,
                now,
            );
        }
        SnapStateVerification::DesiredState | SnapStateVerification::UnexpectedState(_) => {
            let _ = journal.reconcile(
                &record.operation_id,
                VerificationResult::PartialFailure,
                now,
            );
        }
        SnapStateVerification::Unchanged => {
            let _ = journal.mark_failed(
                &record.operation_id,
                "nova consulta confirmou que o estado snapd não mudou",
                now,
            );
        }
        SnapStateVerification::Inconclusive(_) => {
            let _ = journal.reconcile(&record.operation_id, VerificationResult::Inconclusive, now);
        }
    }
}

fn snap_failure_class(log_path: &std::path::Path) -> &'static str {
    let Ok(bytes) = std::fs::read(log_path) else {
        return "provider_error";
    };
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).to_ascii_lowercase();
    if text.contains("access denied")
        || text.contains("not authorized")
        || text.contains("permission denied")
    {
        "authorization_denied"
    } else if text.contains("snap not found") || text.contains("snap-not-found") {
        "missing_target"
    } else if text.contains("channel")
        && (text.contains("not found") || text.contains("unavailable"))
    {
        "channel_unavailable"
    } else if text.contains("no space left") || text.contains("disk full") {
        "disk_full"
    } else if text.contains("network")
        || text.contains("download")
        || text.contains("temporary failure")
        || text.contains("could not resolve")
        || text.contains("timeout")
    {
        "network_interruption"
    } else if text.contains("snapd indisponível") || text.contains("socket snapd") {
        "service_unavailable"
    } else {
        "provider_error"
    }
}

fn dispatch_snap_record(
    journal: &mut OperationJournal,
    journal_path: &std::path::Path,
    record: &OperationRecord,
    config: &SnapLifecycleConfig,
    now: u64,
) -> Result<()> {
    if record.provider != ProviderId::Snap.as_str()
        || record.scope != Scope::System.as_str()
        || record.resource_key != SNAP_SYSTEM_RESOURCE_KEY
    {
        fail_queued(
            journal,
            record,
            "executor desta fatia suporta somente snap/system",
            now,
        );
        return Ok(());
    }
    let Some(plan) = parse_stored_plan(record) else {
        fail_queued(
            journal,
            record,
            "plano completo ausente ou inválido; use SubmitPlannedOperation",
            now,
        );
        return Ok(());
    };
    if plan.id != record.plan_id || plan.target.key() != record.target_key {
        fail_queued(
            journal,
            record,
            "plano persistido diverge do alvo enfileirado",
            now,
        );
        return Ok(());
    }
    if snap_changes_busy_with_socket(&config.socket).unwrap_or(true) {
        return Ok(());
    }
    if let Err(error) = validate_snap_lifecycle_plan(&plan, now, config) {
        fail_queued(
            journal,
            record,
            &format!("plano rejeitado antes da transação: {error}"),
            now,
        );
        return Ok(());
    }

    match journal.begin_dispatch(&record.operation_id, &[], now)? {
        BeginOutcome::Dispatching => {}
        BeginOutcome::ExternalLockBusy(_) => return Ok(()),
        BeginOutcome::NotQueued(_) => return Ok(()),
    }

    let started = Arc::new(AtomicBool::new(false));
    let started_callback = Arc::clone(&started);
    let callback_journal_path = journal_path.to_path_buf();
    let progress_journal_path = journal_path.to_path_buf();
    let operation_id = record.operation_id.clone();
    let progress_operation_id = record.operation_id.clone();
    let outcome = execute_snap_lifecycle_transaction(
        &plan,
        &record.operation_id,
        config,
        move || {
            started_callback.store(true, Ordering::SeqCst);
            if let Ok(mut callback_journal) = OperationJournal::open(&callback_journal_path) {
                let _ = callback_journal.mark_provider_started(&operation_id, unix_now());
            }
        },
        move |detail| {
            if let Ok(mut progress_journal) = OperationJournal::open(&progress_journal_path) {
                let _ = progress_journal.update_active_detail(
                    &progress_operation_id,
                    detail,
                    unix_now(),
                );
            }
        },
    );

    match outcome {
        Ok(output) => {
            if !started.load(Ordering::SeqCst) {
                let _ = journal.mark_provider_started(&record.operation_id, unix_now());
            }
            if output.success {
                let reported = journal.mark_success_reported(&record.operation_id, unix_now());
                if !reported.unwrap_or(false) {
                    let _ = journal.mark_unknown(
                        &record.operation_id,
                        "journal não aceitou o resultado reportado pelo provider",
                        unix_now(),
                    );
                    return Ok(());
                }
                reconcile_snap_pending_record(journal, record, config, unix_now(), true);
            } else {
                match verify_snap_lifecycle_state(&plan, config) {
                    SnapStateVerification::Unchanged => {
                        let _ = journal.mark_failed(
                            &record.operation_id,
                            &format!(
                                "{}: snapd change {} terminou {}; nova consulta confirmou ausência de efeito (log {})",
                                snap_failure_class(&output.log_path),
                                output.change_id,
                                output.status,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    SnapStateVerification::DesiredState
                    | SnapStateVerification::UnexpectedState(_) => {
                        let _ = journal.mark_partial_failure(
                            &record.operation_id,
                            &format!(
                                "{}: snapd change {} terminou {} e a nova consulta não confirmou falta de efeito: {} (log {})",
                                snap_failure_class(&output.log_path),
                                output.change_id,
                                output.status,
                                output.detail,
                                output.log_path.display()
                            ),
                            unix_now(),
                        );
                    }
                    SnapStateVerification::Inconclusive(detail) => {
                        let _ = journal.mark_unknown(
                            &record.operation_id,
                            &format!("verificação inconclusiva após falha snapd: {detail}"),
                            unix_now(),
                        );
                    }
                }
            }
        }
        Err(error) => {
            if error.contains("aguardar") {
                let _ = journal.mark_unknown(
                    &record.operation_id,
                    &format!("resultado da change snapd perdido: {error}"),
                    unix_now(),
                );
            } else {
                let _ = journal.mark_failed(
                    &record.operation_id,
                    &format!("transação snapd não iniciada: {error}"),
                    unix_now(),
                );
            }
        }
    }
    Ok(())
}
