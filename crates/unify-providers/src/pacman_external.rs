use crate::pacman::{
    query_local_package_with_executable, PacmanLifecycleConfig, PacmanStateVerification,
};
use crate::process::{run_inventory_query, run_read_query, QueryLimits};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

const BSDTAR: &str = "/usr/bin/bsdtar";
const PKGINFO_LIMIT: usize = 256 * 1024;
const SCRIPT_LIMIT: usize = 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const STAGED_NAME: &str = "staged-package.pkg.tar.zst";
const RESOLUTION_FORMAT: &str = "%n|%v|%s";

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ExternalPackageMetadata {
    pub name: String,
    pub version: String,
    pub architecture: String,
    pub description: Option<String>,
    pub upstream_url: Option<String>,
    pub licenses: Vec<String>,
    pub dependencies: Vec<String>,
    pub scriptlets: Vec<String>,
    pub installed_size: Option<u64>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ExternalPackageInspection {
    pub metadata: ExternalPackageMetadata,
    pub sha256: String,
    pub size_bytes: u64,
    pub resolution_lines: Vec<String>,
    pub resolution_fingerprint: String,
    pub signature_sha256: String,
}

pub fn is_external_package_plan(plan: &OperationPlan) -> bool {
    plan.effects
        .iter()
        .any(|effect| effect.kind == "pacman_external_package")
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn hex_digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut output, byte| {
        let _ = write!(output, "{byte:02x}");
        output
    })
}

fn sha256_reader(mut reader: impl Read) -> Result<(String, u64), String> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("leitura do pacote externo falhou: {error}"))?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > MAX_PACKAGE_BYTES {
            return Err("pacote externo excede o limite de 2 GiB".into());
        }
        hasher.update(&buffer[..count]);
    }
    Ok((hex_digest(&hasher.finalize()), total))
}

fn package_path_string(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err("pacote externo exige caminho absoluto".into());
    }
    path.to_str()
        .filter(|value| !value.contains('\0') && !value.contains('\n') && !value.contains('\r'))
        .map(str::to_string)
        .ok_or_else(|| "caminho do pacote externo deve ser UTF-8 sem controle".into())
}

fn validate_input_file(path: &Path) -> Result<(String, fs::Metadata), String> {
    let path_string = package_path_string(path)?;
    if !path_string.ends_with(".pkg.tar.zst") {
        return Err("somente pacotes Pacman .pkg.tar.zst são suportados nesta fatia".into());
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("pacote externo indisponível: {error}"))?;
    if metadata.file_type().is_symlink() {
        return Err("pacote externo não pode ser symlink".into());
    }
    if !metadata.file_type().is_file() {
        return Err("pacote externo deve ser arquivo regular".into());
    }
    if metadata.len() == 0 || metadata.len() > MAX_PACKAGE_BYTES {
        return Err("tamanho do pacote externo fora do limite suportado".into());
    }
    Ok((path_string, metadata))
}

pub fn parse_pkginfo(input: &str) -> Result<ExternalPackageMetadata, String> {
    let mut name = None;
    let mut version = None;
    let mut architecture = None;
    let mut description = None;
    let mut upstream_url = None;
    let mut licenses = Vec::new();
    let mut dependencies = Vec::new();
    let mut installed_size = None;
    for line in input.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "pkgname" => name = Some(value.to_string()),
            "pkgver" => version = Some(value.to_string()),
            "pkgdesc" => description = Some(value.to_string()),
            "url" => upstream_url = Some(value.to_string()),
            "arch" => architecture = Some(value.to_string()),
            "license" => licenses.push(value.to_string()),
            "depend" => dependencies.push(value.to_string()),
            "size" => installed_size = value.parse::<u64>().ok(),
            _ => {}
        }
    }
    let name = name.ok_or_else(|| ".PKGINFO sem pkgname".to_string())?;
    let version = version.ok_or_else(|| ".PKGINFO sem pkgver".to_string())?;
    let architecture = architecture.ok_or_else(|| ".PKGINFO sem arch".to_string())?;
    if name.is_empty()
        || name.len() > 128
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_' | '+' | '-'))
        || name.starts_with('-')
    {
        return Err("pkgname inválido ou inseguro".into());
    }
    if version.is_empty()
        || version.len() > 128
        || version.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("pkgver inválido".into());
    }
    if !matches!(architecture.as_str(), "x86_64" | "aarch64" | "any") {
        return Err(format!(
            "arquitetura de pacote não suportada: {architecture}"
        ));
    }
    dependencies.sort();
    dependencies.dedup();
    licenses.sort();
    licenses.dedup();
    Ok(ExternalPackageMetadata {
        name,
        version,
        architecture,
        description,
        upstream_url,
        licenses,
        dependencies,
        scriptlets: vec![],
        installed_size,
    })
}

pub fn parse_install_scriptlets(input: &str) -> Vec<String> {
    const NAMES: &[&str] = &[
        "pre_install",
        "post_install",
        "pre_upgrade",
        "post_upgrade",
        "pre_remove",
        "post_remove",
    ];
    let mut found = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim_start();
        for name in NAMES {
            if trimmed.starts_with(name)
                && trimmed[name.len()..].trim_start().starts_with('(')
                && !found.iter().any(|existing| existing == name)
            {
                found.push((*name).to_string());
            }
        }
    }
    found
}

fn validate_signature_file(package_path: &str) -> Result<(PathBuf, String), String> {
    let signature = PathBuf::from(format!("{package_path}.sig"));
    let metadata = fs::symlink_metadata(&signature)
        .map_err(|error| format!("assinatura destacada obrigatória indisponível: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err("assinatura destacada deve ser arquivo regular sem symlink".into());
    }
    if metadata.len() == 0 || metadata.len() > 1024 * 1024 {
        return Err("assinatura destacada fora do limite suportado".into());
    }
    let file = fs::File::open(&signature)
        .map_err(|error| format!("abertura da assinatura destacada falhou: {error}"))?;
    let (digest, size) = sha256_reader(file)?;
    if size != metadata.len() {
        return Err("assinatura destacada mudou durante a verificação".into());
    }
    Ok((signature, digest))
}

fn native_signature_output_is_trusted(stdout: &[u8], stderr: &[u8]) -> bool {
    let mut text = String::from_utf8_lossy(stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(stderr));
    text.contains("Good signature")
        && (text.contains("[full]") || text.contains("[ultimate]"))
        && !text.contains("[unknown]")
        && !text.contains("[expired]")
        && !text.contains("[revoked]")
        && !text.contains("WARNING:")
}

fn verify_native_signature(signature: &Path) -> Result<(), String> {
    let signature = signature
        .to_str()
        .ok_or_else(|| "caminho da assinatura não é UTF-8".to_string())?;
    let output = run_read_query(
        "/usr/bin/pacman-key",
        &["--verify", signature],
        QueryLimits {
            timeout: std::time::Duration::from_secs(20),
            stdout_limit: 256 * 1024,
            stderr_limit: 256 * 1024,
        },
    )
    .map_err(|error| format!("verificação nativa pacman-key falhou: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "assinatura não validada pelo chaveiro nativo pacman: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if !native_signature_output_is_trusted(&output.stdout, &output.stderr) {
        return Err(
            "assinatura existe, mas não tem validade full/ultimate no chaveiro nativo pacman"
                .into(),
        );
    }
    Ok(())
}

fn extract_archive_text(path: &str, member: &str, limit: usize) -> Result<Option<String>, String> {
    let output = run_read_query(
        BSDTAR,
        &["-xOf", path, member],
        QueryLimits {
            timeout: std::time::Duration::from_secs(20),
            stdout_limit: limit,
            stderr_limit: 256 * 1024,
        },
    )
    .map_err(|error| format!("inspeção read-only do pacote com bsdtar falhou: {error}"))?;
    if !output.status.success() {
        if member == ".INSTALL" && output.stdout.is_empty() {
            return Ok(None);
        }
        return Err(format!(
            "bsdtar não extraiu {member}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map(Some)
        .map_err(|_| format!("{member} não é UTF-8"))
}

fn host_architecture() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        other => other,
    }
}

fn executable_string(config: &PacmanLifecycleConfig) -> Result<&str, String> {
    config
        .executable
        .to_str()
        .filter(|value| Path::new(value).is_absolute())
        .ok_or_else(|| "executável Pacman deve ser caminho absoluto UTF-8".into())
}

fn query_external_resolution(
    executable: &str,
    package_path: &str,
) -> Result<(Vec<String>, String), String> {
    let output = run_inventory_query(
        executable,
        &[
            "--upgrade",
            "--print",
            "--print-format",
            RESOLUTION_FORMAT,
            "--noconfirm",
            "--noprogressbar",
            "--color",
            "never",
            package_path,
        ],
    )
    .map_err(|error| format!("simulação pacman -U --print falhou: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "pacman recusou a resolução do pacote externo antes da transação: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "resolução pacman -U não UTF-8".to_string())?;
    let lines: Vec<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    if lines.is_empty() {
        return Err(
            "resolução pacman -U vazia; pacote já está instalado na mesma versão ou é inválido"
                .into(),
        );
    }
    let canonical = lines.join("\n");
    Ok((lines, hex_digest(&Sha256::digest(canonical.as_bytes()))))
}

pub fn inspect_external_package(
    path: &Path,
    expected_sha256: &str,
    config: &PacmanLifecycleConfig,
) -> Result<ExternalPackageInspection, String> {
    let expected_sha256 = expected_sha256.to_ascii_lowercase();
    if !valid_digest(&expected_sha256) {
        return Err("digest SHA-256 esperado deve ter 64 hex".into());
    }
    let (path_string, metadata) = validate_input_file(path)?;
    let (signature_path, signature_sha256) = validate_signature_file(&path_string)?;
    let file =
        fs::File::open(path).map_err(|error| format!("abertura do pacote falhou: {error}"))?;
    let (sha256, size_bytes) = sha256_reader(file)?;
    if sha256 != expected_sha256 {
        return Err("digest do pacote não corresponde ao SHA-256 declarado pelo usuário".into());
    }
    if size_bytes != metadata.len() {
        return Err("tamanho do pacote mudou durante a verificação".into());
    }
    let pkginfo = extract_archive_text(&path_string, ".PKGINFO", PKGINFO_LIMIT)?
        .ok_or_else(|| ".PKGINFO ausente".to_string())?;
    let mut parsed = parse_pkginfo(&pkginfo)?;
    if let Some(script) = extract_archive_text(&path_string, ".INSTALL", SCRIPT_LIMIT)? {
        parsed.scriptlets = parse_install_scriptlets(&script);
    }
    if parsed.architecture != "any" && parsed.architecture != host_architecture() {
        return Err(format!(
            "pacote incompatível com a arquitetura do host: pacote {}, host {}",
            parsed.architecture,
            host_architecture()
        ));
    }
    verify_native_signature(&signature_path)?;
    let executable = executable_string(config)?;
    if query_local_package_with_executable(executable, &parsed.name)?
        .is_some_and(|local| local.version == parsed.version)
    {
        return Err(
            "pacote externo já está instalado na mesma versão; importação seria no-op".into(),
        );
    }
    let (resolution_lines, resolution_fingerprint) =
        query_external_resolution(executable, &path_string)?;
    let expected_target = format!("{}|{}|", parsed.name, parsed.version);
    if !resolution_lines
        .iter()
        .any(|line| line.starts_with(&expected_target))
    {
        return Err("resolução do pacman não contém o pacote externo esperado".into());
    }
    Ok(ExternalPackageInspection {
        metadata: parsed,
        sha256,
        size_bytes,
        resolution_lines,
        resolution_fingerprint,
        signature_sha256,
    })
}

fn validate_origin_url(origin_url: &str) -> Result<(), String> {
    if origin_url.len() > 2048
        || !origin_url.starts_with("https://")
        || origin_url.chars().any(char::is_whitespace)
        || origin_url.contains('@')
    {
        return Err("origem externa deve ser URL HTTPS explícita, sem userinfo/espaços".into());
    }
    Ok(())
}

pub fn build_external_package_plan(
    path: &Path,
    origin_url: &str,
    expected_sha256: &str,
    now: u64,
    config: &PacmanLifecycleConfig,
) -> Result<OperationPlan, String> {
    validate_origin_url(origin_url)?;
    if !config.supported_host {
        return Err("host não é Arch tradicional com Pacman suportado".into());
    }
    let inspection = inspect_external_package(path, expected_sha256, config)?;
    let mut target = Installation::new(
        ProviderId::Pacman,
        Scope::System,
        &inspection.metadata.name,
        &inspection.metadata.name,
    );
    target.version = Some(inspection.metadata.version.clone());
    target.architecture = Some(inspection.metadata.architecture.clone());
    target.origin = Some(origin_url.to_string());
    target.path = Some(path.to_path_buf());
    target.revision = Some(inspection.sha256.clone());
    target.display_name = inspection.metadata.description.clone();

    let local =
        query_local_package_with_executable(executable_string(config)?, &inspection.metadata.name)
            .map_err(|error| format!("estado local do pacote: {error}"))?;
    let mut effects = vec![
        PlannedEffect {
            kind: "pacman_external_package".into(),
            description: format!(
                "importar pacote local {} {} SHA-256 {} a partir da origem externa declarada {}",
                inspection.metadata.name, inspection.metadata.version, inspection.sha256, origin_url
            ),
            reversible: false,
        },
        PlannedEffect {
            kind: "pacman_external_signature".into(),
            description: format!(
                "assinatura destacada SHA-256 {} validada por `pacman-key --verify` contra o chaveiro nativo antes da transação",
                inspection.signature_sha256
            ),
            reversible: false,
        },
        PlannedEffect {
            kind: "pacman_external_trust".into(),
            description: "confiança vem da assinatura aceita pelo chaveiro nativo Pacman, do SHA-256 revisado pelo usuário e da origem HTTPS declarada; o Unify não comprova que a URL seja mantida pelo upstream".into(),
            reversible: false,
        },
        PlannedEffect {
            kind: "pacman_external_staged_copy".into(),
            description: "antes da mutação o serviço copia o arquivo verificado para staging root-owned e executa somente essa cópia, detectando substituição do arquivo original".into(),
            reversible: false,
        },
        PlannedEffect {
            kind: "pacman_external_resolution".into(),
            description: format!(
                "resolução nativa `pacman -U --print` fingerprint {} com alvos: {}",
                inspection.resolution_fingerprint,
                inspection.resolution_lines.join("; ")
            ),
            reversible: false,
        },
    ];
    if let Some(local) = local {
        effects.push(PlannedEffect {
            kind: "pacman_external_upgrade".into(),
            description: format!(
                "pacote já instalado na versão {}; a importação executa upgrade/downgrade nativo para {}",
                local.version, inspection.metadata.version
            ),
            reversible: false,
        });
    }
    effects.extend(
        inspection
            .metadata
            .dependencies
            .iter()
            .map(|dependency| PlannedEffect {
                kind: "pacman_external_direct_dependency".into(),
                description: dependency.clone(),
                reversible: false,
            }),
    );
    effects.extend(inspection.metadata.scriptlets.iter().map(|scriptlet| {
        PlannedEffect {
            kind: "pacman_package_scriptlet".into(),
            description: format!(
                "o gerenciador nativo executará a função de scriptlet `{scriptlet}` contida no pacote; o Unify apenas leu metadados e não executou esse conteúdo na inspeção"
            ),
            reversible: false,
        }
    }));
    if inspection.metadata.scriptlets.is_empty() {
        effects.push(PlannedEffect {
            kind: "pacman_package_scriptlet".into(),
            description: "nenhum scriptlet .INSTALL foi declarado no pacote inspecionado".into(),
            reversible: false,
        });
    }

    build_plan(PlanInput {
        action: OperationAction::Install,
        target,
        created_at: now,
        valid_for_secs: 600,
        to_version: Some(inspection.metadata.version.clone()),
        effects,
        preconditions: vec![
            PlanPrecondition {
                kind: "external_file_sha256".into(),
                description: format!(
                    "arquivo local deve continuar com SHA-256 {}",
                    inspection.sha256
                ),
            },
            PlanPrecondition {
                kind: "external_signature_sha256".into(),
                description: format!(
                    "assinatura destacada deve continuar com SHA-256 {}",
                    inspection.signature_sha256
                ),
            },
            PlanPrecondition {
                kind: "external_origin_user_confirmed".into(),
                description: format!(
                    "origem externa explícita revisada pelo usuário: {origin_url}"
                ),
            },
            PlanPrecondition {
                kind: "native_resolution_fingerprint".into(),
                description: format!(
                    "resolução nativa deve continuar {}",
                    inspection.resolution_fingerprint
                ),
            },
            PlanPrecondition {
                kind: "native_lock_preserved".into(),
                description: "locks nativos do Pacman são respeitados e nunca removidos pelo Unify"
                    .into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano externo inválido: {error:?}"))
}

fn plan_path(plan: &OperationPlan) -> Result<PathBuf, String> {
    let path = plan
        .target
        .path
        .clone()
        .ok_or_else(|| "plano externo sem caminho do pacote".to_string())?;
    if !path.is_absolute() {
        return Err("plano externo exige caminho absoluto".into());
    }
    Ok(path)
}

fn expected_resolution_fingerprint(plan: &OperationPlan) -> Result<String, String> {
    plan.effects
        .iter()
        .find(|effect| effect.kind == "pacman_external_resolution")
        .and_then(|effect| {
            effect
                .description
                .split("fingerprint ")
                .nth(1)
                .and_then(|rest| rest.split(' ').next())
                .map(str::to_string)
        })
        .filter(|value| valid_digest(value))
        .ok_or_else(|| "plano externo sem fingerprint de resolução válido".into())
}

fn expected_signature_digest(plan: &OperationPlan) -> Result<String, String> {
    plan.preconditions
        .iter()
        .find(|precondition| precondition.kind == "external_signature_sha256")
        .and_then(|precondition| precondition.description.rsplit(' ').next())
        .filter(|value| valid_digest(value))
        .map(str::to_string)
        .ok_or_else(|| "plano externo sem digest de assinatura válido".into())
}

pub fn validate_external_package_plan(
    plan: &OperationPlan,
    now: u64,
    config: &PacmanLifecycleConfig,
) -> Result<(), String> {
    if plan.action != OperationAction::Install {
        return Err("importação externa Pacman usa somente ação install".into());
    }
    if !is_external_package_plan(plan) {
        return Err("plano não é de pacote externo Pacman".into());
    }
    let path = plan_path(plan)?;
    let digest = plan
        .target
        .revision
        .clone()
        .ok_or_else(|| "plano externo sem digest SHA-256".to_string())?;
    let inspection = inspect_external_package(&path, &digest, config)?;
    if inspection.metadata.name != plan.target.native_id {
        return Err("plano obsoleto: pkgname do arquivo mudou".into());
    }
    if Some(&inspection.metadata.version) != plan.to_version.as_ref() {
        return Err("plano obsoleto: pkgver do arquivo mudou".into());
    }
    if inspection.resolution_fingerprint != expected_resolution_fingerprint(plan)? {
        return Err("plano obsoleto: resolução nativa mudou após o planejamento".into());
    }
    if inspection.signature_sha256 != expected_signature_digest(plan)? {
        return Err("plano obsoleto: assinatura destacada mudou após o planejamento".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    Ok(())
}

fn staged_signature_path(staged: &Path) -> PathBuf {
    PathBuf::from(format!("{}.sig", staged.display()))
}

fn copy_file_with_digest(source: &Path, destination: &Path, expected: &str) -> Result<(), String> {
    let mut input = fs::File::open(source)
        .map_err(|error| format!("abertura de {} falhou: {error}", source.display()))?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(destination)
        .map_err(|error| format!("criação de {} falhou: {error}", destination.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = input
            .read(&mut buffer)
            .map_err(|error| format!("leitura de {} falhou: {error}", source.display()))?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|error| format!("escrita de {} falhou: {error}", destination.display()))?;
        hasher.update(&buffer[..count]);
    }
    output
        .sync_all()
        .map_err(|error| format!("fsync de {} falhou: {error}", destination.display()))?;
    if hex_digest(&hasher.finalize()) != expected {
        let _ = fs::remove_file(destination);
        return Err(format!(
            "conteúdo copiado de {} diverge do digest planejado",
            source.display()
        ));
    }
    Ok(())
}

pub fn stage_external_package(
    plan: &OperationPlan,
    operation_id: &str,
    config: &PacmanLifecycleConfig,
) -> Result<PathBuf, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para staging".into());
    }
    let expected = plan
        .target
        .revision
        .clone()
        .filter(|value| valid_digest(value))
        .ok_or_else(|| "plano externo sem digest SHA-256 válido".to_string())?;
    let expected_signature = expected_signature_digest(plan)?;
    let source = plan_path(plan)?;
    let (source_string, source_metadata) = validate_input_file(&source)?;
    let (_, current_signature_digest) = validate_signature_file(&source_string)?;
    if current_signature_digest != expected_signature {
        return Err("assinatura externa foi substituída entre verificação e execução".into());
    }
    let file = fs::File::open(&source)
        .map_err(|error| format!("abertura do pacote externo falhou: {error}"))?;
    let (current_digest, current_size) = sha256_reader(file)?;
    if current_digest != expected || current_size != source_metadata.len() {
        return Err("arquivo externo foi substituído entre verificação e execução".into());
    }

    let directory = config.transaction_log_dir.join(operation_id);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("staging da transação falhou: {error}"))?;
    let mut permissions = fs::metadata(&directory)
        .map_err(|error| format!("metadados do staging falharam: {error}"))?
        .permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&directory, permissions)
        .map_err(|error| format!("permissões do staging falharam: {error}"))?;
    let staged = directory.join(STAGED_NAME);
    let staged_signature = staged_signature_path(&staged);
    if staged.exists() {
        let staged_file = fs::File::open(&staged)
            .map_err(|error| format!("staging existente ilegível: {error}"))?;
        let (staged_digest, _) = sha256_reader(staged_file)?;
        if staged_digest == expected {
            let signature_file = fs::File::open(&staged_signature)
                .map_err(|error| format!("assinatura staged existente ilegível: {error}"))?;
            let (signature_digest, _) = sha256_reader(signature_file)?;
            if signature_digest == expected_signature {
                return Ok(staged);
            }
        }
        return Err("staging existente diverge do digest planejado; reenvie operação nova".into());
    }

    let mut input = fs::File::open(&source)
        .map_err(|error| format!("abertura final do pacote externo falhou: {error}"))?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)
        .map_err(|error| format!("criação do pacote staged falhou: {error}"))?;
    let mut hasher = Sha256::new();
    let mut copied = 0u64;
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = input
            .read(&mut buffer)
            .map_err(|error| format!("leitura final do pacote externo falhou: {error}"))?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|error| format!("escrita do pacote staged falhou: {error}"))?;
        hasher.update(&buffer[..count]);
        copied = copied.saturating_add(count as u64);
    }
    output
        .sync_all()
        .map_err(|error| format!("fsync do pacote staged falhou: {error}"))?;
    let staged_digest = hex_digest(&hasher.finalize());
    if staged_digest != expected || copied != current_size {
        let _ = fs::remove_file(&staged);
        return Err("conteúdo copiado diverge do digest planejado; substituição detectada".into());
    }
    let staged_metadata = fs::symlink_metadata(&staged)
        .map_err(|error| format!("metadados do pacote staged falharam: {error}"))?;
    if staged_metadata.file_type().is_symlink() || staged_metadata.nlink() != 1 {
        return Err("staging final não é arquivo regular exclusivo".into());
    }
    let signature_source = PathBuf::from(format!("{source_string}.sig"));
    if let Err(error) =
        copy_file_with_digest(&signature_source, &staged_signature, &expected_signature)
    {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    Ok(staged)
}

pub fn verify_external_package_state(
    plan: &OperationPlan,
    config: &PacmanLifecycleConfig,
) -> Result<PacmanStateVerification, String> {
    let executable = executable_string(config)?;
    let local = query_local_package_with_executable(executable, &plan.target.native_id)?;
    match (local, plan.to_version.as_ref()) {
        (Some(local), Some(expected)) if local.version == *expected => {
            Ok(PacmanStateVerification::DesiredState)
        }
        (Some(local), Some(expected)) => Ok(PacmanStateVerification::UnexpectedState(format!(
            "instalado {}, esperado {expected}",
            local.version
        ))),
        (None, _) => Ok(PacmanStateVerification::Unchanged),
        (Some(local), None) => Ok(PacmanStateVerification::UnexpectedState(format!(
            "instalado {} sem versão planejada",
            local.version
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pkginfo_fields() {
        let parsed = parse_pkginfo(
            "pkgname = demo\npkgver = 1.0-1\npkgdesc = Demo\nurl = https://example.org\narch = x86_64\nlicense = MIT\ndepend = glibc\ndepend = zlib\nsize = 10\n",
        )
        .unwrap();
        assert_eq!(parsed.name, "demo");
        assert_eq!(parsed.version, "1.0-1");
        assert_eq!(parsed.licenses, ["MIT"]);
        assert_eq!(parsed.dependencies, ["glibc", "zlib"]);
        assert_eq!(parsed.installed_size, Some(10));
    }

    #[test]
    fn parses_scriptlet_functions_without_executing() {
        let parsed = parse_install_scriptlets(
            "pre_install() {\n echo no\n}\npost_upgrade() { :; }\nnot_a_hook() { :; }\n",
        );
        assert_eq!(parsed, ["pre_install", "post_upgrade"]);
    }

    #[test]
    fn rejects_unsafe_metadata() {
        assert!(parse_pkginfo("pkgname = ../x\npkgver = 1\narch = x86_64\n").is_err());
        assert!(parse_pkginfo("pkgname = x\npkgver = 1\narch = riscv64\n").is_err());
    }

    #[test]
    fn untrusted_good_signature_is_rejected() {
        assert!(!native_signature_output_is_trusted(
            b"",
            b"gpg: Good signature from \"Test\" [unknown]\ngpg: WARNING: This key is not certified with a trusted signature!\n"
        ));
        assert!(native_signature_output_is_trusted(
            b"",
            b"gpg: Good signature from \"Test\" [full]\n"
        ));
    }

    #[test]
    fn origin_requires_https_without_userinfo() {
        assert!(validate_origin_url("https://example.org/pkg.pkg.tar.zst").is_ok());
        assert!(validate_origin_url("http://example.org/pkg").is_err());
        assert!(validate_origin_url("https://user@example.org/pkg").is_err());
    }
}
