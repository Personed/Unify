use crate::process::run_inventory_query;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::SystemTime};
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
