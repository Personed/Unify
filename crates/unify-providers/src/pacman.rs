use crate::process::{run_inventory_query, run_native_transaction, TransactionOutput};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanError, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PacmanPackage {
    pub repository: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub architecture: String,
    pub depends_on: Vec<String>,
    pub provides: Vec<String>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PacmanSearchResult {
    pub repository: String,
    pub name: String,
    pub version: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SyncDatabaseState {
    Missing,
    Current { oldest_age_secs: u64 },
    Stale { oldest_age_secs: u64 },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum PacmanPlanError {
    MissingSyncDatabase,
    StaleSyncDatabase { oldest_age_secs: u64 },
    Plan(PlanError),
}

pub fn parse_sync_info(input: &str) -> Result<PacmanPackage> {
    let mut fields = std::collections::BTreeMap::new();
    for line in input.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        fields.insert(key.trim().to_string(), value.trim().to_string());
    }
    let get = |key: &str| {
        fields
            .get(key)
            .cloned()
            .filter(|v| !v.is_empty() && v != "None")
    };
    let repository = get("Repository").context("Repository ausente")?;
    let name = get("Name").context("Name ausente")?;
    let version = get("Version").context("Version ausente")?;
    let architecture = get("Architecture").context("Architecture ausente")?;
    ensure!(!name.contains(char::is_whitespace), "nome inválido");
    let list = |key| {
        get(key)
            .map(|v| v.split_ascii_whitespace().map(str::to_string).collect())
            .unwrap_or_default()
    };
    Ok(PacmanPackage {
        repository,
        name,
        version,
        description: get("Description"),
        architecture,
        depends_on: list("Depends On"),
        provides: list("Provides"),
    })
}

pub fn parse_sync_search(input: &str) -> Result<Vec<PacmanSearchResult>> {
    let mut rows = Vec::new();
    for line in input
        .lines()
        .filter(|line| !line.starts_with(char::is_whitespace))
    {
        let mut parts = line.split_ascii_whitespace();
        let head = parts.next().context("linha vazia")?;
        let version = parts.next().context("versão ausente")?;
        let installed = parts.any(|part| part == "[installed]");
        let Some((repository, name)) = head.split_once('/') else {
            bail!("linha sem repositório")
        };
        rows.push(PacmanSearchResult {
            repository: repository.into(),
            name: name.into(),
            version: version.into(),
            installed,
        });
    }
    Ok(rows)
}

pub fn sync_database_state(
    sync_dir: &Path,
    now: u64,
    max_age_secs: u64,
) -> Result<SyncDatabaseState> {
    let mut oldest = 0u64;
    let mut count = 0usize;
    for entry in fs::read_dir(sync_dir).with_context(|| sync_dir.display().to_string())? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().ends_with(".db") {
            let modified = entry
                .metadata()?
                .modified()?
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            oldest = oldest.max(now.saturating_sub(modified));
            count += 1;
        }
    }
    if count == 0 {
        return Ok(SyncDatabaseState::Missing);
    }
    Ok(if oldest > max_age_secs {
        SyncDatabaseState::Stale {
            oldest_age_secs: oldest,
        }
    } else {
        SyncDatabaseState::Current {
            oldest_age_secs: oldest,
        }
    })
}

pub fn query_sync_search(term: &str, dbpath: Option<&Path>) -> Result<Vec<PacmanSearchResult>> {
    let db = dbpath.map(|p| p.display().to_string());
    let owned;
    let args: &[&str] = if let Some(db) = &db {
        owned = ["--dbpath", db.as_str(), "--sync", "--search", term];
        &owned
    } else {
        &["--sync", "--search", term]
    };
    let output = run_inventory_query("/usr/bin/pacman", args).context("/usr/bin/pacman")?;
    ensure!(
        output.status.success(),
        "pacman -Ss saiu com {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    parse_sync_search(std::str::from_utf8(&output.stdout).context("saída não UTF-8")?)
}

pub fn query_package_info(name: &str, dbpath: Option<&Path>) -> Result<PacmanPackage> {
    let db = dbpath.map(|p| p.display().to_string());
    let owned;
    let args: &[&str] = if let Some(db) = &db {
        owned = ["--dbpath", db.as_str(), "--sync", "--info", name];
        &owned
    } else {
        &["--sync", "--info", name]
    };
    let output = run_inventory_query("/usr/bin/pacman", args).context("/usr/bin/pacman")?;
    ensure!(
        output.status.success(),
        "pacman -Si saiu com {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    parse_sync_info(std::str::from_utf8(&output.stdout).context("saída não UTF-8")?)
}

pub fn build_package_plan(
    package: &PacmanPackage,
    action: OperationAction,
    target: Installation,
    now: u64,
    state: SyncDatabaseState,
) -> Result<OperationPlan, PacmanPlanError> {
    match state {
        SyncDatabaseState::Missing => return Err(PacmanPlanError::MissingSyncDatabase),
        SyncDatabaseState::Stale { oldest_age_secs } => {
            return Err(PacmanPlanError::StaleSyncDatabase { oldest_age_secs })
        }
        SyncDatabaseState::Current { .. } => {}
    }
    let mut effects = vec![PlannedEffect {
        kind: "pacman_package".into(),
        description: format!("{:?} {} {}", action, package.repository, package.name),
        reversible: false,
    }];
    effects.extend(package.depends_on.iter().map(|dep| PlannedEffect {
        kind: "pacman_dependency".into(),
        description: dep.clone(),
        reversible: false,
    }));
    effects.push(PlannedEffect { kind: "pacman_system_consistency".into(), description: "Pacman exige consistência da base completa; atualização parcial após sincronização não é fluxo suportado".into(), reversible: false });
    if action == OperationAction::Update {
        effects.push(PlannedEffect { kind: "pacman_full_system_upgrade".into(), description: "a execução usa transação completa equivalente a pacman -Syu; o alvo é verificado dentro desse alcance".into(), reversible: false });
    }
    build_plan(PlanInput {
        action,
        target,
        created_at: now,
        valid_for_secs: 900,
        to_version: Some(package.version.clone()),
        effects,
        preconditions: vec![],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(PacmanPlanError::Plan)
}
pub fn build_full_system_upgrade_plan(
    now: u64,
    state: SyncDatabaseState,
) -> Result<OperationPlan, PacmanPlanError> {
    match state {
        SyncDatabaseState::Missing => return Err(PacmanPlanError::MissingSyncDatabase),
        SyncDatabaseState::Stale { oldest_age_secs } => {
            return Err(PacmanPlanError::StaleSyncDatabase { oldest_age_secs })
        }
        SyncDatabaseState::Current { .. } => {}
    }
    let target = Installation::new(
        ProviderId::Pacman,
        Scope::System,
        "arch-base-system",
        "arch-base-system",
    );
    build_plan(PlanInput {
        action: OperationAction::Update,
        target,
        created_at: now,
        valid_for_secs: 900,
        to_version: None,
        effects: vec![PlannedEffect { kind: "pacman_full_system_upgrade".into(), description: "transação completa de atualização da base Arch pelo Pacman; nenhuma atualização parcial é planejada".into(), reversible: false }],
        preconditions: vec![PlanPrecondition { kind: "sync_database_current".into(), description: "índices core/extra sincronizados e dentro da validade".into() }],
        confidence: PlanConfidence::Estimated,
    }).map_err(PacmanPlanError::Plan)
}

pub const PACMAN_SYSTEM_RESOURCE_KEY: &str = "pacman/system";
pub const PACMAN_BASE_TARGET: &str = "arch-base-system";
pub const PACMAN_SYNC_DB_TARGET: &str = "pacman-sync-database";
pub const PACMAN_SYNC_DIR: &str = "/var/lib/pacman/sync";

pub fn sync_database_fingerprint(sync_dir: &Path) -> Result<String> {
    let mut entries = Vec::new();
    match fs::read_dir(sync_dir) {
        Ok(read_dir) => {
            for entry in read_dir {
                let entry = entry?;
                if !entry.file_name().to_string_lossy().ends_with(".db") {
                    continue;
                }
                let metadata = entry.metadata()?;
                let modified = metadata
                    .modified()?
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                entries.push((
                    entry.file_name().to_string_lossy().into_owned(),
                    metadata.len(),
                    modified,
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context(sync_dir.display().to_string()),
    }
    entries.sort();
    let mut hasher = Sha256::new();
    for (name, len, modified) in entries {
        hasher.update(name.as_bytes());
        hasher.update(len.to_le_bytes());
        hasher.update(modified.to_le_bytes());
    }
    use std::fmt::Write;
    Ok(hasher
        .finalize()
        .iter()
        .fold(String::new(), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        }))
}

pub fn build_sync_database_repair_plan(now: u64) -> Result<OperationPlan, String> {
    build_sync_database_repair_plan_in(Path::new(PACMAN_SYNC_DIR), now)
}

pub fn build_sync_database_repair_plan_in(
    sync_dir: &Path,
    now: u64,
) -> Result<OperationPlan, String> {
    let state =
        sync_database_state(sync_dir, now, 7 * 86_400).map_err(|error| error.to_string())?;
    let state_description = match state {
        SyncDatabaseState::Missing => "base sync ausente".to_string(),
        SyncDatabaseState::Stale { oldest_age_secs } => {
            format!("base sync obsoleta há pelo menos {oldest_age_secs} segundos")
        }
        SyncDatabaseState::Current { .. } => {
            return Err("base sync já está dentro da validade; reparo não é necessário".into())
        }
    };
    let fingerprint = sync_database_fingerprint(sync_dir).map_err(|error| error.to_string())?;
    let mut target = Installation::new(
        ProviderId::Pacman,
        Scope::System,
        PACMAN_SYNC_DB_TARGET,
        PACMAN_SYNC_DB_TARGET,
    );
    target.revision = Some(fingerprint);
    build_plan(PlanInput {
        action: OperationAction::Repair,
        target,
        created_at: now,
        valid_for_secs: 300,
        to_version: None,
        effects: vec![
            PlannedEffect {
                kind: "pacman_sync_database_refresh".into(),
                description: format!(
                    "Repara somente as bases sync em {PACMAN_SYNC_DIR} com transação nativa `pacman -Sy`; diagnóstico: {state_description}. Nenhum pacote é instalado, atualizado ou removido."
                ),
                reversible: false,
            },
            PlannedEffect {
                kind: "rollback_not_guaranteed".into(),
                description: "Não há rollback do estado anterior da base sync nem garantia de atomicidade com alterações externas concorrentes.".into(),
                reversible: false,
            },
        ],
        preconditions: vec![
            PlanPrecondition {
                kind: "sync_database_fingerprint".into(),
                description: "arquivos .db observados no planejamento permanecem inalterados até a execução".into(),
            },
            PlanPrecondition {
                kind: "native_lock_preserved".into(),
                description: "locks nativos do Pacman são respeitados e nunca removidos pelo Unify".into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano de reparo inválido: {error:?}"))
}

#[derive(Debug, Clone)]
pub struct PacmanLifecycleConfig {
    pub executable: PathBuf,
    pub lock_path: PathBuf,
    pub transaction_log_dir: PathBuf,
    pub supported_host: bool,
}

impl Default for PacmanLifecycleConfig {
    fn default() -> Self {
        Self {
            executable: "/usr/bin/pacman".into(),
            lock_path: "/var/lib/pacman/db.lck".into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
            supported_host: host_supports_pacman_lifecycle(),
        }
    }
}

pub fn host_supports_pacman_lifecycle() -> bool {
    crate::Distribution::detect()
        .ok()
        .and_then(crate::Distribution::provider)
        == Some(ProviderId::Pacman)
        && crate::detect_native_write_compatibility()
            == crate::NativeWriteCompatibility::Traditional
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct PacmanLocalPackage {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum PacmanStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_' | '+' | '-'))
        && !name.starts_with('-')
}

fn executable_string(config: &PacmanLifecycleConfig) -> Result<&str, String> {
    config
        .executable
        .to_str()
        .filter(|value| Path::new(value).is_absolute())
        .ok_or_else(|| "executável Pacman deve ser caminho absoluto UTF-8".into())
}

fn query_package_info_with_executable(
    executable: &str,
    name: &str,
) -> Result<PacmanPackage, String> {
    let output = run_inventory_query(executable, &["--sync", "--info", name])
        .map_err(|error| format!("consulta pacman -Si falhou: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "pacman -Si {name} saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída pacman -Si não UTF-8".to_string())?;
    parse_sync_info(stdout).map_err(|error| format!("metadados pacman -Si inválidos: {error:#}"))
}

pub fn query_local_package_with_executable(
    executable: &str,
    name: &str,
) -> Result<Option<PacmanLocalPackage>, String> {
    if !valid_package_name(name) {
        return Err("nome de pacote inseguro ou inválido".into());
    }
    let output = run_inventory_query(executable, &["--query", "--color", "never", name])
        .map_err(|error| format!("consulta pacman -Q falhou: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("not found") {
            return Ok(None);
        }
        return Err(format!(
            "pacman -Q {name} saiu com {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    let stdout =
        std::str::from_utf8(&output.stdout).map_err(|_| "saída pacman -Q não UTF-8".to_string())?;
    let line = stdout
        .lines()
        .next()
        .ok_or_else(|| "pacman -Q sem saída".to_string())?;
    let parts: Vec<_> = line.split_ascii_whitespace().collect();
    let [installed_name, version] = parts.as_slice() else {
        return Err("registro pacman -Q inválido".into());
    };
    if installed_name != &name {
        return Err("pacman -Q retornou pacote diferente do alvo".into());
    }
    Ok(Some(PacmanLocalPackage {
        name: (*installed_name).into(),
        version: (*version).into(),
    }))
}

fn query_pending_upgrades(executable: &str) -> Result<Vec<String>, String> {
    let output = run_inventory_query(executable, &["--query", "--upgrades", "--color", "never"])
        .map_err(|error| format!("consulta pacman -Qu falhou: {error}"))?;
    if !output.status.success() {
        let empty_quiet_failure =
            output.stdout.is_empty() && output.stderr.is_empty() && output.status.code() == Some(1);
        if !empty_quiet_failure {
            return Err(format!(
                "pacman -Qu saiu com {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída pacman -Qu não UTF-8".to_string())?;
    Ok(stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect())
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &PacmanLifecycleConfig,
) -> Result<(), String> {
    if !config.supported_host {
        return Err("host não é Arch tradicional com Pacman suportado".into());
    }
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Pacman
        || plan.target.source.scope != Scope::System
    {
        return Err("somente alvos pacman/system são executáveis nesta fatia".into());
    }
    if plan.action == OperationAction::Repair {
        if plan.target.native_id != PACMAN_SYNC_DB_TARGET
            || plan.target.locator != PACMAN_SYNC_DB_TARGET
            || plan.target.owner_uid.is_some()
        {
            return Err(
                "reparo Pacman validado cobre somente pacman-sync-database em system".into(),
            );
        }
        if !plan
            .effects
            .iter()
            .any(|effect| effect.kind == "pacman_sync_database_refresh")
        {
            return Err("reparo Pacman exige efeito explícito pacman_sync_database_refresh".into());
        }
        let sync_dir = Path::new(PACMAN_SYNC_DIR);
        let current = sync_database_fingerprint(sync_dir)
            .map_err(|error| format!("diagnóstico da base sync: {error:#}"))?;
        if Some(&current) != plan.target.revision.as_ref() {
            return Err("plano obsoleto: base sync mudou após o planejamento".into());
        }
        match sync_database_state(sync_dir, now, 7 * 86_400)
            .map_err(|error| format!("estado da base sync: {error:#}"))?
        {
            SyncDatabaseState::Missing | SyncDatabaseState::Stale { .. } => return Ok(()),
            SyncDatabaseState::Current { .. } => {
                return Err("plano obsoleto: base sync já está dentro da validade".into())
            }
        }
    }
    let name = plan.target.native_id.as_str();
    let base_update = name == PACMAN_BASE_TARGET && plan.target.locator == PACMAN_BASE_TARGET;
    if !base_update && !valid_package_name(name) {
        return Err("nome de pacote inseguro ou inválido".into());
    }
    if plan.target.locator != name {
        return Err("localizador Pacman deve ser o nome nativo exato".into());
    }
    let executable = executable_string(config)?;
    match plan.action {
        OperationAction::Install => {
            if base_update {
                return Err("alvo reservado de base não é instalável".into());
            }
            let sync = query_package_info_with_executable(executable, name)?;
            if sync.name != name {
                return Err("pacman -Si retornou pacote diferente do alvo".into());
            }
            if let Some(to_version) = &plan.to_version {
                if to_version != &sync.version {
                    return Err(format!(
                        "plano obsoleto: índice oferece {}, plano esperava {to_version}",
                        sync.version
                    ));
                }
            }
            if query_local_package_with_executable(executable, name)?.is_some() {
                return Err("plano obsoleto: pacote já está instalado".into());
            }
        }
        OperationAction::Remove => {
            if base_update {
                return Err("a base do sistema não é removível".into());
            }
            let local = query_local_package_with_executable(executable, name)?
                .ok_or_else(|| "plano obsoleto: pacote não está instalado".to_string())?;
            let planned = plan
                .from_version
                .as_ref()
                .or(plan.target.version.as_ref())
                .ok_or_else(|| "remoção exige versão instalada conhecida".to_string())?;
            if planned != &local.version {
                return Err(format!(
                    "plano obsoleto: instalado é {}, plano esperava {planned}",
                    local.version
                ));
            }
        }
        OperationAction::Repair => {
            return Err("reparo Pacman fora do alvo documentado não é suportado".into());
        }
        OperationAction::Update => {
            if !plan
                .effects
                .iter()
                .any(|effect| effect.kind == "pacman_full_system_upgrade")
            {
                return Err(
                    "atualização Pacman exige efeito explícito pacman_full_system_upgrade".into(),
                );
            }
            if base_update {
            } else {
                let local = query_local_package_with_executable(executable, name)?
                    .ok_or_else(|| "plano obsoleto: pacote não está instalado".to_string())?;
                let planned = plan
                    .from_version
                    .as_ref()
                    .or(plan.target.version.as_ref())
                    .ok_or_else(|| "atualização exige versão instalada conhecida".to_string())?;
                if planned != &local.version {
                    return Err(format!(
                        "plano obsoleto: instalado é {}, plano esperava {planned}",
                        local.version
                    ));
                }
                if let Some(to_version) = &plan.to_version {
                    let sync = query_package_info_with_executable(executable, name)?;
                    if to_version != &sync.version {
                        return Err(format!(
                            "plano obsoleto: índice oferece {}, plano esperava {to_version}",
                            sync.version
                        ));
                    }
                }
                if !plan.effects.iter().any(|effect| {
                    effect.kind == "pacman_full_system_upgrade"
                        || effect.kind == "pacman_system_consistency"
                }) {
                    return Err(
                        "atualização Pacman deve revelar o alcance da consistência da base".into(),
                    );
                }
            }
        }
    }
    Ok(())
}

pub fn lifecycle_transaction_args(plan: &OperationPlan) -> Result<Vec<String>, String> {
    let name = plan.target.native_id.as_str();
    let args: Vec<&str> = match plan.action {
        OperationAction::Install => vec![
            "--sync",
            "--noconfirm",
            "--needed",
            "--noprogressbar",
            "--color",
            "never",
            name,
        ],
        OperationAction::Update => vec![
            "--sync",
            "--refresh",
            "--sysupgrade",
            "--noconfirm",
            "--noprogressbar",
            "--color",
            "never",
        ],
        OperationAction::Remove => vec![
            "--remove",
            "--noconfirm",
            "--noprogressbar",
            "--color",
            "never",
            name,
        ],
        OperationAction::Repair => vec![
            "--sync",
            "--refresh",
            "--noconfirm",
            "--noprogressbar",
            "--color",
            "never",
        ],
    };
    Ok(args.into_iter().map(str::to_string).collect())
}

pub fn execute_lifecycle_transaction(
    plan: &OperationPlan,
    operation_id: &str,
    config: &PacmanLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para log de transação".into());
    }
    let executable = executable_string(config)?;
    let mut args = lifecycle_transaction_args(plan)?;
    if crate::pacman_external::is_external_package_plan(plan) {
        let staged = crate::pacman_external::stage_external_package(plan, operation_id, config)?;
        let staged = staged
            .to_str()
            .ok_or_else(|| "caminho staged não é UTF-8".to_string())?;
        args = [
            "--upgrade",
            "--noconfirm",
            "--noprogressbar",
            "--color",
            "never",
            staged,
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.pacman.log"));
    run_native_transaction(executable, &refs, &log_path, on_provider_started)
        .map_err(|error| format!("falha ao executar transação Pacman: {error}"))
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &PacmanLifecycleConfig,
) -> PacmanStateVerification {
    let result = verify_lifecycle_state_result(plan, config);
    match result {
        Ok(value) => value,
        Err(error) => PacmanStateVerification::Inconclusive(error),
    }
}

fn verify_lifecycle_state_result(
    plan: &OperationPlan,
    config: &PacmanLifecycleConfig,
) -> Result<PacmanStateVerification, String> {
    let executable = executable_string(config)?;
    let name = plan.target.native_id.as_str();
    match plan.action {
        OperationAction::Install => {
            let local = query_local_package_with_executable(executable, name)?;
            match (local, &plan.to_version) {
                (None, _) => Ok(PacmanStateVerification::Unchanged),
                (Some(local), Some(expected)) if &local.version != expected => {
                    Ok(PacmanStateVerification::UnexpectedState(format!(
                        "instalado {}, esperado {expected}",
                        local.version
                    )))
                }
                (Some(_), _) => Ok(PacmanStateVerification::DesiredState),
            }
        }
        OperationAction::Remove => {
            let local = query_local_package_with_executable(executable, name)?;
            match local {
                None => Ok(PacmanStateVerification::DesiredState),
                Some(local) => {
                    let planned = plan.from_version.as_ref().or(plan.target.version.as_ref());
                    if planned == Some(&local.version) {
                        Ok(PacmanStateVerification::Unchanged)
                    } else {
                        Ok(PacmanStateVerification::UnexpectedState(format!(
                            "pacote permanece instalado como {}",
                            local.version
                        )))
                    }
                }
            }
        }
        OperationAction::Repair => {
            if name != PACMAN_SYNC_DB_TARGET {
                return Ok(PacmanStateVerification::UnexpectedState(
                    "alvo de reparo inesperado".into(),
                ));
            }
            let sync_dir = Path::new(PACMAN_SYNC_DIR);
            let current = sync_database_fingerprint(sync_dir)
                .map_err(|error| format!("diagnóstico da base sync: {error:#}"))?;
            match sync_database_state(sync_dir, 0, 0)
                .map_err(|error| format!("estado da base sync: {error:#}"))?
            {
                SyncDatabaseState::Current { .. }
                    if plan.target.revision.as_deref() != Some(current.as_str()) =>
                {
                    Ok(PacmanStateVerification::DesiredState)
                }
                SyncDatabaseState::Current { .. } => Ok(PacmanStateVerification::Unchanged),
                SyncDatabaseState::Missing | SyncDatabaseState::Stale { .. } => {
                    Ok(PacmanStateVerification::Unchanged)
                }
            }
        }
        OperationAction::Update if name == PACMAN_BASE_TARGET => {
            let pending = query_pending_upgrades(executable)?;
            if pending.is_empty() {
                Ok(PacmanStateVerification::DesiredState)
            } else {
                Ok(PacmanStateVerification::UnexpectedState(format!(
                    "{} atualizações ainda pendentes",
                    pending.len()
                )))
            }
        }
        OperationAction::Update => {
            let local = query_local_package_with_executable(executable, name)?
                .ok_or_else(|| "pacote ausente após atualização".to_string())?;
            let from = plan.from_version.as_ref().or(plan.target.version.as_ref());
            if Some(&local.version) != from {
                if let Some(expected) = &plan.to_version {
                    if &local.version != expected {
                        return Ok(PacmanStateVerification::UnexpectedState(format!(
                            "instalado {}, esperado {expected}",
                            local.version
                        )));
                    }
                }
                Ok(PacmanStateVerification::DesiredState)
            } else {
                Ok(PacmanStateVerification::Unchanged)
            }
        }
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use unify_core::{OperationAction, PlanConfidence, PlanInput};

    fn plan(action: OperationAction, name: &str) -> OperationPlan {
        let mut target = Installation::new(ProviderId::Pacman, Scope::System, name, name);
        target.version = Some("1.0-1".into());
        build_plan(PlanInput {
            action,
            target,
            created_at: 10,
            valid_for_secs: 60,
            to_version: Some("1.1-1".into()),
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

    #[test]
    fn install_and_remove_commands_target_exact_package() {
        assert_eq!(
            lifecycle_transaction_args(&plan(OperationAction::Install, "pkg")).unwrap(),
            [
                "--sync",
                "--noconfirm",
                "--needed",
                "--noprogressbar",
                "--color",
                "never",
                "pkg"
            ]
        );
        assert_eq!(
            lifecycle_transaction_args(&plan(OperationAction::Remove, "pkg")).unwrap(),
            [
                "--remove",
                "--noconfirm",
                "--noprogressbar",
                "--color",
                "never",
                "pkg"
            ]
        );
    }

    #[test]
    fn update_command_is_always_full_sysupgrade() {
        assert_eq!(
            lifecycle_transaction_args(&plan(OperationAction::Update, "pkg")).unwrap(),
            [
                "--sync",
                "--refresh",
                "--sysupgrade",
                "--noconfirm",
                "--noprogressbar",
                "--color",
                "never"
            ]
        );
    }

    #[test]
    fn sync_database_repair_plan_is_limited_and_fingerprinted() {
        let directory = tempfile::tempdir().unwrap();
        let plan = build_sync_database_repair_plan_in(directory.path(), 100).unwrap();
        assert_eq!(plan.action, OperationAction::Repair);
        assert_eq!(plan.target.native_id, PACMAN_SYNC_DB_TARGET);
        assert_eq!(plan.target.locator, PACMAN_SYNC_DB_TARGET);
        assert!(plan.target.revision.is_some());
        assert!(plan
            .effects
            .iter()
            .any(|effect| effect.kind == "pacman_sync_database_refresh" && !effect.reversible));
        assert!(plan
            .effects
            .iter()
            .any(|effect| effect.kind == "rollback_not_guaranteed"));
        assert_eq!(
            lifecycle_transaction_args(&plan).unwrap(),
            [
                "--sync",
                "--refresh",
                "--noconfirm",
                "--noprogressbar",
                "--color",
                "never"
            ]
        );
    }

    #[test]
    fn sync_database_repair_plan_rejects_current_database() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("core.db"), b"db").unwrap();
        let error = build_sync_database_repair_plan_in(directory.path(), 100).unwrap_err();
        assert!(error.contains("já está dentro da validade"), "{error}");
    }

    #[test]
    fn package_names_reject_shell_or_path_syntax() {
        for name in ["", "../x", "pkg;rm", "pkg name", "-bad", "pkg/*/x"] {
            assert!(!valid_package_name(name), "{name}");
        }
        assert!(valid_package_name("linux-api-headers"));
        assert!(valid_package_name("python3.13+test_x"));
    }
}
