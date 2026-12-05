use crate::process::{
    run_inventory_query, run_native_transaction_with_environment, run_read_query, QueryLimits,
    TransactionOutput,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

pub const DNF_SYSTEM_RESOURCE_KEY: &str = "dnf/system";
pub const DNF: &str = "/usr/bin/dnf";
pub const RPM: &str = "/usr/bin/rpm";
pub const DNF_SYSTEM_REPO_LOCK: &str = "/var/lib/dnf/system-repo.lock";
pub const DNF_SYSTEM_REPO_LOCK_SYSIMAGE: &str = "/usr/lib/sysimage/libdnf5/system-repo.lock";
pub const DNF_SYSTEM_REPO_LOCKS: [&str; 2] = [DNF_SYSTEM_REPO_LOCK, DNF_SYSTEM_REPO_LOCK_SYSIMAGE];

pub fn dnf_locks_busy(paths: &[&Path]) -> Option<PathBuf> {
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
pub struct DnfLifecycleConfig {
    pub dnf: PathBuf,
    pub rpm: PathBuf,
    pub transaction_log_dir: PathBuf,
    pub supported_host: bool,
}

impl Default for DnfLifecycleConfig {
    fn default() -> Self {
        Self {
            dnf: DNF.into(),
            rpm: RPM.into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
            supported_host: host_supports_dnf_lifecycle(),
        }
    }
}

pub fn host_supports_dnf_lifecycle() -> bool {
    crate::Distribution::detect()
        .ok()
        .and_then(crate::Distribution::provider)
        == Some(ProviderId::Dnf)
        && crate::detect_native_write_compatibility()
            == crate::NativeWriteCompatibility::Traditional
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DnfPackageSpec {
    pub name: String,
    pub architecture: Option<String>,
    pub selector: String,
}

pub fn valid_package_name(name: &str) -> bool {
    name.len() >= 2
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-' | '_'))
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
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

pub fn parse_package_spec(input: &str) -> Result<DnfPackageSpec, String> {
    let (name, architecture) = match input.split_once(':') {
        Some((name, architecture)) => (name, Some(architecture.to_string())),
        None => (input, None),
    };
    if !valid_package_name(name) {
        return Err("nome de pacote RPM inválido ou inseguro".into());
    }
    if let Some(architecture) = &architecture {
        if !valid_architecture(architecture) {
            return Err("arquitetura RPM inválida ou insegura".into());
        }
    }
    Ok(DnfPackageSpec {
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

fn query_output_text(executable: &str, args: &[&str], what: &str) -> Result<String, String> {
    let stdout = run_query(executable, args, what)?;
    String::from_utf8(stdout).map_err(|_| format!("saída {what} não UTF-8"))
}

fn resolution_query_limits() -> QueryLimits {
    QueryLimits {
        timeout: Duration::from_secs(90),
        ..QueryLimits::INVENTORY
    }
}

#[derive(Debug, Clone, Eq, PartialEq, serde::Serialize)]
pub struct DnfSearchResult {
    pub name: String,
    pub summary: String,
}

pub fn query_dnf_search_with_executable(
    executable: &str,
    term: &str,
    limit: usize,
) -> Result<Vec<DnfSearchResult>, String> {
    if term.trim().is_empty() || term.len() > 128 || term.chars().any(char::is_control) {
        return Err("termo de busca DNF inválido".into());
    }
    let stdout = query_output_text(executable, &["search", term], "dnf search")?;
    let mut results = Vec::new();
    for line in stdout.lines() {
        if results.len() >= limit {
            break;
        }
        let line = line.trim();
        if line.is_empty() || line.ends_with(':') || line.starts_with("Updating") {
            continue;
        }
        let Some((nevra, summary)) = line.split_once('\t') else {
            continue;
        };
        let name = nevra
            .rsplit_once('.')
            .filter(|(_, arch)| valid_architecture(arch))
            .map_or(nevra, |(name, _)| name);
        if valid_package_name(name) {
            results.push(DnfSearchResult {
                name: name.into(),
                summary: summary.chars().take(240).collect(),
            });
        }
    }
    Ok(results)
}

pub fn query_dnf_search(term: &str) -> Result<Vec<DnfSearchResult>, String> {
    query_dnf_search_with_executable(DNF, term, 50)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct RpmVersion {
    pub epoch: u64,
    pub version: String,
    pub release: String,
}

impl RpmVersion {
    fn display(&self) -> String {
        let vr = format!("{}-{}", self.version, self.release);
        if self.epoch == 0 {
            vr
        } else {
            format!("{}:{vr}", self.epoch)
        }
    }
}

fn parse_rpm_version(epoch: &str, version: &str, release: &str) -> Result<RpmVersion, String> {
    let epoch = epoch
        .parse()
        .map_err(|_| "epoch RPM inválido".to_string())?;
    if version.is_empty()
        || release.is_empty()
        || version.contains(char::is_whitespace)
        || release.contains(char::is_whitespace)
    {
        return Err("versão/release RPM inválida".into());
    }
    Ok(RpmVersion {
        epoch,
        version: version.into(),
        release: release.into(),
    })
}

fn parse_evr(evr: &str) -> Result<(u64, String), String> {
    let (epoch, vr) = match evr.split_once(':') {
        Some((epoch, vr)) => (
            epoch
                .parse()
                .map_err(|_| "epoch RPM inválido".to_string())?,
            vr,
        ),
        None => (0, evr),
    };
    if vr.is_empty() {
        return Err("EVR RPM vazio".into());
    }
    Ok((epoch, vr.into()))
}

fn canonical_nevra(name: &str, evr: &str, architecture: &str) -> Result<String, String> {
    let (epoch, vr) = parse_evr(evr)?;
    Ok(format!("{name}-{epoch}:{vr}.{architecture}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DnfCandidate {
    pub name: String,
    pub installed: Option<RpmVersion>,
    pub candidate: Option<RpmVersion>,
    pub architecture: String,
    pub repository: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct RpmLocalPackage {
    pub name: String,
    pub architecture: String,
    pub version: RpmVersion,
}

pub fn query_local_package_with_executable(
    rpm: &str,
    spec: &DnfPackageSpec,
    preferred_architecture: Option<&str>,
) -> Result<Option<RpmLocalPackage>, String> {
    let format = "%{NAME}|%{ARCH}|%{EPOCHNUM}|%{VERSION}|%{RELEASE}\n";
    let output = run_inventory_query(rpm, &["--query", "--queryformat", format, &spec.name])
        .map_err(|error| format!("consulta rpm falhou: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
        if stderr.contains("not installed") || stdout.contains("not installed") {
            return Ok(None);
        }
        return Err(format!(
            "rpm query saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = String::from_utf8(output.stdout).map_err(|_| "saída rpm não UTF-8".to_string())?;
    let mut packages = Vec::new();
    for line in stdout.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<_> = line.split('|').collect();
        let [name, architecture, epoch, version, release] = fields.as_slice() else {
            return Err("registro rpm local inválido".into());
        };
        packages.push(RpmLocalPackage {
            name: (*name).into(),
            architecture: (*architecture).into(),
            version: parse_rpm_version(epoch, version, release)?,
        });
    }
    let wanted = spec.architecture.as_deref().or(preferred_architecture);
    if let Some(architecture) = wanted {
        if let Some(package) = packages
            .iter()
            .find(|package| package.architecture == architecture)
        {
            return Ok(Some(package.clone()));
        }
    }
    Ok(packages.into_iter().next())
}

pub fn query_dnf_candidate_with_executables(
    dnf: &str,
    rpm: &str,
    spec: &DnfPackageSpec,
) -> Result<DnfCandidate, String> {
    let selector = match &spec.architecture {
        Some(architecture) => format!("{}.{}", spec.name, architecture),
        None => spec.name.clone(),
    };
    let format = "%{name}|%{arch}|%{epoch}|%{version}|%{release}|%{repoid}\n";
    let args = [
        "repoquery",
        "--latest-limit",
        "1",
        "--qf",
        format,
        &selector,
    ];
    let output = run_read_query(dnf, &args, resolution_query_limits())
        .map_err(|error| format!("consulta dnf repoquery falhou: {error}"))?;
    let stdout = String::from_utf8(output.stdout).map_err(|_| "repoquery não UTF-8".to_string())?;
    let mut candidate = None;
    let mut architecture = spec.architecture.clone();
    let mut repository = None;
    if output.status.success() {
        if let Some(line) = stdout.lines().rev().find(|line| line.contains('|')) {
            let fields: Vec<_> = line.split('|').collect();
            if fields.len() == 6 && fields[0] == spec.name {
                let version = parse_rpm_version(fields[2], fields[3], fields[4])?;
                architecture = Some(fields[1].into());
                repository = Some(fields[5].into());
                candidate = Some(version);
            }
        }
    }
    let installed_before_arch = query_local_package_with_executable(rpm, spec, None)?;
    let architecture = architecture
        .or_else(|| {
            installed_before_arch
                .as_ref()
                .map(|package| package.architecture.clone())
        })
        .ok_or_else(|| {
            "arquitetura RPM não determinada pelo candidato nem pela instalação".to_string()
        })?;
    let installed = query_local_package_with_executable(rpm, spec, Some(&architecture))?
        .map(|package| package.version);
    if let Some(requested) = &spec.architecture {
        if requested != &architecture {
            return Err(format!(
                "arquitetura solicitada {requested}, mas o candidato é {architecture}"
            ));
        }
    }
    Ok(DnfCandidate {
        name: spec.name.clone(),
        installed,
        candidate,
        architecture,
        repository,
    })
}

pub fn query_dnf_candidate(spec: &DnfPackageSpec) -> Result<DnfCandidate, String> {
    query_dnf_candidate_with_executables(DNF, RPM, spec)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DnfSolutionStep {
    pub action: &'static str,
    pub package: String,
    pub architecture: String,
    pub evr: String,
    pub repository: String,
    pub from_evr: Option<String>,
}

fn parse_resolution_table(input: &str) -> Result<Vec<DnfSolutionStep>, String> {
    let mut steps: Vec<DnfSolutionStep> = Vec::new();
    let mut section = None;
    for line in input.lines() {
        let trimmed = line.trim_end();
        match trimmed {
            "Installing:" | "Installing weak dependencies:" => {
                section = Some("install");
                continue;
            }
            "Upgrading:" => {
                section = Some("upgrade");
                continue;
            }
            "Removing:" | "Removing unused dependencies:" => {
                section = Some("remove");
                continue;
            }
            "Transaction Summary:" => break,
            _ => {}
        }
        if !line.starts_with(' ') || trimmed.trim().is_empty() {
            continue;
        }
        let body = trimmed.trim();
        if let Some(replacing) = body.strip_prefix("replacing ") {
            let fields: Vec<_> = replacing.split_ascii_whitespace().collect();
            if fields.len() >= 3 {
                if let Some(last) = steps.last_mut() {
                    if last.package == fields[0] {
                        last.from_evr = Some(fields[2].into());
                    }
                }
            }
            continue;
        }
        let Some(action) = section else {
            continue;
        };
        let fields: Vec<_> = body.split_ascii_whitespace().collect();
        if fields.len() < 5 {
            continue;
        }
        steps.push(DnfSolutionStep {
            action,
            package: fields[0].into(),
            architecture: fields[1].into(),
            evr: fields[2].into(),
            // dnf5 expõe pacotes já instalados com um identificador interno
            // opaco na coluna Repository; canonicalizamos para o banco RPM local.
            repository: if action == "remove" {
                "@System".into()
            } else {
                fields[3].into()
            },
            from_evr: None,
        });
    }
    if steps.is_empty() {
        return Err("resolução DNF não contém pacotes".into());
    }
    Ok(steps)
}

pub fn parse_simulation(input: &str) -> Result<(Vec<DnfSolutionStep>, String), String> {
    let steps = parse_resolution_table(input)?;
    let mut canonical = String::new();
    for step in &steps {
        canonical.push_str(&format!(
            "{}|{}|{}|{}|{}|{}\n",
            step.action,
            step.package,
            step.architecture,
            step.evr,
            step.repository,
            step.from_evr.as_deref().unwrap_or("")
        ));
    }
    let fingerprint = Sha256::new()
        .chain_update(canonical.as_bytes())
        .finalize()
        .iter()
        .fold(String::new(), |mut output, byte| {
            use std::fmt::Write;
            let _ = write!(output, "{byte:02x}");
            output
        });
    Ok((steps, fingerprint))
}

fn common_dnf_args() -> Vec<&'static str> {
    vec!["--setopt=metadata_expire=300"]
}

fn selector_for_parts(name: &str, architecture: &str) -> String {
    format!("{name}.{architecture}")
}

fn transaction_args_for_parts(
    action: OperationAction,
    selector: &str,
    simulate: bool,
) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = common_dnf_args().into_iter().map(str::to_string).collect();
    args.push(
        if simulate {
            "--assumeno"
        } else {
            "--assumeyes"
        }
        .into(),
    );
    match action {
        OperationAction::Install => args.push("install".into()),
        OperationAction::Update => args.push("upgrade".into()),
        OperationAction::Remove => args.push("remove".into()),
        OperationAction::Repair => return Err("reparo DNF não é suportado".into()),
    }
    args.push(selector.into());
    Ok(args)
}

pub fn simulate_transaction_with_executable(
    executable: &str,
    action: OperationAction,
    selector: &str,
) -> Result<(Vec<DnfSolutionStep>, String, String), String> {
    let args = transaction_args_for_parts(action, selector, true)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_read_query(executable, &refs, resolution_query_limits())
        .map_err(|error| format!("simulação dnf falhou: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    // dnf5 imprime a tabela da transação em stdout e o aborto/assinatura final
    // em stderr; a resolução canônica é a junção dos dois fluxos.
    let resolution = format!("{stdout}{stderr}");
    if resolution.contains("Operation aborted by the user") {
        let (steps, fingerprint) = parse_simulation(&resolution)?;
        return Ok((steps, fingerprint, resolution));
    }
    Err(format!(
        "simulação dnf saiu com {} sem resolução confirmável: {}",
        output.status,
        stderr.trim()
    ))
}

fn step_matches_target(step: &DnfSolutionStep, spec: &DnfPackageSpec, architecture: &str) -> bool {
    step.package == spec.name && step.architecture == architecture
}

pub fn build_dnf_plan_with_executables(
    action: OperationAction,
    input: &str,
    now: u64,
    dnf: &str,
    rpm: &str,
) -> Result<OperationPlan, String> {
    if action == OperationAction::Repair {
        return Err("reparo DNF não é suportado".into());
    }
    let spec = parse_package_spec(input)?;
    let candidate = query_dnf_candidate_with_executables(dnf, rpm, &spec)?;
    let architecture = candidate.architecture.clone();
    let selector = selector_for_parts(&spec.name, &architecture);
    let (steps, fingerprint, _) = simulate_transaction_with_executable(dnf, action, &selector)?;
    let Some(target_step) = steps
        .iter()
        .find(|step| step_matches_target(step, &spec, &architecture))
    else {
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
    if action != OperationAction::Remove {
        let expected = candidate
            .candidate
            .as_ref()
            .ok_or_else(|| "pacote sem candidato DNF".to_string())?;
        let (step_epoch, evr_without_epoch) = parse_evr(&target_step.evr)?;
        let expected_vr = format!("{}-{}", expected.version, expected.release);
        if step_epoch != expected.epoch || evr_without_epoch != expected_vr {
            return Err(format!(
                "simulação usa {}, mas candidato é {expected_vr}",
                target_step.evr
            ));
        }
    }
    let installed = candidate.installed.clone();
    if action == OperationAction::Install && installed.is_some() {
        return Err("pacote já está instalado".into());
    }
    if action == OperationAction::Update {
        let installed = installed
            .as_ref()
            .ok_or_else(|| "atualização exige pacote instalado".to_string())?;
        let candidate_version = candidate
            .candidate
            .as_ref()
            .ok_or_else(|| "atualização exige candidato DNF".to_string())?;
        if installed == candidate_version {
            return Err("pacote já está na versão candidata".into());
        }
    }
    if action == OperationAction::Remove && installed.is_none() {
        return Err("remoção exige pacote instalado".into());
    }

    let canonical = canonical_nevra(&spec.name, &target_step.evr, &architecture)?;
    let mut target = Installation::new(ProviderId::Dnf, Scope::System, &spec.name, &canonical);
    target.architecture = Some(architecture.clone());
    target.version = installed.as_ref().map(RpmVersion::display);
    target.revision = Some(fingerprint);
    target.origin = if action == OperationAction::Remove {
        Some("@System".into())
    } else {
        candidate.repository.clone()
    };
    let to_version = if action == OperationAction::Remove {
        None
    } else {
        candidate.candidate.as_ref().map(RpmVersion::display)
    };
    let target_effect = match action {
        OperationAction::Install => "dnf_target_install",
        OperationAction::Update => "dnf_target_update",
        OperationAction::Remove => "dnf_target_remove",
        OperationAction::Repair => unreachable!(),
    };
    let mut effects = Vec::new();
    for step in &steps {
        let is_target = step_matches_target(step, &spec, &architecture);
        effects.push(PlannedEffect {
            kind: if is_target {
                target_effect.into()
            } else if step.action == "remove" {
                "dnf_conflict_or_dependency_remove".into()
            } else {
                "dnf_dependency_change".into()
            },
            description: format!(
                "{} {}-{}.{}, repositório {}{}",
                step.action,
                step.package,
                step.evr,
                step.architecture,
                step.repository,
                step.from_evr
                    .as_ref()
                    .map(|from| format!(" substituindo {from}"))
                    .unwrap_or_default()
            ),
            reversible: false,
        });
    }
    effects.push(PlannedEffect {
        kind: "dnf_configuration_native".into(),
        description: "arquivos de configuração e scripts seguem a política RPM do pacote; o Unify não executa purge nem remove dados fora da posse do pacote".into(),
        reversible: false,
    });
    effects.push(PlannedEffect {
        kind: "rollback_not_guaranteed".into(),
        description: "não há rollback automático nem atomicidade com outros providers; DNF/RPM executam a transação nativa".into(),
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
                kind: "dnf_resolution_fingerprint".into(),
                description: "a resolução dnf com todos os pacotes afetados permanece idêntica antes do despacho".into(),
            },
            PlanPrecondition {
                kind: "native_locks_available".into(),
                description: "lock fcntl do repositório de sistema DNF não está retido".into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano DNF inválido: {error:?}"))?;
    plan.from_version = installed.as_ref().map(RpmVersion::display);
    Ok(plan)
}

pub fn build_dnf_plan(
    action: OperationAction,
    input: &str,
    now: u64,
) -> Result<OperationPlan, String> {
    build_dnf_plan_with_executables(action, input, now, DNF, RPM)
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &DnfLifecycleConfig,
) -> Result<(), String> {
    if !config.supported_host {
        return Err("host não é Fedora tradicional com DNF suportado".into());
    }
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Dnf
        || plan.target.source.scope != Scope::System
        || plan.target.owner_uid.is_some()
    {
        return Err("somente alvos dnf/system são executáveis nesta fatia".into());
    }
    if plan.action == OperationAction::Repair {
        return Err("reparo DNF não é suportado".into());
    }
    if !valid_package_name(&plan.target.native_id)
        || plan.target.architecture.is_none()
        || !plan
            .target
            .locator
            .starts_with(&format!("{}-", plan.target.native_id))
    {
        return Err("alvo DNF deve usar nome nativo e NEVRA canônico".into());
    }
    if !plan
        .effects
        .iter()
        .any(|effect| effect.kind.starts_with("dnf_target_"))
    {
        return Err("plano DNF exige efeito explícito do alvo".into());
    }
    let dnf = executable_string(&config.dnf, "dnf")?;
    let rpm = executable_string(&config.rpm, "rpm")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let spec = parse_package_spec(&format!("{}:{architecture}", plan.target.native_id))?;
    let selector = selector_for_parts(&plan.target.native_id, architecture);
    let (_, fingerprint, _) = simulate_transaction_with_executable(dnf, plan.action, &selector)?;
    if Some(&fingerprint) != plan.target.revision.as_ref() {
        return Err("plano obsoleto: resolução dnf mudou após o planejamento".into());
    }
    let local = query_local_package_with_executable(rpm, &spec, Some(architecture))?;
    match plan.action {
        OperationAction::Install => {
            if local.is_some() {
                return Err("plano obsoleto: pacote já está instalado".into());
            }
        }
        OperationAction::Update | OperationAction::Remove => {
            let local =
                local.ok_or_else(|| "plano obsoleto: pacote não está instalado".to_string())?;
            let planned = plan
                .from_version
                .as_ref()
                .or(plan.target.version.as_ref())
                .ok_or_else(|| "operação exige versão instalada conhecida".to_string())?;
            if planned != &local.version.display() {
                return Err(format!(
                    "plano obsoleto: instalado é {}, plano esperava {planned}",
                    local.version.display()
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
    config: &DnfLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para log de transação".into());
    }
    let executable = executable_string(&config.dnf, "dnf")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let selector = selector_for_parts(&plan.target.native_id, architecture);
    let args = transaction_args_for_parts(plan.action, &selector, false)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.dnf.log"));
    run_native_transaction_with_environment(
        executable,
        &refs,
        &log_path,
        &[("LC_ALL", "C")],
        on_provider_started,
    )
    .map_err(|error| format!("falha ao executar transação DNF: {error}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DnfStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &DnfLifecycleConfig,
) -> DnfStateVerification {
    match verify_lifecycle_state_result(plan, config) {
        Ok(value) => value,
        Err(error) => DnfStateVerification::Inconclusive(error),
    }
}

fn verify_lifecycle_state_result(
    plan: &OperationPlan,
    config: &DnfLifecycleConfig,
) -> Result<DnfStateVerification, String> {
    let rpm = executable_string(&config.rpm, "rpm")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let spec = parse_package_spec(&format!("{}:{architecture}", plan.target.native_id))?;
    let local = query_local_package_with_executable(rpm, &spec, Some(architecture))?;
    match plan.action {
        OperationAction::Install | OperationAction::Update => {
            let Some(local) = local else {
                return Ok(DnfStateVerification::Unchanged);
            };
            let display = local.version.display();
            if Some(&display) == plan.to_version.as_ref() {
                Ok(DnfStateVerification::DesiredState)
            } else if Some(&display) == plan.from_version.as_ref().or(plan.target.version.as_ref())
            {
                Ok(DnfStateVerification::Unchanged)
            } else {
                Ok(DnfStateVerification::UnexpectedState(format!(
                    "versão instalada {display}, esperada {:?}",
                    plan.to_version
                )))
            }
        }
        OperationAction::Remove => match local {
            None => Ok(DnfStateVerification::DesiredState),
            Some(local) => {
                let display = local.version.display();
                let planned = plan.from_version.as_ref().or(plan.target.version.as_ref());
                if planned == Some(&display) {
                    Ok(DnfStateVerification::Unchanged)
                } else {
                    Ok(DnfStateVerification::UnexpectedState(format!(
                        "pacote permanece instalado como {display}"
                    )))
                }
            }
        },
        OperationAction::Repair => Ok(DnfStateVerification::UnexpectedState(
            "reparo DNF não é executável".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_parser_covers_install_upgrade_remove_and_fingerprint() {
        let input = "Package Arch Version Repository Size\nUpgrading:\n dnf5 x86_64 0:5.4.8.0-2.fc44 updates 3.7 MiB\n   replacing dnf5 x86_64 0:5.4.6.0-1.fc44 oldrepo 3.4 MiB\nInstalling weak dependencies:\n dep noarch 0:1-1.fc44 updates 1 KiB\nTransaction Summary:\n";
        let (steps, fingerprint) = parse_simulation(input).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].action, "upgrade");
        assert_eq!(steps[0].from_evr.as_deref(), Some("0:5.4.6.0-1.fc44"));
        assert_eq!(steps[1].action, "install");
        assert_eq!(fingerprint.len(), 64);

        let removal = "Package Arch Version Repository Size\nRemoving:\n vim-minimal x86_64 2:9.2.1202-1.fc44 32d350776ed24760a8ccf89bc94ae52c 1.8 MiB\nRemoving unused dependencies:\n vim-data noarch 2:9.2.1202-1.fc44 32d350776ed24760a8ccf89bc94ae52c 10.2 KiB\nTransaction Summary:\n";
        let (steps, _) = parse_simulation(removal).unwrap();
        assert_eq!(steps.len(), 2);
        assert!(steps.iter().all(|step| step.action == "remove"));
        assert!(steps.iter().all(|step| step.repository == "@System"));
    }

    #[test]
    fn package_specs_validate_names_and_architectures() {
        assert!(parse_package_spec("sl").unwrap().architecture.is_none());
        assert_eq!(
            parse_package_spec("sl:x86_64")
                .unwrap()
                .architecture
                .as_deref(),
            Some("x86_64")
        );
        for invalid in ["", "a", "../x", "pkg;rm", "pkg:bad arch"] {
            assert!(parse_package_spec(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn canonical_nevra_includes_epoch_version_release_and_architecture() {
        assert_eq!(
            canonical_nevra("sl", "0:5.02-25.fc44", "x86_64").unwrap(),
            "sl-0:5.02-25.fc44.x86_64"
        );
    }
}
