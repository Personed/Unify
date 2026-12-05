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

pub const ZYPPER_SYSTEM_RESOURCE_KEY: &str = "zypper/system";
pub const ZYPPER: &str = "/usr/bin/zypper";
pub const RPM: &str = "/usr/bin/rpm";
pub const ZYPPER_SYSTEM_LOCK: &str = "/run/zypp.pid";
pub const ZYPPER_SYSTEM_LOCKS: [&str; 1] = [ZYPPER_SYSTEM_LOCK];

pub fn zypper_locks_busy(paths: &[&Path]) -> Option<PathBuf> {
    for path in paths {
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        let Some(pid) = contents
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == 0 {
            continue;
        }
        let proc = Path::new("/proc").join(pid.to_string());
        let cmdline_nonempty = std::fs::read(proc.join("cmdline"))
            .map(|bytes| bytes.iter().any(|byte| *byte != 0))
            .unwrap_or(false);
        if proc.is_dir() && cmdline_nonempty {
            return Some((*path).to_path_buf());
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct ZypperLifecycleConfig {
    pub zypper: PathBuf,
    pub rpm: PathBuf,
    pub transaction_log_dir: PathBuf,
    pub supported_host: bool,
}

impl Default for ZypperLifecycleConfig {
    fn default() -> Self {
        Self {
            zypper: ZYPPER.into(),
            rpm: RPM.into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
            supported_host: host_supports_zypper_lifecycle(),
        }
    }
}

pub fn host_supports_zypper_lifecycle() -> bool {
    crate::Distribution::detect()
        .ok()
        .and_then(crate::Distribution::provider)
        == Some(ProviderId::Zypper)
        && crate::detect_native_write_compatibility()
            == crate::NativeWriteCompatibility::Traditional
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ZypperPackageSpec {
    pub name: String,
    pub architecture: Option<String>,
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

pub fn parse_package_spec(input: &str) -> Result<ZypperPackageSpec, String> {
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
    Ok(ZypperPackageSpec {
        name: name.into(),
        architecture,
    })
}

fn executable_string<'a>(path: &'a Path, what: &str) -> Result<&'a str, String> {
    path.to_str()
        .filter(|value| Path::new(value).is_absolute())
        .ok_or_else(|| format!("{what} deve ser caminho absoluto UTF-8"))
}

fn resolution_query_limits() -> QueryLimits {
    QueryLimits {
        timeout: Duration::from_secs(90),
        ..QueryLimits::INVENTORY
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ZypperLocalPackage {
    pub architecture: String,
    pub edition: String,
}

pub fn query_local_package_with_executable(
    rpm: &str,
    spec: &ZypperPackageSpec,
    preferred_architecture: Option<&str>,
) -> Result<Option<ZypperLocalPackage>, String> {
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
        let [_name, architecture, epoch, version, release] = fields.as_slice() else {
            return Err("registro rpm local inválido".into());
        };
        let vr = format!("{version}-{release}");
        let edition = if epoch == &"0" {
            vr
        } else {
            format!("{epoch}:{vr}")
        };
        packages.push(ZypperLocalPackage {
            architecture: (*architecture).into(),
            edition,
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

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ZypperSolutionStep {
    pub action: &'static str,
    pub kind: String,
    pub package: String,
    pub architecture: String,
    pub edition: String,
    pub repository: String,
}

fn parse_resolution_xml(input: &str) -> Result<Vec<ZypperSolutionStep>, String> {
    let document =
        roxmltree::Document::parse(input).map_err(|_| "XML zypper inválido".to_string())?;
    let summary = document
        .descendants()
        .find(|node| node.has_tag_name("install-summary"))
        .ok_or_else(|| "simulação zypper sem install-summary".to_string())?;
    let mut steps = Vec::new();
    for section in summary.children().filter(|node| node.is_element()) {
        let action = match section.tag_name().name() {
            "to-install" => "install",
            "to-upgrade" => "upgrade",
            "to-remove" => "remove",
            "to-downgrade" => "downgrade",
            "to-reinstall" => "reinstall",
            _ => continue,
        };
        for node in section
            .children()
            .filter(|node| node.has_tag_name("solvable"))
        {
            let get = |name: &str| -> Result<String, String> {
                node.attribute(name)
                    .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
                    .map(str::to_string)
                    .ok_or_else(|| format!("solvable zypper sem {name}"))
            };
            steps.push(ZypperSolutionStep {
                action,
                kind: get("type")?,
                package: get("name")?,
                architecture: get("arch")?,
                edition: get("edition")?,
                repository: get("repository")?,
            });
        }
    }
    if steps.is_empty() {
        return Err("resolução zypper não contém pacotes".into());
    }
    Ok(steps)
}

pub fn parse_simulation(input: &str) -> Result<(Vec<ZypperSolutionStep>, String), String> {
    let steps = parse_resolution_xml(input)?;
    let mut canonical = String::new();
    for step in &steps {
        canonical.push_str(&format!(
            "{}|{}|{}|{}|{}|{}\n",
            step.action, step.kind, step.package, step.architecture, step.edition, step.repository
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

fn selector_for_parts(name: &str, architecture: Option<&str>) -> String {
    architecture.map_or_else(|| name.into(), |arch| format!("{name}.{arch}"))
}

fn transaction_args(
    action: OperationAction,
    selector: &str,
    simulate: bool,
) -> Result<Vec<String>, String> {
    let command = match action {
        OperationAction::Install => "install",
        OperationAction::Update => "update",
        OperationAction::Remove => "remove",
        OperationAction::Repair => return Err("reparo Zypper não é suportado".into()),
    };
    let mut args = vec![
        "--no-color".to_string(),
        "--non-interactive".to_string(),
        "--no-cd".to_string(),
        "--xmlout".to_string(),
        "--no-refresh".to_string(),
        command.to_string(),
    ];
    if simulate {
        args.push("--dry-run".into());
    }
    args.push(selector.into());
    Ok(args)
}

fn xml_diagnostic_text(input: &str) -> String {
    let Ok(document) = roxmltree::Document::parse(input) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for node in document.descendants() {
        if node.has_tag_name("message") && node.attribute("type") == Some("error")
            || node.has_tag_name("description")
        {
            let text: String = node
                .text()
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !text.is_empty() {
                parts.push(text);
            }
        }
    }
    let joined = parts.join("; ");
    joined.chars().take(1200).collect()
}

pub fn simulate_transaction_with_executable(
    executable: &str,
    action: OperationAction,
    selector: &str,
) -> Result<(Vec<ZypperSolutionStep>, String, String), String> {
    let mut args = transaction_args(action, selector, true)?;
    if !rustix::process::geteuid().is_root() {
        // zypper exige root para install --dry-run em "/", mas aceita resolver um alvo
        // --root distinto sem privilégio. "/./" é o mesmo sistema vivo, apenas não é a
        // string canônica "/"; a simulação continua somente leitura e usa --no-refresh.
        let insert_at = args
            .iter()
            .position(|arg| arg == "install" || arg == "update" || arg == "remove")
            .unwrap_or(args.len());
        args.insert(insert_at, "/./".into());
        args.insert(insert_at, "--root".into());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_read_query(executable, &refs, resolution_query_limits())
        .map_err(|error| format!("simulação zypper falhou: {error}"))?;
    let stdout =
        String::from_utf8(output.stdout).map_err(|_| "simulação zypper não UTF-8".to_string())?;
    if output.status.success() {
        let (steps, fingerprint) = parse_simulation(&stdout)?;
        return Ok((steps, fingerprint, stdout));
    }
    let detail = xml_diagnostic_text(&stdout);
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(format!(
        "simulação zypper saiu com {}: {}",
        output.status,
        if detail.is_empty() { stderr } else { detail }
    ))
}

fn step_matches_target(step: &ZypperSolutionStep, spec: &ZypperPackageSpec) -> bool {
    step.kind == "package"
        && step.package == spec.name
        && spec
            .architecture
            .as_ref()
            .is_none_or(|architecture| &step.architecture == architecture)
}

pub fn build_zypper_plan_with_executables(
    action: OperationAction,
    input: &str,
    now: u64,
    zypper: &str,
    rpm: &str,
) -> Result<OperationPlan, String> {
    if action == OperationAction::Repair {
        return Err("reparo Zypper não é suportado".into());
    }
    let spec = parse_package_spec(input)?;
    let installed_before = query_local_package_with_executable(rpm, &spec, None)?;
    let architecture = spec.architecture.clone().or_else(|| {
        installed_before
            .as_ref()
            .map(|package| package.architecture.clone())
    });
    let selector = selector_for_parts(&spec.name, architecture.as_deref());
    let (steps, fingerprint, _) = simulate_transaction_with_executable(zypper, action, &selector)?;
    let wanted_action = match action {
        OperationAction::Install => "install",
        OperationAction::Update => "upgrade",
        OperationAction::Remove => "remove",
        OperationAction::Repair => unreachable!(),
    };
    let Some(target_step) = steps
        .iter()
        .find(|step| step.action == wanted_action && step_matches_target(step, &spec))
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
    let architecture = target_step.architecture.clone();
    if let Some(requested) = &spec.architecture {
        if requested != &architecture {
            return Err(format!(
                "arquitetura solicitada {requested}, mas o candidato é {architecture}"
            ));
        }
    }
    let installed = query_local_package_with_executable(rpm, &spec, Some(&architecture))?;
    if action == OperationAction::Install && installed.is_some() {
        return Err("pacote já está instalado".into());
    }
    if action == OperationAction::Update {
        let installed = installed
            .as_ref()
            .ok_or_else(|| "atualização exige pacote instalado".to_string())?;
        if installed.edition == target_step.edition {
            return Err("pacote já está na edição candidata".into());
        }
    }
    if action == OperationAction::Remove && installed.is_none() {
        return Err("remoção exige pacote instalado".into());
    }

    let locator = format!("{}-{}.{}", spec.name, target_step.edition, architecture);
    let mut target = Installation::new(ProviderId::Zypper, Scope::System, &spec.name, &locator);
    target.architecture = Some(architecture.clone());
    target.version = installed.as_ref().map(|package| package.edition.clone());
    target.revision = Some(fingerprint);
    target.origin = Some(target_step.repository.clone());
    let target_effect = match action {
        OperationAction::Install => "zypper_target_install",
        OperationAction::Update => "zypper_target_update",
        OperationAction::Remove => "zypper_target_remove",
        OperationAction::Repair => unreachable!(),
    };
    let mut effects = Vec::new();
    for step in &steps {
        let is_target = step == target_step;
        effects.push(PlannedEffect {
            kind: if is_target {
                target_effect.into()
            } else if step.action == "remove" {
                "zypper_conflict_or_dependency_remove".into()
            } else {
                "zypper_dependency_change".into()
            },
            description: format!(
                "{} {} {}-{}.{} , repositório {}",
                step.action,
                step.kind,
                step.package,
                step.edition,
                step.architecture,
                step.repository
            ),
            reversible: false,
        });
    }
    effects.push(PlannedEffect {
        kind: "zypper_configuration_native".into(),
        description: "arquivos de configuração e scripts seguem a política RPM do pacote; o Unify não executa purge nem remove dados fora da posse do pacote".into(),
        reversible: false,
    });
    effects.push(PlannedEffect {
        kind: "rollback_not_guaranteed".into(),
        description: "não há rollback automático nem atomicidade com outros providers; Zypper/RPM executam a transação nativa".into(),
        reversible: false,
    });
    let mut plan = build_plan(PlanInput {
        action,
        target,
        created_at: now,
        valid_for_secs: 600,
        to_version: if action == OperationAction::Remove {
            None
        } else {
            Some(target_step.edition.clone())
        },
        effects,
        preconditions: vec![
            PlanPrecondition {
                kind: "zypper_resolution_fingerprint".into(),
                description: "a resolução zypper com todos os pacotes afetados permanece idêntica antes do despacho".into(),
            },
            PlanPrecondition {
                kind: "native_locks_available".into(),
                description: "lock nativo do sistema Zypper/libzypp não está retido".into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano Zypper inválido: {error:?}"))?;
    plan.from_version = installed.as_ref().map(|package| package.edition.clone());
    Ok(plan)
}

pub fn build_zypper_plan(
    action: OperationAction,
    input: &str,
    now: u64,
) -> Result<OperationPlan, String> {
    build_zypper_plan_with_executables(action, input, now, ZYPPER, RPM)
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &ZypperLifecycleConfig,
) -> Result<(), String> {
    if !config.supported_host {
        return Err("host não é openSUSE/SLES tradicional com Zypper suportado".into());
    }
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Zypper
        || plan.target.source.scope != Scope::System
        || plan.target.owner_uid.is_some()
    {
        return Err("somente alvos zypper/system são executáveis nesta fatia".into());
    }
    if plan.action == OperationAction::Repair {
        return Err("reparo Zypper não é suportado".into());
    }
    if !valid_package_name(&plan.target.native_id) || plan.target.architecture.is_none() {
        return Err("alvo Zypper deve usar nome nativo e arquitetura explícita".into());
    }
    if !plan
        .effects
        .iter()
        .any(|effect| effect.kind.starts_with("zypper_target_"))
    {
        return Err("plano Zypper exige efeito explícito do alvo".into());
    }
    let zypper = executable_string(&config.zypper, "zypper")?;
    let rpm = executable_string(&config.rpm, "rpm")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let spec = parse_package_spec(&format!("{}:{architecture}", plan.target.native_id))?;
    let selector = selector_for_parts(&plan.target.native_id, Some(architecture));
    let (_, fingerprint, _) = simulate_transaction_with_executable(zypper, plan.action, &selector)?;
    if Some(&fingerprint) != plan.target.revision.as_ref() {
        return Err("plano obsoleto: resolução zypper mudou após o planejamento".into());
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
                .ok_or_else(|| "operação exige edição instalada conhecida".to_string())?;
            if planned != &local.edition {
                return Err(format!(
                    "plano obsoleto: instalado é {}, plano esperava {planned}",
                    local.edition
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
    config: &ZypperLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para log de transação".into());
    }
    let executable = executable_string(&config.zypper, "zypper")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let selector = selector_for_parts(&plan.target.native_id, Some(architecture));
    let args = transaction_args(plan.action, &selector, false)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.zypper.log"));
    run_native_transaction_with_environment(
        executable,
        &refs,
        &log_path,
        &[("LC_ALL", "C")],
        on_provider_started,
    )
    .map_err(|error| format!("falha ao executar transação Zypper: {error}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ZypperStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &ZypperLifecycleConfig,
) -> ZypperStateVerification {
    match verify_lifecycle_state_result(plan, config) {
        Ok(value) => value,
        Err(error) => ZypperStateVerification::Inconclusive(error),
    }
}

fn verify_lifecycle_state_result(
    plan: &OperationPlan,
    config: &ZypperLifecycleConfig,
) -> Result<ZypperStateVerification, String> {
    let rpm = executable_string(&config.rpm, "rpm")?;
    let architecture = plan.target.architecture.as_deref().unwrap_or_default();
    let spec = parse_package_spec(&format!("{}:{architecture}", plan.target.native_id))?;
    let local = query_local_package_with_executable(rpm, &spec, Some(architecture))?;
    match plan.action {
        OperationAction::Install | OperationAction::Update => {
            let Some(local) = local else {
                return Ok(ZypperStateVerification::Unchanged);
            };
            if Some(&local.edition) == plan.to_version.as_ref() {
                Ok(ZypperStateVerification::DesiredState)
            } else if Some(&local.edition)
                == plan.from_version.as_ref().or(plan.target.version.as_ref())
            {
                Ok(ZypperStateVerification::Unchanged)
            } else {
                Ok(ZypperStateVerification::UnexpectedState(format!(
                    "edição instalada {}, esperada {:?}",
                    local.edition, plan.to_version
                )))
            }
        }
        OperationAction::Remove => match local {
            None => Ok(ZypperStateVerification::DesiredState),
            Some(local) => {
                let planned = plan.from_version.as_ref().or(plan.target.version.as_ref());
                if planned == Some(&local.edition) {
                    Ok(ZypperStateVerification::Unchanged)
                } else {
                    Ok(ZypperStateVerification::UnexpectedState(format!(
                        "pacote permanece instalado como {}",
                        local.edition
                    )))
                }
            }
        },
        OperationAction::Repair => Ok(ZypperStateVerification::UnexpectedState(
            "reparo Zypper não é executável".into(),
        )),
    }
}

#[derive(Debug, Clone, Eq, PartialEq, serde::Serialize)]
pub struct ZypperSearchResult {
    pub name: String,
    pub edition: String,
    pub architecture: String,
    pub repository: String,
    pub summary: String,
}

pub fn query_zypper_search_with_executable(
    executable: &str,
    term: &str,
    limit: usize,
) -> Result<Vec<ZypperSearchResult>, String> {
    if term.trim().is_empty() || term.len() > 128 || term.chars().any(char::is_control) {
        return Err("termo de busca Zypper inválido".into());
    }
    let args = [
        "--no-color",
        "--non-interactive",
        "--no-cd",
        "--xmlout",
        "search",
        "--details",
        "--type",
        "package",
        term,
    ];
    let output = run_read_query(executable, &args, resolution_query_limits())
        .map_err(|error| format!("consulta zypper search falhou: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "zypper search saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout =
        String::from_utf8(output.stdout).map_err(|_| "zypper search não UTF-8".to_string())?;
    let document = roxmltree::Document::parse(&stdout)
        .map_err(|_| "XML zypper search inválido".to_string())?;
    let mut results = Vec::new();
    for node in document
        .descendants()
        .filter(|node| node.has_tag_name("solvable") && node.attribute("kind") == Some("package"))
    {
        if results.len() >= limit {
            break;
        }
        let Some(name) = node
            .attribute("name")
            .filter(|name| valid_package_name(name))
        else {
            continue;
        };
        results.push(ZypperSearchResult {
            name: name.into(),
            edition: node.attribute("edition").unwrap_or_default().into(),
            architecture: node.attribute("arch").unwrap_or_default().into(),
            repository: node.attribute("repository").unwrap_or_default().into(),
            summary: node.attribute("summary").unwrap_or_default().into(),
        });
    }
    Ok(results)
}

pub fn query_zypper_search(term: &str) -> Result<Vec<ZypperSearchResult>, String> {
    query_zypper_search_with_executable(ZYPPER, term, 50)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_parser_covers_sections_and_fingerprint() {
        let input = r#"<?xml version='1.0'?><stream><install-summary><to-install><solvable type="package" name="sl" edition="5.05-1" arch="x86_64" repository="repo-oss"/></to-install><to-remove><solvable type="package" name="old" edition="1-1" arch="x86_64" repository="@System"/></to-remove></install-summary></stream>"#;
        let (steps, fingerprint) = parse_simulation(input).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].action, "install");
        assert_eq!(steps[1].action, "remove");
        assert_eq!(fingerprint.len(), 64);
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
}
