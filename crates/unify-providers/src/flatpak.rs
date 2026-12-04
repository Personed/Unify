use crate::process::{run_inventory_query, run_native_transaction, QueryOutput, TransactionOutput};

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

pub const FLATPAK_SYSTEM_RESOURCE_KEY: &str = "flatpak/system";

pub fn flatpak_user_resource_key(uid: u32) -> String {
    format!("flatpak/user/{uid}")
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct FlatpakReference {
    pub kind: String,
    pub id: String,
    pub arch: String,
    pub branch: String,
}

impl FlatpakReference {
    pub fn parse(reference: &str) -> Result<Self, String> {
        let parts: Vec<_> = reference.split('/').collect();
        let [kind, id, arch, branch] = parts.as_slice() else {
            return Err("ref Flatpak deve ter formato kind/id/arquitetura/branch".into());
        };
        let valid_component = |value: &str, allow_dot: bool| {
            !value.is_empty()
                && value.len() <= 255
                && value != "."
                && value != ".."
                && !value.starts_with('.')
                && !value.ends_with('.')
                && !value.contains("..")
                && value.chars().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || (allow_dot && c == '.')
                })
        };
        if !matches!(*kind, "app" | "runtime") {
            return Err("kind Flatpak deve ser app ou runtime".into());
        }
        if !valid_component(id, true)
            || !valid_component(arch, false)
            || !valid_component(branch, false)
        {
            return Err("componente de ref Flatpak inseguro ou inválido".into());
        }
        if kind == &"app" && !id.contains('.') {
            return Err("ID de aplicativo Flatpak deve ser um ID reverso de DNS".into());
        }
        Ok(Self {
            kind: (*kind).into(),
            id: (*id).into(),
            arch: (*arch).into(),
            branch: (*branch).into(),
        })
    }

    pub fn app(reference: &str) -> Result<Self, String> {
        let parsed = Self::parse(reference)?;
        if parsed.kind != "app" {
            return Err("operações desta fatia endereçam somente refs app/".into());
        }
        Ok(parsed)
    }

    pub fn full(&self) -> String {
        format!("{}/{}/{}/{}", self.kind, self.id, self.arch, self.branch)
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct FlatpakRemoteInfo {
    pub reference: FlatpakReference,
    pub commit: String,
    pub runtime: Option<String>,
    pub permissions: Vec<String>,
}

pub fn parse_remote_info(input: &str) -> Result<FlatpakRemoteInfo, String> {
    let mut id = None;
    let mut reference = None;
    let mut arch = None;
    let mut branch = None;
    let mut commit = None;
    let mut runtime = None;
    let mut section = String::new();
    let mut permissions = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_string();
            continue;
        }
        if section == "[Context]"
            || section == "[Session Bus Policy]"
            || section == "[System Bus Policy]"
        {
            if !trimmed.is_empty() {
                permissions.push(format!("{section} {trimmed}"));
            }
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "ID" => id = Some(value.to_string()),
            "Ref" => reference = Some(value.to_string()),
            "Arch" => arch = Some(value.to_string()),
            "Branch" => branch = Some(value.to_string()),
            "Commit" => commit = Some(value.to_string()),
            "Runtime" if value != "-" => {
                runtime = Some(value.to_string());
            }
            _ => {}
        }
    }
    let reference = FlatpakReference::app(
        reference
            .as_deref()
            .ok_or_else(|| "Ref ausente em flatpak remote-info".to_string())?,
    )?;
    if id.as_deref() != Some(reference.id.as_str())
        || arch.as_deref() != Some(reference.arch.as_str())
        || branch.as_deref() != Some(reference.branch.as_str())
    {
        return Err("campos de flatpak remote-info divergem da ref".into());
    }
    let commit = commit.ok_or_else(|| "Commit ausente em flatpak remote-info".to_string())?;
    if commit.len() != 64 || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("commit Flatpak inválido".into());
    }
    permissions.sort();
    permissions.dedup();
    Ok(FlatpakRemoteInfo {
        reference,
        commit,
        runtime,
        permissions,
    })
}

pub fn parse_permissions_metadata(input: &str) -> Vec<String> {
    let mut section = String::new();
    let mut permissions = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_string();
        } else if !trimmed.is_empty()
            && matches!(
                section.as_str(),
                "[Context]" | "[Session Bus Policy]" | "[System Bus Policy]"
            )
        {
            permissions.push(format!("{section} {trimmed}"));
        }
    }
    permissions.sort();
    permissions.dedup();
    permissions
}

#[derive(Debug, Clone)]
pub struct FlatpakLifecycleConfig {
    pub executable: PathBuf,
    pub runuser: PathBuf,
    pub transaction_log_dir: PathBuf,
}

impl Default for FlatpakLifecycleConfig {
    fn default() -> Self {
        Self {
            executable: "/usr/bin/flatpak".into(),
            runuser: "/usr/sbin/runuser".into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct FlatpakUserAccount {
    pub uid: u32,
    pub name: String,
    pub home: PathBuf,
}

pub fn lookup_user_account(uid: u32, passwd: &str) -> Result<FlatpakUserAccount, String> {
    for line in passwd.lines() {
        let fields: Vec<_> = line.split(':').collect();
        if fields.len() >= 6 && fields[2].parse::<u32>().ok() == Some(uid) {
            let name = fields[0].to_string();
            let home = PathBuf::from(fields[5]);
            if name.is_empty()
                || name.len() > 64
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                || !home.is_absolute()
            {
                return Err("conta do usuário proprietário é inválida".into());
            }
            return Ok(FlatpakUserAccount { uid, name, home });
        }
    }
    Err(format!("uid {uid} não existe no sistema"))
}

pub fn lookup_host_user_account(uid: u32) -> Result<FlatpakUserAccount, String> {
    let passwd =
        fs::read_to_string("/etc/passwd").map_err(|e| format!("falha lendo /etc/passwd: {e}"))?;
    lookup_user_account(uid, &passwd)
}

fn executable_string<'a>(path: &'a Path, what: &str) -> Result<&'a str, String> {
    path.to_str()
        .filter(|value| Path::new(value).is_absolute())
        .ok_or_else(|| format!("{what} deve ser caminho absoluto UTF-8"))
}

fn command_for_scope(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    flatpak_args: &[String],
) -> Result<(String, Vec<String>), String> {
    let flatpak = executable_string(&config.executable, "executável Flatpak")?.to_string();
    match scope {
        Scope::System => {
            if owner_uid.is_some() {
                return Err("alvo flatpak/system não pode ter UID proprietário".into());
            }
            let mut args = vec!["--system".to_string()];
            args.extend(flatpak_args.iter().cloned());
            Ok((flatpak, args))
        }
        Scope::User => {
            let uid = owner_uid.ok_or_else(|| {
                "alvo flatpak/user exige owner_uid explícito do chamador".to_string()
            })?;
            if uid == 0 {
                return Err("flatpak/user de root é ambíguo e não é suportado".into());
            }
            let account = lookup_host_user_account(uid)?;
            if !account.home.is_dir() {
                return Err(format!(
                    "home do uid {uid} não existe: {}",
                    account.home.display()
                ));
            }
            let runuser = executable_string(&config.runuser, "runuser")?.to_string();
            let mut args = vec![
                "-u".into(),
                account.name,
                "--".into(),
                flatpak,
                "--user".into(),
            ];
            args.extend(flatpak_args.iter().cloned());
            Ok((runuser, args))
        }
    }
}

fn run_flatpak_read(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    args: &[String],
) -> Result<QueryOutput, String> {
    let (executable, command_args) = command_for_scope(config, scope, owner_uid, args)?;
    let refs: Vec<&str> = command_args.iter().map(String::as_str).collect();
    run_inventory_query(&executable, &refs)
        .map_err(|error| format!("consulta Flatpak falhou: {error}"))
}

fn complete_output_before_cli_assertion(output: &QueryOutput) -> bool {
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr.contains("flatpak-main.c")
        && stderr.contains("assertion failed")
        && stderr.contains("!success || error == NULL")
}

fn run_flatpak_direct(
    executable: &str,
    scope: Scope,
    args: &[String],
) -> Result<QueryOutput, String> {
    if !Path::new(executable).is_absolute() {
        return Err("executável Flatpak deve ser caminho absoluto".into());
    }
    let scope_arg = match scope {
        Scope::User => "--user",
        Scope::System => "--system",
    };
    let mut command_args = vec![scope_arg];
    command_args.extend(args.iter().map(String::as_str));
    run_inventory_query(executable, &command_args)
        .map_err(|error| format!("consulta Flatpak falhou: {error}"))
}

pub fn query_remote_info_direct(
    executable: &str,
    scope: Scope,
    remote: &str,
    reference: &str,
) -> Result<FlatpakRemoteInfo, String> {
    validate_remote_name(remote)?;
    let parsed = FlatpakReference::app(reference)?;
    let args = vec!["remote-info".into(), remote.to_string(), parsed.full()];
    let output = run_flatpak_direct(executable, scope, &args)?;
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak remote-info não UTF-8".to_string())?;
    let mut parsed_info = parse_remote_info(stdout)?;
    if parsed_info.reference.full() != parsed.full() {
        return Err("flatpak remote-info retornou ref diferente do alvo".into());
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Flatpak 1.12/1.18 pode abortar em remote-info de remote local após já emitir
        // todos os campos estruturados; somente essa assinatura exata é tolerada.
        if !complete_output_before_cli_assertion(&output) {
            return Err(format!(
                "flatpak remote-info saiu com {}: {}",
                output.status,
                stderr.trim()
            ));
        }
    }
    let metadata_output = run_flatpak_direct(
        executable,
        scope,
        &[
            "remote-info".into(),
            "--show-metadata".into(),
            remote.to_string(),
            parsed.full(),
        ],
    )?;
    if metadata_output.status.success() {
        let metadata = std::str::from_utf8(&metadata_output.stdout)
            .map_err(|_| "saída flatpak remote-info --show-metadata não UTF-8".to_string())?;
        parsed_info.permissions = parse_permissions_metadata(metadata);
    }
    Ok(parsed_info)
}

pub fn query_installed_info_direct(
    executable: &str,
    scope: Scope,
    reference: &str,
) -> Result<Option<FlatpakRemoteInfo>, String> {
    let parsed = FlatpakReference::app(reference)?;
    let output = run_flatpak_direct(executable, scope, &["info".into(), parsed.full()])?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr.contains("not installed")
            || stderr.contains("no such ref")
            || stderr.contains("no installed refs")
        {
            return Ok(None);
        }
        if !complete_output_before_cli_assertion(&output) {
            return Err(format!(
                "flatpak info saiu com {}: {}",
                output.status,
                stderr.trim()
            ));
        }
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak info não UTF-8".to_string())?;
    let mut parsed = parse_remote_info(stdout)?;
    let permissions_output = run_flatpak_direct(
        executable,
        scope,
        &[
            "info".into(),
            "--show-metadata".into(),
            parsed.reference.full(),
        ],
    )?;
    if permissions_output.status.success() {
        let permissions_text = std::str::from_utf8(&permissions_output.stdout)
            .map_err(|_| "saída flatpak info --show-metadata não UTF-8".to_string())?;
        parsed.permissions = parse_permissions_metadata(permissions_text);
    }
    Ok(Some(parsed))
}

pub fn query_remote_refs_direct(
    executable: &str,
    scope: Scope,
    remote: &str,
) -> Result<Vec<String>, String> {
    validate_remote_name(remote)?;
    let output = run_flatpak_direct(
        executable,
        scope,
        &[
            "remote-ls".into(),
            remote.to_string(),
            "--app".into(),
            "--columns=ref".into(),
        ],
    )?;
    if !output.status.success() {
        return Err(format!(
            "flatpak remote-ls saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak remote-ls não UTF-8".to_string())?;
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| FlatpakReference::app(line.trim()).map(|reference| reference.full()))
        .collect()
}

pub fn query_remote_info(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    remote: &str,
    reference: &str,
) -> Result<FlatpakRemoteInfo, String> {
    validate_remote_name(remote)?;
    let parsed = FlatpakReference::app(reference)?;
    let args = vec!["remote-info".into(), remote.to_string(), parsed.full()];
    let output = run_flatpak_read(config, scope, owner_uid, &args)?;
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak remote-info não UTF-8".to_string())?;
    let mut parsed_info = parse_remote_info(stdout)?;
    if parsed_info.reference.full() != parsed.full() {
        return Err("flatpak remote-info retornou ref diferente do alvo".into());
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Flatpak 1.12/1.18 pode abortar em remote-info de remote local após já emitir
        // todos os campos estruturados; somente essa assinatura exata é tolerada.
        if !complete_output_before_cli_assertion(&output) {
            return Err(format!(
                "flatpak remote-info saiu com {}: {}",
                output.status,
                stderr.trim()
            ));
        }
    }
    let metadata_output = run_flatpak_read(
        config,
        scope,
        owner_uid,
        &[
            "remote-info".into(),
            "--show-metadata".into(),
            remote.to_string(),
            parsed.full(),
        ],
    )?;
    if metadata_output.status.success() {
        let metadata = std::str::from_utf8(&metadata_output.stdout)
            .map_err(|_| "saída flatpak remote-info --show-metadata não UTF-8".to_string())?;
        parsed_info.permissions = parse_permissions_metadata(metadata);
    }
    Ok(parsed_info)
}

pub fn query_installed_info(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    reference: &str,
) -> Result<Option<FlatpakRemoteInfo>, String> {
    let parsed = FlatpakReference::app(reference)?;
    let args = vec!["info".into(), parsed.full()];
    let output = run_flatpak_read(config, scope, owner_uid, &args)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr.contains("not installed")
            || stderr.contains("no such ref")
            || stderr.contains("no installed refs")
        {
            return Ok(None);
        }
        if !complete_output_before_cli_assertion(&output) {
            return Err(format!(
                "flatpak info saiu com {}: {}",
                output.status,
                stderr.trim()
            ));
        }
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak info não UTF-8".to_string())?;
    let mut parsed = parse_remote_info(stdout)?;
    let permission_args = vec![
        "info".into(),
        "--show-metadata".into(),
        parsed.reference.full(),
    ];
    let permissions_output = run_flatpak_read(config, scope, owner_uid, &permission_args)?;
    if permissions_output.status.success() {
        let permissions_text = std::str::from_utf8(&permissions_output.stdout)
            .map_err(|_| "saída flatpak info --show-metadata não UTF-8".to_string())?;
        parsed.permissions = parse_permissions_metadata(permissions_text);
    }
    Ok(Some(parsed))
}

pub fn query_remote_refs(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    remote: &str,
) -> Result<Vec<String>, String> {
    validate_remote_name(remote)?;
    let args = vec![
        "remote-ls".into(),
        remote.to_string(),
        "--app".into(),
        "--columns=ref".into(),
    ];
    let output = run_flatpak_read(config, scope, owner_uid, &args)?;
    if !output.status.success() {
        return Err(format!(
            "flatpak remote-ls saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída flatpak remote-ls não UTF-8".to_string())?;
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| FlatpakReference::app(line.trim()).map(|reference| reference.full()))
        .collect()
}

pub fn search_remote_refs(
    config: &FlatpakLifecycleConfig,
    scope: Scope,
    owner_uid: Option<u32>,
    remote: &str,
    term: &str,
) -> Result<Vec<String>, String> {
    if term.is_empty() || term.len() > 128 || term.chars().any(char::is_control) {
        return Err("termo de busca inválido".into());
    }
    let needle = term.to_ascii_lowercase();
    Ok(query_remote_refs(config, scope, owner_uid, remote)?
        .into_iter()
        .filter(|reference| reference.to_ascii_lowercase().contains(&needle))
        .collect())
}

pub fn validate_remote_name(remote: &str) -> Result<(), String> {
    if remote.is_empty()
        || remote.len() > 128
        || !remote
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        || remote.starts_with('-')
    {
        return Err("nome de remote Flatpak inseguro ou inválido".into());
    }
    Ok(())
}

fn permission_effect(permissions: &[String], update: bool) -> Option<PlannedEffect> {
    if permissions.is_empty() {
        return None;
    }
    Some(PlannedEffect {
        kind: if update {
            "flatpak_permission_change".into()
        } else {
            "flatpak_permissions".into()
        },
        description: permissions.join("; "),
        reversible: false,
    })
}

pub fn permission_delta(before: &[String], after: &[String]) -> Vec<String> {
    let removed = before
        .iter()
        .filter(|item| !after.contains(item))
        .map(|item| format!("- {item}"));
    let added = after
        .iter()
        .filter(|item| !before.contains(item))
        .map(|item| format!("+ {item}"));
    removed.chain(added).collect()
}

pub fn build_flatpak_plan(
    action: OperationAction,
    mut target: Installation,
    remote_info: &FlatpakRemoteInfo,
    installed: Option<&FlatpakRemoteInfo>,
    now: u64,
) -> Result<OperationPlan, String> {
    if target.source.provider != ProviderId::Flatpak
        || !matches!(target.source.scope, Scope::User | Scope::System)
    {
        return Err("alvo deve ser Flatpak usuário ou sistema".into());
    }
    let parsed = FlatpakReference::app(&target.locator)?;
    if target.native_id != parsed.id {
        return Err("native_id deve ser o ID exato da ref Flatpak".into());
    }
    target.architecture = Some(parsed.arch.clone());
    if target.origin.as_deref().is_none() {
        return Err("remote Flatpak/origin é obrigatório".into());
    }
    validate_remote_name(target.origin.as_deref().unwrap_or_default())?;
    let mut effects = vec![PlannedEffect {
        kind: format!(
            "flatpak_{}",
            match action {
                OperationAction::Install => "install",
                OperationAction::Update => "update",
                OperationAction::Remove => "remove",
                OperationAction::Repair => "repair",
            }
        ),
        description: format!(
            "{:?} {} no escopo {}",
            action,
            parsed.full(),
            target.source.scope.as_str()
        ),
        reversible: false,
    }];
    if let Some(runtime) = &remote_info.runtime {
        if action != OperationAction::Remove {
            effects.push(PlannedEffect {
                kind: "flatpak_runtime_dependency".into(),
                description: format!("Flatpak resolve/instala runtime exigido: {runtime}"),
                reversible: false,
            });
        }
    }
    match action {
        OperationAction::Install => {
            if installed.is_some() {
                return Err("ref já está instalada nesse escopo".into());
            }
            if let Some(effect) = permission_effect(&remote_info.permissions, false) {
                effects.push(effect);
            }
        }
        OperationAction::Update => {
            let installed =
                installed.ok_or_else(|| "ref não está instalada nesse escopo".to_string())?;
            target.revision = Some(installed.commit.clone());
            if installed.commit == remote_info.commit {
                return Err("não há atualização disponível para a ref".into());
            }
            let delta = permission_delta(&installed.permissions, &remote_info.permissions);
            if let Some(effect) = permission_effect(&delta, true) {
                effects.push(effect);
            }
        }
        OperationAction::Remove => {
            target.revision = installed.map(|installed| installed.commit.clone());
            if installed.is_none() {
                return Err("ref não está instalada nesse escopo".into());
            }
            effects.push(PlannedEffect {
                kind: "flatpak_user_data_preserved".into(),
                description: "a remoção não usa --delete-data; dados em ~/.var/app permanecem preservados por padrão".into(),
                reversible: false,
            });
        }
        OperationAction::Repair => {
            return Err("reparo Flatpak permanece indisponível nesta revisão; use diagnóstico somente leitura".into());
        }
    }
    build_plan(PlanInput {
        action,
        target,
        created_at: now,
        valid_for_secs: 900,
        to_version: if action == OperationAction::Remove {
            None
        } else {
            Some(remote_info.commit.clone())
        },
        effects,
        preconditions: vec![PlanPrecondition {
            kind: "flatpak_remote_exists".into(),
            description: "remote e instalação Flatpak são consultados novamente antes do despacho"
                .into(),
        }],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano inválido: {error:?}"))
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &FlatpakLifecycleConfig,
) -> Result<(), String> {
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Flatpak {
        return Err("executor suporta somente provider Flatpak".into());
    }
    let scope = plan.target.source.scope;
    let owner_uid = plan.target.owner_uid;
    let reference = FlatpakReference::app(&plan.target.locator)?;
    if plan.target.native_id != reference.id {
        return Err("native_id diverge do ID da ref".into());
    }
    let remote = plan
        .target
        .origin
        .as_deref()
        .ok_or_else(|| "remote/origin ausente".to_string())?;
    validate_remote_name(remote)?;
    match scope {
        Scope::System if owner_uid.is_some() => {
            return Err("flatpak/system não pode carregar owner_uid".into())
        }
        Scope::User if owner_uid.is_none() => return Err("flatpak/user exige owner_uid".into()),
        Scope::User | Scope::System => {}
    }
    let remote_info = if plan.action == OperationAction::Remove {
        None
    } else {
        Some(query_remote_info(
            config,
            scope,
            owner_uid,
            remote,
            &reference.full(),
        )?)
    };
    if let (Some(expected), Some(remote_info)) = (&plan.to_version, &remote_info) {
        if expected != &remote_info.commit {
            return Err(format!(
                "plano obsoleto: remote oferece commit {}, plano esperava {expected}",
                remote_info.commit
            ));
        }
    }
    let installed = query_installed_info(config, scope, owner_uid, &reference.full())?;
    match plan.action {
        OperationAction::Install => {
            if installed.is_some() {
                return Err("plano obsoleto: ref já está instalada nesse escopo".into());
            }
        }
        OperationAction::Update => {
            let installed =
                installed.ok_or_else(|| "plano obsoleto: ref não está instalada".to_string())?;
            let planned = plan
                .from_version
                .as_deref()
                .ok_or_else(|| "atualização exige commit instalado conhecido".to_string())?;
            if installed.commit != planned {
                return Err(format!(
                    "plano obsoleto: instalado é {}, plano esperava {planned}",
                    installed.commit
                ));
            }
            if Some(&installed.commit) == remote_info.as_ref().map(|info| &info.commit) {
                return Err("plano obsoleto: ref já está no commit oferecido".into());
            }
        }
        OperationAction::Remove => {
            let installed =
                installed.ok_or_else(|| "plano obsoleto: ref não está instalada".to_string())?;
            let planned = plan
                .from_version
                .as_deref()
                .ok_or_else(|| "remoção exige commit instalado conhecido".to_string())?;
            if installed.commit != planned {
                return Err(format!(
                    "plano obsoleto: instalado é {}, plano esperava {planned}",
                    installed.commit
                ));
            }
        }
        OperationAction::Repair => {
            return Err("reparo Flatpak permanece indisponível nesta revisão".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct FlatpakRepairDryRun {
    pub clean: bool,
    pub findings: Vec<String>,
}

pub fn repair_dry_run_direct(
    executable: &str,
    scope: Scope,
) -> Result<FlatpakRepairDryRun, String> {
    let output = run_flatpak_direct(executable, scope, &["repair".into(), "--dry-run".into()])?;
    if !output.status.success() {
        return Err(format!(
            "flatpak repair --dry-run saiu com status {}",
            output.status
        ));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let findings: Vec<String> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(12)
        .map(|line| line.chars().take(240).collect())
        .collect();
    Ok(FlatpakRepairDryRun {
        clean: findings.is_empty(),
        findings,
    })
}

pub fn remotes_direct(executable: &str, scope: Scope) -> Result<Vec<String>, String> {
    let output = run_flatpak_direct(executable, scope, &["remotes".into()])?;
    if !output.status.success() {
        return Err(format!("flatpak remotes saiu com status {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn lifecycle_transaction_args(plan: &OperationPlan) -> Result<Vec<String>, String> {
    let reference = FlatpakReference::app(&plan.target.locator)?;
    let remote = plan
        .target
        .origin
        .as_deref()
        .ok_or_else(|| "remote/origin ausente".to_string())?;
    validate_remote_name(remote)?;
    match plan.action {
        OperationAction::Install => Ok(vec![
            "install".into(),
            "--noninteractive".into(),
            "--assumeyes".into(),
            remote.into(),
            reference.full(),
        ]),
        OperationAction::Update => Ok(vec![
            "update".into(),
            "--noninteractive".into(),
            "--assumeyes".into(),
            reference.full(),
        ]),
        OperationAction::Remove => Ok(vec![
            "uninstall".into(),
            "--noninteractive".into(),
            "--assumeyes".into(),
            reference.full(),
        ]),
        OperationAction::Repair => {
            Err("reparo Flatpak permanece indisponível nesta revisão".into())
        }
    }
}

pub fn execute_lifecycle_transaction(
    plan: &OperationPlan,
    operation_id: &str,
    config: &FlatpakLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    let args = lifecycle_transaction_args(plan)?;
    let (executable, command_args) = command_for_scope(
        config,
        plan.target.source.scope,
        plan.target.owner_uid,
        &args,
    )?;
    fs::create_dir_all(&config.transaction_log_dir)
        .map_err(|error| format!("falha criando diretório de logs: {error}"))?;
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.flatpak.log"));
    let refs: Vec<&str> = command_args.iter().map(String::as_str).collect();
    run_native_transaction(&executable, &refs, &log_path, on_provider_started)
        .map_err(|error| format!("{error:#}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum FlatpakStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &FlatpakLifecycleConfig,
) -> FlatpakStateVerification {
    let reference = &plan.target.locator;
    let installed = match query_installed_info(
        config,
        plan.target.source.scope,
        plan.target.owner_uid,
        reference,
    ) {
        Ok(value) => value,
        Err(error) => return FlatpakStateVerification::Inconclusive(error),
    };
    match plan.action {
        OperationAction::Install | OperationAction::Update => {
            let Some(installed) = installed else {
                return FlatpakStateVerification::Unchanged;
            };
            if Some(&installed.commit) == plan.to_version.as_ref() {
                FlatpakStateVerification::DesiredState
            } else if Some(&installed.commit) == plan.from_version.as_ref() {
                FlatpakStateVerification::Unchanged
            } else {
                FlatpakStateVerification::UnexpectedState(format!(
                    "commit instalado {}, esperado {:?}",
                    installed.commit, plan.to_version
                ))
            }
        }
        OperationAction::Remove => {
            if installed.is_none() {
                FlatpakStateVerification::DesiredState
            } else {
                FlatpakStateVerification::Unchanged
            }
        }
        OperationAction::Repair => FlatpakStateVerification::UnexpectedState(
            "reparo Flatpak não é uma operação executável nesta revisão".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REMOTE_INFO: &str = "        ID: org.example.App\n       Ref: app/org.example.App/x86_64/stable\n      Arch: x86_64\n    Branch: stable\n   Runtime: org.example.Runtime/x86_64/stable\n    Commit: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n\n[Context]\nshared=network;ipc;\nsockets=wayland;\n";

    fn target(scope: Scope) -> Installation {
        let mut target = Installation::new(
            ProviderId::Flatpak,
            scope,
            "org.example.App",
            "app/org.example.App/x86_64/stable",
        );
        target.origin = Some("flathub".into());
        target.owner_uid = (scope == Scope::User).then_some(1000);
        target
    }

    fn info() -> FlatpakRemoteInfo {
        parse_remote_info(REMOTE_INFO).unwrap()
    }

    #[test]
    fn parses_exact_app_reference_and_rejects_ambiguity() {
        let parsed = FlatpakReference::app("app/org.example.App/x86_64/stable").unwrap();
        assert_eq!(parsed.id, "org.example.App");
        assert!(FlatpakReference::app("org.example.App").is_err());
        assert!(FlatpakReference::app("runtime/org.example.App/x86_64/stable").is_err());
        assert!(FlatpakReference::app("app/../x/stable").is_err());
    }

    #[test]
    fn parses_remote_info_permissions() {
        let parsed = info();
        assert_eq!(parsed.reference.id, "org.example.App");
        assert!(parsed
            .permissions
            .iter()
            .any(|item| item.contains("shared=network")));
    }

    #[test]
    fn install_plan_preserves_remote_ref_scope_and_permissions() {
        let target = target(Scope::User);
        let plan = build_flatpak_plan(OperationAction::Install, target, &info(), None, 10).unwrap();
        assert_eq!(plan.target.origin.as_deref(), Some("flathub"));
        assert_eq!(plan.target.owner_uid, Some(1000));
        assert_eq!(
            plan.to_version.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(plan
            .effects
            .iter()
            .any(|effect| effect.kind == "flatpak_permissions"));
    }

    #[test]
    fn permission_delta_reports_additions_and_removals() {
        let before = vec![
            "[Context] shared=network;".to_string(),
            "[Context] sockets=x11;".to_string(),
        ];
        let after = vec![
            "[Context] shared=network;".to_string(),
            "[Context] filesystems=home;".to_string(),
        ];
        assert_eq!(
            permission_delta(&before, &after),
            vec![
                "- [Context] sockets=x11;".to_string(),
                "+ [Context] filesystems=home;".to_string()
            ]
        );
    }

    #[test]
    fn remove_plan_preserves_user_data_by_default() {
        let plan = build_flatpak_plan(
            OperationAction::Remove,
            target(Scope::System),
            &info(),
            Some(&info()),
            10,
        )
        .unwrap();
        assert!(plan
            .effects
            .iter()
            .any(|effect| effect.kind == "flatpak_user_data_preserved"));
        assert_eq!(lifecycle_transaction_args(&plan).unwrap()[0], "uninstall");
    }

    #[test]
    fn passwd_lookup_validates_user() {
        let account =
            lookup_user_account(1000, "ubuntu:x:1000:1000::/home/ubuntu:/bin/bash\n").unwrap();
        assert_eq!(account.name, "ubuntu");
        assert!(lookup_user_account(1000, "root:x:0:0::/root:/bin/bash\n").is_err());
    }
}
