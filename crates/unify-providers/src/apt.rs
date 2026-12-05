use crate::process::{
    run_inventory_query, run_native_transaction_with_environment, TransactionOutput,
};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

pub const APT_SYSTEM_RESOURCE_KEY: &str = "apt/system";
pub const APT_GET: &str = "/usr/bin/apt-get";
pub const APT_CACHE: &str = "/usr/bin/apt-cache";
pub const DPKG: &str = "/usr/bin/dpkg";
pub const DPKG_QUERY: &str = "/usr/bin/dpkg-query";
pub const APT_LOCK_FRONTEND: &str = "/var/lib/dpkg/lock-frontend";
pub const APT_LOCK_DPKG: &str = "/var/lib/dpkg/lock";
pub const APT_LOCK_LISTS: &str = "/var/lib/apt/lists/lock";
pub const APT_LOCK_ARCHIVES: &str = "/var/cache/apt/archives/lock";

/// Detecta se um lock fcntl nativo de APT/dpkg está atualmente retido.
/// Os arquivos existem permanentemente; isto apenas sonda e libera imediatamente
/// o próprio lock fcntl, nunca remove nem altera os arquivos de lock.
pub fn apt_locks_busy(paths: &[&Path]) -> Option<PathBuf> {
    use rustix::fs::{fcntl_lock, FlockOperation};
    use rustix::io::Errno;
    for path in paths {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        match fcntl_lock(&file, FlockOperation::NonBlockingLockShared) {
            Ok(()) => {
                let _ = fcntl_lock(&file, FlockOperation::Unlock);
            }
            Err(error)
                if error == Errno::AGAIN
                    || error == Errno::WOULDBLOCK
                    || error == Errno::ACCESS =>
            {
                return Some((*path).to_path_buf());
            }
            Err(_) => {}
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct AptLifecycleConfig {
    pub apt_get: PathBuf,
    pub apt_cache: PathBuf,
    pub dpkg: PathBuf,
    pub dpkg_query: PathBuf,
    pub transaction_log_dir: PathBuf,
    pub supported_host: bool,
}

impl Default for AptLifecycleConfig {
    fn default() -> Self {
        Self {
            apt_get: APT_GET.into(),
            apt_cache: APT_CACHE.into(),
            dpkg: DPKG.into(),
            dpkg_query: DPKG_QUERY.into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
            supported_host: host_supports_apt_lifecycle(),
        }
    }
}

pub fn host_supports_apt_lifecycle() -> bool {
    crate::Distribution::detect()
        .ok()
        .and_then(crate::Distribution::provider)
        == Some(ProviderId::Apt)
        && crate::detect_native_write_compatibility()
            == crate::NativeWriteCompatibility::Traditional
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AptPackageSpec {
    pub name: String,
    pub architecture: Option<String>,
    pub selector: String,
}

pub fn valid_package_name(name: &str) -> bool {
    name.len() >= 2
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '.' | '-'))
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
}

fn valid_architecture(architecture: &str) -> bool {
    !architecture.is_empty()
        && architecture.len() <= 64
        && architecture
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn parse_package_spec(input: &str) -> Result<AptPackageSpec, String> {
    let (name, architecture) = match input.split_once(':') {
        Some((name, architecture)) => (name, Some(architecture.to_string())),
        None => (input, None),
    };
    if !valid_package_name(name) {
        return Err("nome de pacote APT inválido ou inseguro".into());
    }
    if let Some(architecture) = &architecture {
        if !valid_architecture(architecture) {
            return Err("arquitetura APT inválida ou insegura".into());
        }
    }
    Ok(AptPackageSpec {
        name: name.into(),
        selector: input.into(),
        architecture,
    })
}

fn executable_string<'a>(path: &'a Path, what: &str) -> Result<&'a str, String> {
    path.to_str()
        .filter(|value| Path::new(value).is_absolute())
        .ok_or_else(|| format!("{what} deve ser caminho absoluto UTF-8"))
}

fn run_query(executable: &str, args: &[&str], what: &str) -> Result<Vec<u8>, String> {
    let output = run_inventory_query(executable, args)
        .map_err(|error| format!("consulta {what} falhou: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{what} saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

#[derive(Debug, Clone, Eq, PartialEq, serde::Serialize)]
pub struct AptSearchResult {
    pub name: String,
    pub summary: String,
}

pub fn query_apt_search_with_executable(
    executable: &str,
    term: &str,
    limit: usize,
) -> Result<Vec<AptSearchResult>, String> {
    if term.trim().is_empty() || term.len() > 128 || term.chars().any(char::is_control) {
        return Err("termo de busca APT inválido".into());
    }
    let stdout = query_output_text(executable, &["search", term], "apt-cache search")?;
    let mut results = Vec::new();
    for line in stdout.lines() {
        if results.len() >= limit {
            break;
        }
        let Some((name, summary)) = line.split_once(" - ") else {
            continue;
        };
        if valid_package_name(name) {
            results.push(AptSearchResult {
                name: name.into(),
                summary: summary.chars().take(240).collect(),
            });
        }
    }
    Ok(results)
}

pub fn query_apt_search(term: &str) -> Result<Vec<AptSearchResult>, String> {
    query_apt_search_with_executable(APT_CACHE, term, 50)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AptCandidate {
    pub name: String,
    pub installed_version: Option<String>,
    pub candidate_version: Option<String>,
    pub architecture: String,
}

fn parse_policy(
    stdout: &str,
    spec: &AptPackageSpec,
) -> Result<(Option<String>, Option<String>), String> {
    let mut installed = None;
    let mut candidate = None;
    for line in stdout.lines() {
        if let Some(value) = line.trim().strip_prefix("Installed:") {
            let value = value.trim();
            installed = (value != "(none)").then(|| value.to_string());
        } else if let Some(value) = line.trim().strip_prefix("Candidate:") {
            let value = value.trim();
            candidate = (value != "(none)").then(|| value.to_string());
        }
    }
    if !stdout
        .lines()
        .next()
        .is_some_and(|line| line.starts_with(&spec.name))
    {
        return Err("apt-cache policy retornou pacote diferente do alvo".into());
    }
    Ok((installed, candidate))
}

fn parse_show_architecture(stdout: &str, version: &str) -> Option<String> {
    let mut current_version = None;
    let mut current_architecture = None;
    let mut first_architecture = None;
    for line in stdout.lines().chain(std::iter::once("")) {
        if line.is_empty() {
            if current_version.as_deref() == Some(version) {
                if let Some(architecture) = current_architecture {
                    return Some(architecture);
                }
            }
            current_version = None;
            current_architecture = None;
            continue;
        }
        if let Some(value) = line.strip_prefix("Version:") {
            current_version = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("Architecture:") {
            let architecture = value.trim().to_string();
            if first_architecture.is_none() {
                first_architecture = Some(architecture.clone());
            }
            current_architecture = Some(architecture);
        }
    }
    first_architecture
}

fn query_output_text(executable: &str, args: &[&str], what: &str) -> Result<String, String> {
    let stdout = run_query(executable, args, what)?;
    String::from_utf8(stdout).map_err(|_| format!("saída {what} não UTF-8"))
}

pub fn query_apt_candidate_with_executables(
    apt_cache: &str,
    dpkg: &str,
    spec: &AptPackageSpec,
) -> Result<AptCandidate, String> {
    let policy = query_output_text(apt_cache, &["policy", &spec.selector], "apt-cache policy")?;
    let (installed_version, candidate_version) = parse_policy(&policy, spec)?;
    let native = query_output_text(dpkg, &["--print-architecture"], "dpkg --print-architecture")?
        .trim()
        .to_string();
    let mut architecture = native;
    if let Some(version) = &candidate_version {
        if let Ok(show) = query_output_text(apt_cache, &["show", &spec.selector], "apt-cache show")
        {
            architecture = parse_show_architecture(&show, version).unwrap_or(architecture);
        }
    }
    if let Some(requested) = &spec.architecture {
        if requested != &architecture {
            return Err(format!(
                "arquitetura solicitada {requested}, mas o candidato é {architecture}"
            ));
        }
    }
    Ok(AptCandidate {
        name: spec.name.clone(),
        installed_version,
        candidate_version,
        architecture,
    })
}

pub fn query_apt_candidate(spec: &AptPackageSpec) -> Result<AptCandidate, String> {
    query_apt_candidate_with_executables(APT_CACHE, DPKG, spec)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AptLocalPackage {
    pub name: String,
    pub architecture: String,
    pub version: String,
    pub status: String,
}

pub fn query_local_package_with_executable(
    executable: &str,
    spec: &AptPackageSpec,
) -> Result<Option<AptLocalPackage>, String> {
    let output = run_inventory_query(
        executable,
        &[
            "-W",
            "-f=${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n",
            &spec.selector,
        ],
    )
    .map_err(|error| format!("consulta dpkg-query falhou: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("no packages found") {
            return Ok(None);
        }
        return Err(format!(
            "dpkg-query saiu com {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "saída dpkg-query não UTF-8".to_string())?;
    let Some(line) = stdout.lines().next() else {
        return Ok(None);
    };
    let fields: Vec<_> = line.split('\t').collect();
    let [name, architecture, version, status] = fields.as_slice() else {
        return Err("registro dpkg-query inválido".into());
    };
    Ok(Some(AptLocalPackage {
        name: (*name).into(),
        architecture: (*architecture).into(),
        version: (*version).into(),
        status: (*status).into(),
    }))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AptSolutionStep {
    pub action: &'static str,
    pub package: String,
    pub version: Option<String>,
    pub architecture: Option<String>,
    pub from_version: Option<String>,
}

fn parenthesized_parts(text: &str) -> Option<(String, Option<String>)> {
    let start = text.find('(')?;
    let end = text.rfind(']')?;
    let inner = text.get(start + 1..end + 1)?;
    let version = inner
        .split_ascii_whitespace()
        .next()?
        .trim_start_matches('(')
        .to_string();
    let architecture = inner.rfind('[').and_then(|open| {
        inner
            .rfind(']')
            .and_then(|close| inner.get(open + 1..close))
            .map(str::to_string)
    });
    Some((version, architecture))
}

pub fn parse_simulation(input: &str) -> Result<(Vec<AptSolutionStep>, String), String> {
    let mut steps = Vec::new();
    let mut canonical = String::new();
    for line in input.lines() {
        if let Some(rest) = line.strip_prefix("Inst ") {
            canonical.push_str(line);
            canonical.push('\n');
            let mut parts = rest.split_ascii_whitespace();
            let package = parts.next().ok_or_else(|| "Inst sem pacote".to_string())?;
            let from_version = parts.next().and_then(|part| {
                part.strip_prefix('[')
                    .and_then(|v| v.strip_suffix(']'))
                    .map(str::to_string)
            });
            let (version, architecture) = parenthesized_parts(rest)
                .ok_or_else(|| format!("linha Inst sem versão/arquitetura: {line}"))?;
            steps.push(AptSolutionStep {
                action: if from_version.is_some() {
                    "upgrade"
                } else {
                    "install"
                },
                package: package.into(),
                version: Some(version),
                architecture,
                from_version,
            });
        } else if let Some(rest) = line.strip_prefix("Remv ") {
            canonical.push_str(line);
            canonical.push('\n');
            let mut parts = rest.split_ascii_whitespace();
            let package = parts.next().ok_or_else(|| "Remv sem pacote".to_string())?;
            let version = parts
                .next()
                .map(|part| part.trim_matches(['(', ')']).to_string());
            steps.push(AptSolutionStep {
                action: "remove",
                package: package.into(),
                version,
                architecture: None,
                from_version: None,
            });
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    use std::fmt::Write;
    let fingerprint = hasher
        .finalize()
        .iter()
        .fold(String::new(), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        });
    Ok((steps, fingerprint))
}

fn common_apt_args() -> Vec<&'static str> {
    vec![
        "--assume-yes",
        "-o",
        "Dpkg::Options::=--force-confdef",
        "-o",
        "Dpkg::Options::=--force-confold",
    ]
}

fn apt_selector(name: &str, architecture: &str) -> String {
    if architecture == "all" {
        name.to_string()
    } else {
        format!("{name}:{architecture}")
    }
}

fn selector_for_target(target: &Installation) -> String {
    apt_selector(
        &target.native_id,
        target.architecture.as_deref().unwrap_or_default(),
    )
}

fn transaction_args_for_parts(
    action: OperationAction,
    selector: &str,
    simulate: bool,
) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = common_apt_args().into_iter().map(str::to_string).collect();
    if simulate {
        args.push("--simulate".into());
    }
    match action {
        OperationAction::Install => {
            args.push("install".into());
            args.push(selector.into());
        }
        OperationAction::Update => {
            args.push("install".into());
            args.push("--only-upgrade".into());
            args.push(selector.into());
        }
        OperationAction::Remove => {
            args.push("remove".into());
            args.push(selector.into());
        }
        OperationAction::Repair => return Err("reparo APT não é suportado".into()),
    }
    Ok(args)
}

pub fn lifecycle_transaction_args(plan: &OperationPlan) -> Result<Vec<String>, String> {
    transaction_args_for_parts(plan.action, &selector_for_target(&plan.target), false)
}

fn simulation_args(action: OperationAction, selector: &str) -> Result<Vec<String>, String> {
    transaction_args_for_parts(action, selector, true)
}

pub fn simulate_transaction_with_executable(
    executable: &str,
    action: OperationAction,
    selector: &str,
) -> Result<(Vec<AptSolutionStep>, String, String), String> {
    let args = simulation_args(action, selector)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_inventory_query(executable, &refs)
        .map_err(|error| format!("simulação apt-get falhou: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(format!(
            "simulação apt-get saiu com {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    let (steps, fingerprint) = parse_simulation(&stdout)?;
    Ok((steps, fingerprint, stdout))
}

fn step_matches_target(step: &AptSolutionStep, spec: &AptPackageSpec) -> bool {
    step.package == spec.name
}

pub fn build_apt_plan_with_executables(
    action: OperationAction,
    input: &str,
    now: u64,
    apt_get: &str,
    apt_cache: &str,
    dpkg: &str,
) -> Result<OperationPlan, String> {
    if action == OperationAction::Repair {
        return Err("reparo APT não é suportado".into());
    }
    let spec = parse_package_spec(input)?;
    let candidate = query_apt_candidate_with_executables(apt_cache, dpkg, &spec)?;
    let architecture = spec
        .architecture
        .clone()
        .unwrap_or_else(|| candidate.architecture.clone());
    let selector = apt_selector(&spec.name, &architecture);
    let (steps, fingerprint, _) = simulate_transaction_with_executable(apt_get, action, &selector)?;
    let Some(target_step) = steps.iter().find(|step| step_matches_target(step, &spec)) else {
        return Err(match action {
            OperationAction::Install => {
                "simulação não instala o alvo; pacote já instalado ou indisponível".into()
            }
            OperationAction::Update => {
                "não há atualização candidata para o pacote instalado".into()
            }
            OperationAction::Remove => {
                "simulação não remove o alvo; pacote não está instalado".into()
            }
            OperationAction::Repair => unreachable!(),
        });
    };
    match action {
        OperationAction::Install if target_step.action != "install" => {
            return Err("simulação do alvo não é instalação nova".into())
        }
        OperationAction::Update if target_step.action != "upgrade" => {
            return Err("simulação do alvo não é atualização".into())
        }
        OperationAction::Remove if target_step.action != "remove" => {
            return Err("simulação do alvo não é remoção".into())
        }
        _ => {}
    }
    let to_version = if action == OperationAction::Remove {
        None
    } else {
        Some(
            target_step
                .version
                .clone()
                .or(candidate.candidate_version.clone())
                .ok_or_else(|| "versão candidata ausente".to_string())?,
        )
    };
    if action != OperationAction::Remove {
        let expected = candidate
            .candidate_version
            .as_ref()
            .ok_or_else(|| "pacote sem candidato APT".to_string())?;
        if to_version.as_ref() != Some(expected) {
            return Err(format!(
                "simulação usa {}, mas candidato é {expected}",
                to_version.clone().unwrap_or_default()
            ));
        }
    }
    let installed = candidate.installed_version.clone();
    if action == OperationAction::Install && installed.is_some() {
        return Err("pacote já está instalado".into());
    }
    if action == OperationAction::Update {
        let installed = installed
            .as_ref()
            .ok_or_else(|| "atualização exige pacote instalado".to_string())?;
        if Some(installed) == to_version.as_ref() {
            return Err("pacote já está na versão candidata".into());
        }
    }
    if action == OperationAction::Remove && installed.is_none() {
        return Err("remoção exige pacote instalado".into());
    }

    let locator = format!("{}:{}", spec.name, architecture);
    let mut target = Installation::new(ProviderId::Apt, Scope::System, &spec.name, &locator);
    target.architecture = Some(architecture.clone());
    target.version = installed.clone();
    target.revision = Some(fingerprint);
    let target_effect = match action {
        OperationAction::Install => "apt_target_install",
        OperationAction::Update => "apt_target_update",
        OperationAction::Remove => "apt_target_remove",
        OperationAction::Repair => unreachable!(),
    };
    let mut effects = Vec::new();
    for step in &steps {
        let is_target = step_matches_target(step, &spec);
        effects.push(PlannedEffect {
            kind: if is_target {
                target_effect.into()
            } else if step.action == "remove" {
                "apt_conflict_or_dependency_remove".into()
            } else {
                "apt_dependency_change".into()
            },
            description: format!(
                "{} {} {}{}",
                step.action,
                step.package,
                step.version.as_deref().unwrap_or("sem versão registrada"),
                step.architecture
                    .as_ref()
                    .map(|arch| format!(" [{arch}]"))
                    .unwrap_or_default()
            ),
            reversible: false,
        });
    }
    effects.push(PlannedEffect {
        kind: "apt_configuration_preserved".into(),
        description: "execução não usa purge nem --force-confnew; remoção deixa conffiles em estado config-files e conflitos de configuração preservam a versão existente por padrão".into(),
        reversible: false,
    });
    effects.push(PlannedEffect {
        kind: "rollback_not_guaranteed".into(),
        description: "não há rollback automático nem atomicidade com outros providers; APT/dpkg executam a transação nativa".into(),
        reversible: false,
    });
    let mut plan = build_plan(PlanInput {
        action,
        target,
        created_at: now,
        valid_for_secs: 600,
        to_version,
        effects,
        preconditions: vec![
            PlanPrecondition {
                kind: "apt_simulation_fingerprint".into(),
                description: "a simulação apt-get com todos os pacotes afetados permanece idêntica antes do despacho".into(),
            },
            PlanPrecondition {
                kind: "native_locks_preserved".into(),
                description: "locks fcntl de apt/dpkg são respeitados e nunca removidos pelo Unify".into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano APT inválido: {error:?}"))?;
    plan.from_version = installed;
    Ok(plan)
}

pub fn build_apt_plan(
    action: OperationAction,
    input: &str,
    now: u64,
) -> Result<OperationPlan, String> {
    build_apt_plan_with_executables(action, input, now, APT_GET, APT_CACHE, DPKG)
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &AptLifecycleConfig,
) -> Result<(), String> {
    if !config.supported_host {
        return Err("host não é Ubuntu/Debian tradicional com APT suportado".into());
    }
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Apt
        || plan.target.source.scope != Scope::System
        || plan.target.owner_uid.is_some()
    {
        return Err("somente alvos apt/system são executáveis nesta fatia".into());
    }
    if plan.action == OperationAction::Repair {
        return Err("reparo APT não é suportado".into());
    }
    if !valid_package_name(&plan.target.native_id)
        || plan.target.locator
            != format!(
                "{}:{}",
                plan.target.native_id,
                plan.target.architecture.as_deref().unwrap_or_default()
            )
    {
        return Err("alvo APT deve usar nome nativo e localizador nome:arquitetura exatos".into());
    }
    if !plan
        .effects
        .iter()
        .any(|effect| effect.kind.starts_with("apt_target_"))
    {
        return Err("plano APT exige efeito explícito do alvo".into());
    }
    let apt_get = executable_string(&config.apt_get, "apt-get")?;
    let dpkg_query = executable_string(&config.dpkg_query, "dpkg-query")?;
    let spec = parse_package_spec(&plan.target.locator)?;
    let selector = selector_for_target(&plan.target);
    let (_, fingerprint, _) =
        simulate_transaction_with_executable(apt_get, plan.action, &selector)?;
    if Some(&fingerprint) != plan.target.revision.as_ref() {
        return Err("plano obsoleto: simulação apt-get mudou após o planejamento".into());
    }
    let local = query_local_package_with_executable(dpkg_query, &spec)?;
    match plan.action {
        OperationAction::Install => {
            if local.is_some_and(|package| package.status == "installed") {
                return Err("plano obsoleto: pacote já está instalado".into());
            }
        }
        OperationAction::Update => {
            let local = local
                .filter(|package| package.status == "installed")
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
        }
        OperationAction::Remove => {
            let local = local
                .filter(|package| package.status == "installed")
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
        OperationAction::Repair => unreachable!(),
    }
    Ok(())
}

pub fn execute_lifecycle_transaction(
    plan: &OperationPlan,
    operation_id: &str,
    config: &AptLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para log de transação".into());
    }
    let executable = executable_string(&config.apt_get, "apt-get")?;
    let args = lifecycle_transaction_args(plan)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.apt.log"));
    run_native_transaction_with_environment(
        executable,
        &refs,
        &log_path,
        &[("DEBIAN_FRONTEND", "noninteractive")],
        on_provider_started,
    )
    .map_err(|error| format!("falha ao executar transação APT: {error}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AptStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &AptLifecycleConfig,
) -> AptStateVerification {
    match verify_lifecycle_state_result(plan, config) {
        Ok(value) => value,
        Err(error) => AptStateVerification::Inconclusive(error),
    }
}

fn verify_lifecycle_state_result(
    plan: &OperationPlan,
    config: &AptLifecycleConfig,
) -> Result<AptStateVerification, String> {
    let dpkg_query = executable_string(&config.dpkg_query, "dpkg-query")?;
    let spec = parse_package_spec(&plan.target.locator)?;
    let local = query_local_package_with_executable(dpkg_query, &spec)?;
    match plan.action {
        OperationAction::Install | OperationAction::Update => {
            if plan.action == OperationAction::Install
                && local.as_ref().is_none_or(|package| {
                    package.status == "not-installed" || package.status == "config-files"
                })
            {
                return Ok(AptStateVerification::Unchanged);
            }
            let Some(local) = local else {
                return Ok(AptStateVerification::Unchanged);
            };
            if local.status != "installed" {
                return Ok(AptStateVerification::UnexpectedState(format!(
                    "estado dpkg inesperado {}",
                    local.status
                )));
            }
            if local.architecture != plan.target.architecture.as_deref().unwrap_or_default() {
                return Ok(AptStateVerification::UnexpectedState(format!(
                    "arquitetura instalada {}, esperada {:?}",
                    local.architecture, plan.target.architecture
                )));
            }
            if Some(&local.version) == plan.to_version.as_ref() {
                Ok(AptStateVerification::DesiredState)
            } else if Some(&local.version)
                == plan.from_version.as_ref().or(plan.target.version.as_ref())
            {
                Ok(AptStateVerification::Unchanged)
            } else {
                Ok(AptStateVerification::UnexpectedState(format!(
                    "versão instalada {}, esperada {:?}",
                    local.version, plan.to_version
                )))
            }
        }
        OperationAction::Remove => match local {
            None => Ok(AptStateVerification::DesiredState),
            Some(local) if local.status == "config-files" => Ok(AptStateVerification::DesiredState),
            Some(local) if local.status == "installed" => {
                let planned = plan.from_version.as_ref().or(plan.target.version.as_ref());
                if planned == Some(&local.version) {
                    Ok(AptStateVerification::Unchanged)
                } else {
                    Ok(AptStateVerification::UnexpectedState(format!(
                        "pacote permanece instalado como {}",
                        local.version
                    )))
                }
            }
            Some(local) => Ok(AptStateVerification::UnexpectedState(format!(
                "estado dpkg inesperado {}",
                local.status
            ))),
        },
        OperationAction::Repair => Ok(AptStateVerification::UnexpectedState(
            "reparo APT não é executável".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_parser_covers_install_upgrade_remove_and_fingerprint() {
        let input = "Inst libx [1.0] (1.1 Ubuntu:24.04/noble [amd64])\nInst sl (5.02-1 Ubuntu:24.04/noble [amd64])\nRemv oldpkg (1.0)\nConf sl (5.02-1 Ubuntu:24.04/noble [amd64])\n";
        let (steps, fingerprint) = parse_simulation(input).unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].action, "upgrade");
        assert_eq!(steps[0].from_version.as_deref(), Some("1.0"));
        assert_eq!(steps[1].action, "install");
        assert_eq!(steps[1].architecture.as_deref(), Some("amd64"));
        assert_eq!(steps[2].action, "remove");
        assert_eq!(fingerprint.len(), 64);
    }

    #[test]
    fn apt_selector_is_canonical_and_avoids_architecture_all_qualifier() {
        assert_eq!(apt_selector("sl", "amd64"), "sl:amd64");
        assert_eq!(apt_selector("unify-configtest", "all"), "unify-configtest");
    }

    #[test]
    fn package_specs_validate_names_and_architectures() {
        assert!(parse_package_spec("sl").unwrap().architecture.is_none());
        assert_eq!(
            parse_package_spec("sl:amd64")
                .unwrap()
                .architecture
                .as_deref(),
            Some("amd64")
        );
        for invalid in ["", "a", "UPPER", "../x", "pkg;rm", "pkg:bad arch"] {
            assert!(parse_package_spec(invalid).is_err(), "{invalid}");
        }
    }
}
