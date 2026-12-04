use crate::process::{run_native_transaction, TransactionOutput};
use anyhow::{bail, ensure, Context, Result};
use rustix::fs::{open, renameat, renameat_with, Mode, OFlags, RenameFlags, CWD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as FmtWrite,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::ffi::OsStrExt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
use unify_core::{
    fingerprint_installation, Installation, OperationAction, OperationPlan, PlanConfidence,
    PlanInput, PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

pub const APPIMAGE_USER_RESOURCE_PREFIX: &str = "appimage/user";
static UNIQUE_SUFFIX: AtomicU64 = AtomicU64::new(0);

fn unique_suffix() -> u64 {
    UNIQUE_SUFFIX.fetch_add(1, Ordering::Relaxed)
}

const MANAGED_ROOT_COMPONENTS: [&str; 3] = [".local", "share", "unify"];

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AppImageInspection {
    pub digest: String,
    pub architecture: String,
    pub size: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppImageOwnership {
    pub schema_version: u8,
    pub digest: String,
    #[serde(default)]
    pub app_key: Option<String>,
    #[serde(default)]
    pub origin_kind: Option<String>,
    pub origin_hex: String,
    pub architecture: String,
    pub owner_uid: u32,
    pub artifact: String,
    pub launcher: String,
    pub imported_at: u64,
    #[serde(default)]
    pub updated_at: Option<u64>,
    #[serde(default)]
    pub previous_digest: Option<String>,
    #[serde(default)]
    pub previous_artifact: Option<String>,
}

impl AppImageOwnership {
    pub fn app_key(&self) -> &str {
        self.app_key.as_deref().unwrap_or(&self.digest)
    }

    pub fn origin_kind(&self) -> &str {
        self.origin_kind.as_deref().unwrap_or("file")
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppImageMutationMarker {
    schema_version: u8,
    digest: String,
    #[serde(default)]
    target_digest: Option<String>,
    action: String,
    pid: u32,
    started_at: u64,
}

struct MutationMarkerGuard {
    path: PathBuf,
}

impl Drop for MutationMarkerGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn mutation_root(home: &Path) -> PathBuf {
    managed_root(home).join(".mutations")
}

fn begin_mutation_marker(
    home: &Path,
    digest: &str,
    target_digest: Option<&str>,
    action: &str,
    now: u64,
) -> Result<MutationMarkerGuard> {
    let root = mutation_root(home);
    fs::create_dir_all(&root)?;
    let pid = std::process::id();
    let path = root.join(format!("{digest}-{pid}.json"));
    let marker = AppImageMutationMarker {
        schema_version: 1,
        digest: digest.into(),
        target_digest: target_digest.map(str::to_string),
        action: action.into(),
        pid,
        started_at: now,
    };
    fs::write(&path, serde_json::to_string(&marker)?)?;
    File::open(&path)?.sync_all()?;
    sync_dir(&root);
    Ok(MutationMarkerGuard { path })
}

fn marker_process_active(pid: u32, digest: &str) -> bool {
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    cmdline
        .split(|byte| *byte == 0)
        .any(|part| part == digest.as_bytes())
        && cmdline
            .split(|byte| *byte == 0)
            .any(|part| part.ends_with(b"unify-appimage-helper"))
}

fn mutation_in_progress(home: &Path, digest: &str) -> Result<bool> {
    let root = mutation_root(home);
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with(digest) || !name.ends_with(".json") {
            continue;
        }
        let bytes = read_nofollow_file(&entry.path(), 64 * 1024)?;
        let Ok(marker) = serde_json::from_slice::<AppImageMutationMarker>(&bytes) else {
            continue;
        };
        if marker.schema_version == 1
            && marker.pid != std::process::id()
            && (marker.digest == digest || marker.target_digest.as_deref() == Some(digest))
            && marker_process_active(marker.pid, digest)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AppImageLifecycleConfig {
    pub helper: PathBuf,
    pub runuser: PathBuf,
    pub transaction_log_dir: PathBuf,
}

impl Default for AppImageLifecycleConfig {
    fn default() -> Self {
        Self {
            helper: PathBuf::from("/usr/bin/unify-appimage-helper"),
            runuser: PathBuf::from("/usr/sbin/runuser"),
            transaction_log_dir: PathBuf::from("/var/lib/unify/transactions"),
        }
    }
}

pub fn execute_appimage_transaction(
    plan: &OperationPlan,
    operation_id: &str,
    config: &AppImageLifecycleConfig,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, String> {
    if plan.target.source.scope != Scope::User {
        return Err("somente appimage/user é suportado".into());
    }
    let uid = plan
        .target
        .owner_uid
        .filter(|uid| *uid != 0)
        .ok_or_else(|| "appimage/user exige owner_uid não-root".to_string())?;
    let account = crate::flatpak::lookup_host_user_account(uid)?;
    let digest = &plan.target.native_id;
    validate_digest(digest).map_err(|error| error.to_string())?;
    let mut helper_args = match plan.action {
        OperationAction::Install => {
            let origin_hex = plan
                .target
                .origin
                .as_deref()
                .and_then(|value| value.strip_prefix("filehex:"))
                .ok_or_else(|| "origem hexadecimal ausente".to_string())?;
            decode_path_hex(origin_hex).map_err(|error| error.to_string())?;
            let architecture = plan
                .target
                .architecture
                .as_deref()
                .ok_or_else(|| "arquitetura ausente".to_string())?;
            vec![
                "import".to_string(),
                digest.clone(),
                origin_hex.to_string(),
                architecture.to_string(),
            ]
        }
        OperationAction::Remove => vec!["remove".to_string(), digest.clone()],
        OperationAction::Repair => {
            return Err("reparo AppImage permanece indisponível nesta revisão".into())
        }
        OperationAction::Update => {
            let new_digest = plan
                .to_version
                .as_deref()
                .ok_or_else(|| "atualização sem digest de destino".to_string())?;
            validate_digest(new_digest).map_err(|error| error.to_string())?;
            let encoded_origin = plan
                .target
                .origin
                .as_deref()
                .ok_or_else(|| "origem de atualização ausente".to_string())?;
            decode_update_source(encoded_origin).map_err(|error| error.to_string())?;
            vec![
                "update".to_string(),
                digest.clone(),
                new_digest.to_string(),
                encoded_origin.to_string(),
            ]
        }
    };
    if !config.helper.is_absolute() || !config.runuser.is_absolute() {
        return Err("helper/runuser devem ser caminhos absolutos".into());
    }
    let mut args = vec![
        "-u".to_string(),
        account.name,
        "--".to_string(),
        config.helper.to_string_lossy().into_owned(),
    ];
    args.append(&mut helper_args);
    fs::create_dir_all(&config.transaction_log_dir)
        .map_err(|error| format!("falha criando diretório de logs: {error}"))?;
    let log_path = config
        .transaction_log_dir
        .join(format!("{operation_id}.appimage.log"));
    let executable = config.runuser.to_string_lossy().into_owned();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_native_transaction(&executable, &refs, &log_path, on_provider_started)
        .map_err(|error| format!("{error:#}"))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ManagedState {
    Absent,
    Present(Box<AppImageOwnership>),
    Invalid(String),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AppImageStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ManagedInstallationDiagnosis {
    pub entries: usize,
    pub valid: usize,
    pub malformed: usize,
    pub missing_artifacts: usize,
    pub missing_launchers: usize,
}

pub fn diagnose_managed_installation(
    home: &Path,
    owner_uid: u32,
) -> Result<ManagedInstallationDiagnosis> {
    let root = managed_root(home);
    let mut diagnosis = ManagedInstallationDiagnosis {
        entries: 0,
        valid: 0,
        malformed: 0,
        missing_artifacts: 0,
        missing_launchers: 0,
    };
    let read_dir = match fs::read_dir(&root) {
        Ok(value) => value,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(diagnosis),
        Err(error) => return Err(error).with_context(|| format!("ler {}", root.display())),
    };
    for entry in read_dir {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if validate_digest(&name).is_err() || !entry.file_type()?.is_dir() {
            diagnosis.entries += 1;
            diagnosis.malformed += 1;
            continue;
        }
        diagnosis.entries += 1;
        match read_ownership(home, &name) {
            Ok(ManagedState::Present(ownership)) if ownership.owner_uid == owner_uid => {
                diagnosis.valid += 1;
                if !artifact_path(home, &name).is_file() {
                    diagnosis.missing_artifacts += 1;
                }
                if !launcher_path_for_key(home, ownership.app_key()).is_file() {
                    diagnosis.missing_launchers += 1;
                }
            }
            Ok(ManagedState::Present(_))
            | Ok(ManagedState::Absent)
            | Ok(ManagedState::Invalid(_)) => diagnosis.malformed += 1,
            Err(_) => diagnosis.malformed += 1,
        }
    }
    Ok(diagnosis)
}

pub fn appimage_user_resource_key(uid: u32) -> String {
    format!("{APPIMAGE_USER_RESOURCE_PREFIX}/{uid}")
}

pub fn encode_bytes_hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02x}").expect("escrever hex em String");
    }
    encoded
}

pub fn encode_path_hex(path: &Path) -> String {
    encode_bytes_hex(path.as_os_str().as_bytes())
}

pub fn decode_bytes_hex(encoded: &str, what: &str) -> Result<Vec<u8>> {
    ensure!(
        !encoded.is_empty() && encoded.len() % 2 == 0,
        "hex de {what} inválido"
    );
    ensure!(
        encoded.len() <= 16 * 1024,
        "{what} excede limite de codificação"
    );
    let mut bytes = Vec::with_capacity(encoded.len() / 2);
    for pair in encoded.as_bytes().chunks_exact(2) {
        let text = std::str::from_utf8(pair).expect("chunks hex ASCII");
        bytes
            .push(u8::from_str_radix(text, 16).with_context(|| format!("hex de {what} inválido"))?);
    }
    ensure!(!bytes.contains(&0), "{what} não pode conter NUL");
    Ok(bytes)
}

pub fn decode_path_hex(encoded: &str) -> Result<PathBuf> {
    let bytes = decode_bytes_hex(encoded, "caminho")?;
    ensure!(
        bytes.first() == Some(&b'/'),
        "caminho de AppImage deve ser absoluto"
    );
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

pub fn encode_url_hex(url: &str) -> Result<String> {
    validate_update_url(url)?;
    Ok(encode_bytes_hex(url.as_bytes()))
}

pub fn decode_url_hex(encoded: &str) -> Result<String> {
    let bytes = decode_bytes_hex(encoded, "url")?;
    let url = String::from_utf8(bytes).context("url deve ser UTF-8")?;
    validate_update_url(&url)?;
    Ok(url)
}

fn validate_update_url(url: &str) -> Result<()> {
    ensure!(url.starts_with("https://"), "atualização exige URL https");
    ensure!(url.len() <= 8192, "URL excede limite");
    ensure!(
        !url.chars().any(|c| c.is_control()),
        "URL não pode conter controles"
    );
    Ok(())
}

fn open_source(path: &Path) -> Result<File> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
    .with_context(|| format!("abrir AppImage {}", path.display()))?;
    let file = File::from(fd);
    ensure!(file.metadata()?.is_file(), "AppImage não é arquivo regular");
    Ok(file)
}

fn read_nofollow_file(path: &Path, max_bytes: usize) -> Result<Vec<u8>> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
    .with_context(|| format!("abrir {}", path.display()))?;
    let mut file = File::from(fd);
    ensure!(file.metadata()?.is_file(), "arquivo não é regular");
    let mut bytes = Vec::new();
    file.by_ref()
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= max_bytes,
        "arquivo excede limite de metadados"
    );
    Ok(bytes)
}

fn sha256_reader(reader: &mut impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            return Ok(format!("{:x}", hasher.finalize()));
        }
        hasher.update(&buffer[..count]);
    }
}

fn read_header(file: &mut File) -> Result<[u8; 64]> {
    let mut header = [0_u8; 64];
    let mut read = 0;
    while read < header.len() {
        match file.read(&mut header[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    ensure!(read >= 20, "arquivo pequeno demais para AppImage");
    ensure!(&header[..4] == b"\x7fELF", "arquivo não é ELF");
    ensure!(matches!(header[4], 1 | 2), "classe ELF inválida");
    ensure!(matches!(header[5], 1 | 2), "endianness ELF inválida");
    ensure!(header[6] == 1, "versão ELF inválida");
    ensure!(&header[8..10] == b"AI", "assinatura AppImage ausente");
    ensure!(matches!(header[10], 1 | 2), "tipo AppImage inválido");
    Ok(header)
}

fn elf_machine(header: &[u8; 64]) -> Result<u16> {
    let bytes = [header[18], header[19]];
    Ok(if header[5] == 1 {
        u16::from_le_bytes(bytes)
    } else {
        u16::from_be_bytes(bytes)
    })
}

fn architecture_name(machine: u16) -> Result<&'static str> {
    match machine {
        0x3e => Ok("x86_64"),
        0xb7 => Ok("aarch64"),
        other => bail!("arquitetura ELF não suportada: {other}"),
    }
}

pub fn inspect_appimage(path: &Path) -> Result<AppImageInspection> {
    let mut file = open_source(path)?;
    let header = read_header(&mut file)?;
    let architecture = architecture_name(elf_machine(&header)?)?.to_string();
    file.seek(SeekFrom::Start(0))?;
    let digest = sha256_reader(&mut file)?;
    let size = file.metadata()?.len();
    Ok(AppImageInspection {
        digest,
        architecture,
        size,
    })
}

pub fn managed_root(home: &Path) -> PathBuf {
    let mut root = home.to_path_buf();
    for component in MANAGED_ROOT_COMPONENTS {
        root.push(component);
    }
    root.push("appimages");
    root
}

pub fn managed_dir(home: &Path, digest: &str) -> PathBuf {
    managed_root(home).join(digest)
}

pub fn artifact_path(home: &Path, digest: &str) -> PathBuf {
    managed_dir(home, digest).join("artifact.AppImage")
}

pub fn ownership_path(home: &Path, digest: &str) -> PathBuf {
    managed_dir(home, digest).join("ownership.json")
}

pub fn desktop_id_for_key(app_key: &str) -> String {
    format!("unify-appimage-{}.desktop", &app_key[..16])
}

pub fn launcher_path_for_key(home: &Path, app_key: &str) -> PathBuf {
    home.join(".local/share/applications")
        .join(desktop_id_for_key(app_key))
}

pub fn launcher_path(home: &Path, digest: &str) -> PathBuf {
    launcher_path_for_key(home, digest)
}

pub fn validate_digest(digest: &str) -> Result<()> {
    ensure!(digest.len() == 64, "digest SHA-256 deve ter 64 hex");
    ensure!(
        digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "digest deve ser hex lowercase"
    );
    Ok(())
}

fn ownership_schema_consistent(ownership: &AppImageOwnership) -> bool {
    let key_valid = match ownership.app_key.as_deref() {
        Some(key) => validate_digest(key).is_ok(),
        None => ownership.schema_version == 1,
    };
    let origin_valid = match ownership.origin_kind.as_deref() {
        Some("file") => decode_path_hex(&ownership.origin_hex).is_ok(),
        Some("url") => decode_url_hex(&ownership.origin_hex).is_ok(),
        None if ownership.schema_version == 1 => decode_path_hex(&ownership.origin_hex).is_ok(),
        _ => false,
    };
    let backup_valid = match (&ownership.previous_digest, &ownership.previous_artifact) {
        (None, None) => ownership.schema_version == 1,
        (Some(previous), Some(_)) if ownership.schema_version == 2 => {
            validate_digest(previous).is_ok()
        }
        _ => false,
    };
    let update_time_valid = if ownership.schema_version == 2 {
        ownership.updated_at.is_some()
    } else {
        ownership.updated_at.is_none()
    };
    key_valid && origin_valid && backup_valid && update_time_valid
}

pub fn read_ownership(home: &Path, digest: &str) -> Result<ManagedState> {
    validate_digest(digest)?;
    let path = ownership_path(home, digest);
    let bytes = match read_nofollow_file(&path, 64 * 1024) {
        Ok(bytes) => bytes,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(ManagedState::Absent)
        }
        Err(error) => return Err(error).with_context(|| format!("ler {}", path.display())),
    };
    match serde_json::from_slice::<AppImageOwnership>(&bytes) {
        Ok(ownership)
            if matches!(ownership.schema_version, 1 | 2)
                && ownership.digest == digest
                && ownership_schema_consistent(&ownership) =>
        {
            Ok(ManagedState::Present(Box::new(ownership)))
        }
        Ok(_) => Ok(ManagedState::Invalid(
            "ownership com schema/digest divergente".into(),
        )),
        Err(error) => Ok(ManagedState::Invalid(format!(
            "ownership inválido: {error}"
        ))),
    }
}

fn hash_file(path: &Path) -> Result<String> {
    let mut file = open_source(path)?;
    sha256_reader(&mut file).with_context(|| format!("hash {}", path.display()))
}

fn launcher_is_owned_for(path: &Path, app_key: &str, digest: &str) -> Result<bool> {
    let bytes = match read_nofollow_file(path, 64 * 1024) {
        Ok(bytes) => bytes,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(false)
        }
        Err(error) => return Err(error),
    };
    let text = String::from_utf8_lossy(&bytes);
    if !text.lines().any(|line| line == "X-Unify-Managed=true")
        || !text
            .lines()
            .any(|line| line == format!("X-Unify-Managed-Digest={digest}"))
    {
        return Ok(false);
    }
    let app_key_line = format!("X-Unify-Managed-App-Key={app_key}");
    if text
        .lines()
        .any(|line| line.starts_with("X-Unify-Managed-App-Key="))
    {
        return Ok(text.lines().any(|line| line == app_key_line));
    }
    Ok(app_key == digest)
}

fn launcher_is_owned(path: &Path, digest: &str) -> Result<bool> {
    launcher_is_owned_for(path, digest, digest)
}

fn backup_artifact_path(home: &Path, digest: &str, previous: &str) -> PathBuf {
    managed_dir(home, digest)
        .join("backups")
        .join(format!("{previous}.AppImage"))
}

fn validate_backup(home: &Path, ownership: &AppImageOwnership) -> Result<()> {
    match (&ownership.previous_digest, &ownership.previous_artifact) {
        (None, None) => Ok(()),
        (Some(previous), Some(path)) => {
            validate_digest(previous)?;
            let expected = backup_artifact_path(home, &ownership.digest, previous);
            ensure!(
                path == &expected.to_string_lossy(),
                "backup aponta para caminho divergente"
            );
            ensure!(
                hash_file(&expected)? == *previous,
                "digest do backup diverge"
            );
            Ok(())
        }
        _ => bail!("metadados de backup incompletos"),
    }
}

pub fn verify_present(home: &Path, digest: &str) -> AppImageStateVerification {
    match mutation_in_progress(home, digest) {
        Ok(true) => {
            return AppImageStateVerification::Inconclusive(
                "mutação gerenciada em andamento".into(),
            )
        }
        Ok(false) => {}
        Err(error) => {
            return AppImageStateVerification::Inconclusive(format!(
                "estado de mutação ilegível: {error}"
            ))
        }
    }
    match fs::symlink_metadata(managed_dir(home, digest)) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            return AppImageStateVerification::UnexpectedState(
                "caminho gerenciado não é diretório real".into(),
            )
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return AppImageStateVerification::Inconclusive(format!(
                "diretório gerenciado ilegível: {error}"
            ))
        }
    }
    let ownership = match read_ownership(home, digest) {
        Ok(ManagedState::Present(ownership)) => ownership,
        Ok(ManagedState::Absent) => return AppImageStateVerification::Unchanged,
        Ok(ManagedState::Invalid(detail)) => {
            return AppImageStateVerification::UnexpectedState(detail)
        }
        Err(error) => {
            return AppImageStateVerification::Inconclusive(format!("ownership ilegível: {error}"))
        }
    };
    if ownership.owner_uid == 0 {
        return AppImageStateVerification::UnexpectedState("owner uid inválido".into());
    }
    let expected_launcher = launcher_path_for_key(home, ownership.app_key());
    if ownership.artifact != artifact_path(home, digest).to_string_lossy()
        || ownership.launcher != expected_launcher.to_string_lossy()
    {
        return AppImageStateVerification::UnexpectedState(
            "ownership aponta para caminhos divergentes".into(),
        );
    }
    if let Err(error) = validate_backup(home, &ownership) {
        return AppImageStateVerification::UnexpectedState(format!("backup inválido: {error:#}"));
    }
    match hash_file(&artifact_path(home, digest)) {
        Ok(actual) if actual == digest => {}
        Ok(_) => {
            return AppImageStateVerification::UnexpectedState("digest do artifact diverge".into())
        }
        Err(error) => {
            return AppImageStateVerification::Inconclusive(format!("artifact ilegível: {error}"))
        }
    }
    let launcher = expected_launcher;
    match launcher_is_owned_for(&launcher, ownership.app_key(), digest) {
        Ok(true) => AppImageStateVerification::DesiredState,
        Ok(false) if !launcher.exists() => {
            AppImageStateVerification::UnexpectedState("launcher ausente".into())
        }
        Ok(false) => {
            AppImageStateVerification::UnexpectedState("launcher não pertence ao digest".into())
        }
        Err(error) => {
            AppImageStateVerification::Inconclusive(format!("launcher ilegível: {error}"))
        }
    }
}

fn verify_absent_for_launcher(
    home: &Path,
    digest: &str,
    launcher: &Path,
) -> AppImageStateVerification {
    match mutation_in_progress(home, digest) {
        Ok(true) => {
            return AppImageStateVerification::Inconclusive(
                "mutação gerenciada em andamento".into(),
            )
        }
        Ok(false) => {}
        Err(error) => {
            return AppImageStateVerification::Inconclusive(format!(
                "estado de mutação ilegível: {error}"
            ))
        }
    }
    let managed = managed_dir(home, digest);
    if let Ok(metadata) = fs::symlink_metadata(&managed) {
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return AppImageStateVerification::UnexpectedState(
                "caminho gerenciado não é diretório real".into(),
            );
        }
        return match verify_present(home, digest) {
            AppImageStateVerification::DesiredState => AppImageStateVerification::Unchanged,
            AppImageStateVerification::Inconclusive(detail) => {
                AppImageStateVerification::Inconclusive(detail)
            }
            _ => AppImageStateVerification::UnexpectedState(
                "diretório gerenciado parcial ou divergente ainda existe".into(),
            ),
        };
    }
    match read_nofollow_file(launcher, 64 * 1024) {
        Ok(_) => {
            AppImageStateVerification::UnexpectedState("launcher gerenciado ainda existe".into())
        }
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            AppImageStateVerification::DesiredState
        }
        Err(error) => {
            AppImageStateVerification::Inconclusive(format!("launcher ilegível: {error:#}"))
        }
    }
}

pub fn verify_absent(home: &Path, digest: &str) -> AppImageStateVerification {
    let launcher = launcher_path(home, digest);
    verify_absent_for_launcher(home, digest, &launcher)
}

fn copy_verified_source(source: &Path, destination: &Path, expected: &str) -> Result<()> {
    let mut input = open_source(source)?;
    let header = read_header(&mut input)?;
    architecture_name(elf_machine(&header)?)?;
    input.seek(SeekFrom::Start(0))?;
    let first = sha256_reader(&mut input)?;
    ensure!(first == expected, "arquivo substituído antes da importação");
    input.seek(SeekFrom::Start(0))?;
    let mode = input.metadata()?.permissions().mode() & 0o777;
    let mut output = File::create(destination)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    fs::set_permissions(destination, fs::Permissions::from_mode(mode))?;
    drop(output);
    let copied = hash_file(destination)?;
    ensure!(copied == expected, "digest do artifact copiado diverge");
    Ok(())
}

fn sync_dir(path: &Path) {
    if let Ok(dir) = File::open(path) {
        let _ = dir.sync_all();
    }
}

fn rename_noreplace(from: &Path, to: &Path) -> Result<()> {
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)
        .map_err(io::Error::from)
        .with_context(|| format!("renomear {} para {}", from.display(), to.display()))
}

fn launcher_content(app_key: &str, digest: &str, artifact: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Unify AppImage {}\nExec={}\nTerminal=false\nX-Unify-Managed=true\nX-Unify-Managed-App-Key={}\nX-Unify-Managed-Digest={}\n",
        &app_key[..12],
        artifact.display(),
        app_key,
        digest
    )
}

fn write_launcher_temp(
    home: &Path,
    app_key: &str,
    digest: &str,
    artifact: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let launcher = launcher_path_for_key(home, app_key);
    let parent = launcher.parent().expect("launcher tem parent");
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".unify-appimage-{}-{}-{}",
        &app_key[..16],
        std::process::id(),
        unique_suffix()
    ));
    fs::write(&tmp, launcher_content(app_key, digest, artifact))?;
    let file = File::open(&tmp)?;
    file.sync_all()?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644))?;
    Ok((launcher, tmp))
}

fn write_launcher(home: &Path, app_key: &str, digest: &str, artifact: &Path) -> Result<PathBuf> {
    let launcher = launcher_path_for_key(home, app_key);
    if launcher.exists() {
        ensure!(
            launcher_is_owned_for(&launcher, app_key, digest)?,
            "launcher existente não pertence a esta instalação"
        );
    }
    let (launcher, tmp) = write_launcher_temp(home, app_key, digest, artifact)?;
    rename_noreplace(&tmp, &launcher).or_else(|error| {
        if launcher_is_owned_for(&launcher, app_key, digest).unwrap_or(false) {
            fs::remove_file(&tmp).ok();
            Ok(())
        } else {
            Err(error)
        }
    })?;
    sync_dir(launcher.parent().expect("launcher tem parent"));
    Ok(launcher)
}

fn replace_owned_launcher(
    home: &Path,
    app_key: &str,
    previous_digest: &str,
    digest: &str,
    artifact: &Path,
) -> Result<PathBuf> {
    let launcher = launcher_path_for_key(home, app_key);
    ensure!(
        launcher_is_owned_for(&launcher, app_key, previous_digest)?,
        "launcher atual não pertence à linhagem gerenciada"
    );
    let (launcher, tmp) = write_launcher_temp(home, app_key, digest, artifact)?;
    let result = renameat(CWD, &tmp, CWD, &launcher)
        .map_err(io::Error::from)
        .with_context(|| format!("substituir launcher {}", launcher.display()));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    sync_dir(launcher.parent().expect("launcher tem parent"));
    Ok(launcher)
}

pub fn import_appimage(
    home: &Path,
    source: &Path,
    expected_digest: &str,
    architecture: &str,
    owner_uid: u32,
    now: u64,
) -> Result<()> {
    validate_digest(expected_digest)?;
    ensure!(source.is_absolute(), "origem deve ser absoluta");
    let _mutation_marker = begin_mutation_marker(home, expected_digest, None, "import", now)?;
    let inspection = inspect_appimage(source)?;
    ensure!(
        inspection.digest == expected_digest,
        "arquivo substituído antes da importação"
    );
    ensure!(
        inspection.architecture == architecture,
        "arquitetura diverge do plano"
    );
    let final_dir = managed_dir(home, expected_digest);
    if final_dir.exists() {
        ensure!(
            verify_present(home, expected_digest) == AppImageStateVerification::DesiredState,
            "instalação existente diverge"
        );
        return Ok(());
    }
    let root = managed_root(home);
    fs::create_dir_all(&root)?;
    let staging = root.join(format!(
        ".staging-{expected_digest}-{}-{}",
        std::process::id(),
        unique_suffix()
    ));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir(&staging)?;
    let result = (|| -> Result<()> {
        let launcher = launcher_path(home, expected_digest);
        if launcher.exists() {
            ensure!(
                launcher_is_owned(&launcher, expected_digest)?,
                "launcher existente não pertence a esta instalação"
            );
        }
        let staged_artifact = staging.join("artifact.AppImage");
        copy_verified_source(source, &staged_artifact, expected_digest)?;
        let artifact = artifact_path(home, expected_digest);
        let launcher = launcher_path(home, expected_digest);
        let ownership = AppImageOwnership {
            schema_version: 1,
            digest: expected_digest.into(),
            app_key: None,
            origin_kind: None,
            origin_hex: encode_path_hex(source),
            architecture: architecture.into(),
            owner_uid,
            artifact: artifact.to_string_lossy().into_owned(),
            launcher: launcher.to_string_lossy().into_owned(),
            imported_at: now,
            updated_at: None,
            previous_digest: None,
            previous_artifact: None,
        };
        fs::write(
            staging.join("ownership.json"),
            serde_json::to_string_pretty(&ownership)?,
        )?;
        File::open(staging.join("ownership.json"))?.sync_all()?;
        sync_dir(&staging);
        rename_noreplace(&staging, &final_dir).or_else(|error| {
            for _ in 0..40 {
                if verify_present(home, expected_digest) == AppImageStateVerification::DesiredState
                {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error)
        })?;
        sync_dir(&root);
        write_launcher(home, expected_digest, expected_digest, &artifact)?;
        drop(_mutation_marker);
        ensure!(
            verify_present(home, expected_digest) == AppImageStateVerification::DesiredState,
            "verificação final da importação falhou"
        );
        Ok(())
    })();
    if result.is_err() && staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AppImageUpdateSource {
    File(PathBuf),
    Url(String),
}

pub fn encode_update_source(source: &AppImageUpdateSource) -> Result<String> {
    match source {
        AppImageUpdateSource::File(path) => {
            ensure!(
                path.is_absolute(),
                "origem de atualização deve ser absoluta"
            );
            Ok(format!("filehex:{}", encode_path_hex(path)))
        }
        AppImageUpdateSource::Url(url) => Ok(format!("urlhex:{}", encode_url_hex(url)?)),
    }
}

pub fn decode_update_source(encoded: &str) -> Result<AppImageUpdateSource> {
    if let Some(hex) = encoded.strip_prefix("filehex:") {
        return Ok(AppImageUpdateSource::File(decode_path_hex(hex)?));
    }
    if let Some(hex) = encoded.strip_prefix("urlhex:") {
        return Ok(AppImageUpdateSource::Url(decode_url_hex(hex)?));
    }
    bail!("origem de atualização deve ser filehex: ou urlhex:")
}

pub fn remove_appimage(home: &Path, digest: &str, owner_uid: u32) -> Result<()> {
    validate_digest(digest)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let _mutation_marker = begin_mutation_marker(home, digest, None, "remove", now)?;
    let ownership = match read_ownership(home, digest)? {
        ManagedState::Present(ownership) => ownership,
        ManagedState::Absent => {
            ensure!(
                verify_absent(home, digest) == AppImageStateVerification::DesiredState,
                "estado ausente inconsistente"
            );
            return Ok(());
        }
        ManagedState::Invalid(detail) => bail!("ownership inválido: {detail}"),
    };
    ensure!(
        ownership.owner_uid == owner_uid,
        "ownership pertence a outro UID"
    );
    ensure!(
        hash_file(&artifact_path(home, digest))? == digest,
        "artifact foi alterado externamente; reconcile antes de remover"
    );
    validate_backup(home, &ownership)?;
    let dir = managed_dir(home, digest);
    let metadata = fs::symlink_metadata(&dir)?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "diretório gerenciado não é diretório real"
    );
    let entries = fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    let backup_entries = ownership.previous_digest.is_some() as usize;
    ensure!(
        entries.len() == 2 + backup_entries
            && entries.iter().any(|n| n == "artifact.AppImage")
            && entries.iter().any(|n| n == "ownership.json")
            && (backup_entries == 0 || entries.iter().any(|n| n == "backups")),
        "diretório gerenciado contém arquivos externos; preserve e reconcile"
    );
    let launcher = PathBuf::from(&ownership.launcher);
    if launcher.exists() {
        ensure!(
            launcher_is_owned_for(&launcher, ownership.app_key(), digest)?,
            "launcher não pertence a esta instalação; não será removido"
        );
        fs::remove_file(&launcher)?;
        sync_dir(launcher.parent().expect("launcher tem parent"));
    }
    fs::remove_file(dir.join("artifact.AppImage"))?;
    fs::remove_file(dir.join("ownership.json"))?;
    if let Some(previous) = &ownership.previous_digest {
        fs::remove_file(backup_artifact_path(home, digest, previous))?;
        fs::remove_dir(dir.join("backups"))?;
    }
    fs::remove_dir(&dir)?;
    sync_dir(&managed_root(home));
    drop(_mutation_marker);
    ensure!(
        verify_absent_for_launcher(home, digest, &launcher)
            == AppImageStateVerification::DesiredState,
        "verificação final da remoção falhou"
    );
    Ok(())
}

fn download_verified_url(url: &str, destination: &Path, expected: &str) -> Result<()> {
    let curl = Path::new("/usr/bin/curl");
    ensure!(
        curl.is_file(),
        "/usr/bin/curl ausente para baixar atualização"
    );
    let status = Command::new(curl)
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--output",
        ])
        .arg(destination)
        .arg(url)
        .stdin(Stdio::null())
        .status()
        .context("executar curl para download da atualização")?;
    ensure!(status.success(), "download da atualização falhou: {status}");
    let downloaded = inspect_appimage(destination)?;
    ensure!(
        downloaded.digest == expected,
        "artifact baixado incompleto ou divergente do digest planejado"
    );
    Ok(())
}

fn copy_backup_artifact(source: &Path, destination: &Path, expected: &str) -> Result<()> {
    ensure!(
        hash_file(source)? == expected,
        "artifact atual diverge antes de virar backup"
    );
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, destination)?;
    let mode = source.metadata()?.permissions().mode() & 0o777;
    fs::set_permissions(destination, fs::Permissions::from_mode(mode))?;
    File::open(destination)?.sync_all()?;
    ensure!(
        hash_file(destination)? == expected,
        "backup copiado diverge do artifact atual"
    );
    Ok(())
}

fn ensure_managed_dir_exact(
    home: &Path,
    digest: &str,
    ownership: &AppImageOwnership,
) -> Result<()> {
    let dir = managed_dir(home, digest);
    let metadata = fs::symlink_metadata(&dir)?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "diretório gerenciado não é diretório real"
    );
    let entries = fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    let has_backup = ownership.previous_digest.is_some();
    ensure!(
        entries.len() == if has_backup { 3 } else { 2 }
            && entries.iter().any(|n| n == "artifact.AppImage")
            && entries.iter().any(|n| n == "ownership.json")
            && (!has_backup || entries.iter().any(|n| n == "backups")),
        "diretório gerenciado contém arquivos externos; preserve e reconcile"
    );
    if let Some(previous) = &ownership.previous_digest {
        let backup_dir = dir.join("backups");
        let backup_entries = fs::read_dir(&backup_dir)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect::<Vec<_>>();
        ensure!(
            backup_entries.len() == 1
                && backup_entries
                    .iter()
                    .any(|n| n == &std::ffi::OsString::from(format!("{previous}.AppImage"))),
            "diretório de backup contém arquivos externos; preserve e reconcile"
        );
    }
    Ok(())
}

fn remove_managed_dir_exact(
    home: &Path,
    digest: &str,
    ownership: &AppImageOwnership,
) -> Result<()> {
    ensure_managed_dir_exact(home, digest, ownership)?;
    let dir = managed_dir(home, digest);
    fs::remove_file(dir.join("artifact.AppImage"))?;
    fs::remove_file(dir.join("ownership.json"))?;
    if let Some(previous) = &ownership.previous_digest {
        fs::remove_file(backup_artifact_path(home, digest, previous))?;
        fs::remove_dir(dir.join("backups"))?;
    }
    fs::remove_dir(&dir)?;
    sync_dir(&managed_root(home));
    Ok(())
}

pub fn update_appimage(
    home: &Path,
    current_digest: &str,
    new_digest: &str,
    encoded_source: &str,
    owner_uid: u32,
    now: u64,
) -> Result<()> {
    validate_digest(current_digest)?;
    validate_digest(new_digest)?;
    ensure!(
        current_digest != new_digest,
        "digest da atualização é o mesmo"
    );
    let _mutation_marker =
        begin_mutation_marker(home, current_digest, Some(new_digest), "update", now)?;
    let ownership = match read_ownership(home, current_digest)? {
        ManagedState::Present(ownership) => ownership,
        ManagedState::Absent => {
            ensure!(
                verify_present(home, new_digest) == AppImageStateVerification::DesiredState,
                "versão atual ausente e atualização não está instalada"
            );
            return Ok(());
        }
        ManagedState::Invalid(detail) => bail!("ownership inválido: {detail}"),
    };
    ensure!(
        ownership.owner_uid == owner_uid,
        "ownership pertence a outro UID"
    );
    ensure!(
        verify_present(home, current_digest) == AppImageStateVerification::DesiredState,
        "instalação atual diverge"
    );
    ensure_managed_dir_exact(home, current_digest, &ownership)?;
    ensure!(
        verify_present(home, new_digest) != AppImageStateVerification::DesiredState,
        "digest de destino já está instalado"
    );
    let source = decode_update_source(encoded_source)?;
    let root = managed_root(home);
    fs::create_dir_all(&root)?;
    let staging = root.join(format!(
        ".update-{current_digest}-{new_digest}-{}-{}",
        std::process::id(),
        unique_suffix()
    ));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir(&staging)?;
    let result = (|| -> Result<()> {
        let staged_artifact = staging.join("artifact.AppImage");
        match &source {
            AppImageUpdateSource::File(path) => {
                copy_verified_source(path, &staged_artifact, new_digest)?;
            }
            AppImageUpdateSource::Url(url) => {
                download_verified_url(url, &staged_artifact, new_digest)?;
                let mode = 0o755;
                fs::set_permissions(&staged_artifact, fs::Permissions::from_mode(mode))?;
            }
        }
        let inspection = inspect_appimage(&staged_artifact)?;
        ensure!(
            inspection.digest == new_digest,
            "artifact de atualização diverge"
        );
        ensure!(
            inspection.architecture == ownership.architecture,
            "arquitetura da atualização diverge da instalação"
        );
        let backup_dir = staging.join("backups");
        fs::create_dir(&backup_dir)?;
        let staged_backup = backup_dir.join(format!("{current_digest}.AppImage"));
        copy_backup_artifact(
            &artifact_path(home, current_digest),
            &staged_backup,
            current_digest,
        )?;
        let app_key = ownership.app_key().to_string();
        let final_artifact = artifact_path(home, new_digest);
        let final_backup = backup_artifact_path(home, new_digest, current_digest);
        let launcher = launcher_path_for_key(home, &app_key);
        let (origin_kind, origin_hex) = match &source {
            AppImageUpdateSource::File(path) => ("file", encode_path_hex(path)),
            AppImageUpdateSource::Url(url) => ("url", encode_url_hex(url)?),
        };
        let new_ownership = AppImageOwnership {
            schema_version: 2,
            digest: new_digest.into(),
            app_key: Some(app_key.clone()),
            origin_kind: Some(origin_kind.into()),
            origin_hex,
            architecture: ownership.architecture.clone(),
            owner_uid,
            artifact: final_artifact.to_string_lossy().into_owned(),
            launcher: launcher.to_string_lossy().into_owned(),
            imported_at: ownership.imported_at,
            updated_at: Some(now),
            previous_digest: Some(current_digest.into()),
            previous_artifact: Some(final_backup.to_string_lossy().into_owned()),
        };
        fs::write(
            staging.join("ownership.json"),
            serde_json::to_string_pretty(&new_ownership)?,
        )?;
        File::open(staging.join("ownership.json"))?.sync_all()?;
        sync_dir(&staging);
        rename_noreplace(&staging, &managed_dir(home, new_digest))?;
        sync_dir(&root);
        replace_owned_launcher(home, &app_key, current_digest, new_digest, &final_artifact)?;
        remove_managed_dir_exact(home, current_digest, &ownership)?;
        drop(_mutation_marker);
        ensure!(
            verify_present(home, new_digest) == AppImageStateVerification::DesiredState,
            "verificação final da atualização falhou"
        );
        ensure!(
            !managed_dir(home, current_digest).exists(),
            "versão anterior não foi retirada do caminho ativo"
        );
        Ok(())
    })();
    if result.is_err() && staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn effect(kind: &str, description: String) -> PlannedEffect {
    PlannedEffect {
        kind: kind.into(),
        description,
        reversible: false,
    }
}

fn precondition(kind: &str, description: String) -> PlanPrecondition {
    PlanPrecondition {
        kind: kind.into(),
        description,
    }
}

fn encode_ownership_origin(ownership: &AppImageOwnership) -> String {
    match ownership.origin_kind() {
        "file" => format!("filehex:{}", ownership.origin_hex),
        "url" => format!("urlhex:{}", ownership.origin_hex),
        other => format!("{other}hex:{}", ownership.origin_hex),
    }
}

pub fn appimage_target_for_key(
    digest: &str,
    app_key: &str,
    encoded_origin: &str,
    architecture: &str,
    owner_uid: u32,
    revision: Option<String>,
) -> Result<Installation> {
    validate_digest(digest)?;
    validate_digest(app_key)?;
    let locator = format!("managed/{digest}");
    let mut target = Installation::new(ProviderId::AppImage, Scope::User, digest, &locator);
    target.origin = Some(encoded_origin.into());
    target.architecture = Some(architecture.into());
    target.owner_uid = Some(owner_uid);
    target.revision = revision;
    target.desktop_entry_id = Some(desktop_id_for_key(app_key));
    Ok(target)
}

pub fn appimage_target(
    digest: &str,
    origin_hex: &str,
    architecture: &str,
    owner_uid: u32,
    revision: Option<String>,
) -> Result<Installation> {
    appimage_target_for_key(
        digest,
        digest,
        &format!("filehex:{origin_hex}"),
        architecture,
        owner_uid,
        revision,
    )
}

pub fn build_import_plan(source: &Path, owner_uid: u32, now: u64) -> Result<OperationPlan> {
    let inspection = inspect_appimage(source)?;
    let origin_hex = encode_path_hex(source);
    let target = appimage_target(
        &inspection.digest,
        &origin_hex,
        &inspection.architecture,
        owner_uid,
        None,
    )?;
    let effects = vec![
        effect(
            "appimage_import",
            format!(
                "Importar cópia byte a byte SHA-256 {} sem executar o arquivo",
                inspection.digest
            ),
        ),
        effect(
            "appimage_owned_launcher",
            "Criar somente launcher marcado como pertencente à instalação gerenciada".into(),
        ),
        effect(
            "appimage_source_preserved",
            "Preservar o arquivo de origem e todos os dados pessoais".into(),
        ),
    ];
    let preconditions = vec![
        precondition(
            "appimage_digest",
            format!(
                "Origem revalidada com SHA-256 {} antes e durante a importação",
                inspection.digest
            ),
        ),
        precondition(
            "appimage_no_execute",
            "Nenhuma execução da AppImage ocorre na descoberta, importação ou verificação".into(),
        ),
    ];
    unify_core::build_plan(PlanInput {
        action: OperationAction::Install,
        target,
        created_at: now,
        valid_for_secs: 300,
        to_version: Some(inspection.digest),
        effects,
        preconditions,
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| anyhow::anyhow!("plano inválido: {error:?}"))
}

pub fn build_remove_plan(
    home: &Path,
    digest: &str,
    owner_uid: u32,
    now: u64,
) -> Result<OperationPlan> {
    validate_digest(digest)?;
    let ownership = match read_ownership(home, digest)? {
        ManagedState::Present(ownership) => ownership,
        ManagedState::Absent => bail!("AppImage gerenciada ausente"),
        ManagedState::Invalid(detail) => bail!("ownership inválido: {detail}"),
    };
    ensure!(
        ownership.owner_uid == owner_uid,
        "instalação pertence a outro UID"
    );
    ensure!(
        hash_file(&artifact_path(home, digest))? == digest,
        "artifact diverge do digest registrado"
    );
    let target = appimage_target_for_key(
        digest,
        ownership.app_key(),
        &encode_ownership_origin(&ownership),
        &ownership.architecture,
        owner_uid,
        Some(digest.into()),
    )?;
    let effects = vec![
        effect(
            "appimage_remove_managed",
            format!("Remover artifact e ownership gerenciados do digest {digest}"),
        ),
        effect(
            "appimage_remove_owned_launcher",
            "Remover somente launcher comprovadamente pertencente à instalação".into(),
        ),
        effect(
            "appimage_user_data_preserved",
            "Preservar dados pessoais, origem importada e arquivos não gerenciados".into(),
        ),
    ];
    let preconditions = vec![precondition(
        "appimage_ownership",
        "ownership/digest/launcher são verificados antes de remover".into(),
    )];
    unify_core::build_plan(PlanInput {
        action: OperationAction::Remove,
        target,
        created_at: now,
        valid_for_secs: 300,
        to_version: None,
        effects,
        preconditions,
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| anyhow::anyhow!("plano inválido: {error:?}"))
}

pub fn build_update_plan(
    home: &Path,
    current_digest: &str,
    source: &AppImageUpdateSource,
    new_digest: &str,
    owner_uid: u32,
    now: u64,
) -> Result<OperationPlan> {
    validate_digest(current_digest)?;
    validate_digest(new_digest)?;
    ensure!(
        current_digest != new_digest,
        "digest da atualização é o mesmo"
    );
    let ownership = match read_ownership(home, current_digest)? {
        ManagedState::Present(ownership) => ownership,
        ManagedState::Absent => bail!("AppImage gerenciada atual ausente"),
        ManagedState::Invalid(detail) => bail!("ownership inválido: {detail}"),
    };
    ensure!(
        ownership.owner_uid == owner_uid,
        "instalação pertence a outro UID"
    );
    validate_backup(home, &ownership)?;
    ensure!(
        hash_file(&artifact_path(home, current_digest))? == current_digest,
        "artifact atual diverge do digest registrado"
    );
    ensure_managed_dir_exact(home, current_digest, &ownership)?;
    if let AppImageUpdateSource::File(path) = source {
        let inspection = inspect_appimage(path)?;
        ensure!(
            inspection.digest == new_digest,
            "arquivo local de atualização não corresponde ao digest informado"
        );
        ensure!(
            inspection.architecture == ownership.architecture,
            "arquitetura da atualização diverge da instalação"
        );
    }
    ensure!(
        verify_present(home, new_digest) != AppImageStateVerification::DesiredState,
        "digest de destino já está instalado"
    );
    let encoded_source = encode_update_source(source)?;
    let target = appimage_target_for_key(
        current_digest,
        ownership.app_key(),
        &encoded_source,
        &ownership.architecture,
        owner_uid,
        Some(current_digest.into()),
    )?;
    let source_description = match source {
        AppImageUpdateSource::File(path) => format!("arquivo local {}", path.display()),
        AppImageUpdateSource::Url(url) => format!("URL HTTPS {url}"),
    };
    let effects = vec![
        effect(
            "appimage_update_staged",
            format!(
                "Baixar/copiar {source_description} para staging e verificar SHA-256 {new_digest} sem executar o artifact"
            ),
        ),
        effect(
            "appimage_update_preserve_launcher",
            "Preservar o launcher estável da linhagem e trocar atomicamente seu alvo somente após verificação".into(),
        ),
        effect(
            "appimage_update_backup_retained",
            format!("Reter uma cópia byte a byte da versão {current_digest} dentro da instalação gerenciada"),
        ),
        effect(
            "appimage_user_data_preserved",
            "Preservar dados pessoais, fontes e arquivos não gerenciados".into(),
        ),
    ];
    let preconditions = vec![
        precondition(
            "appimage_update_digest",
            format!("Artifact novo só pode substituir a versão ativa após SHA-256 {new_digest} e arquitetura confirmados"),
        ),
        precondition(
            "appimage_no_execute",
            "Nenhuma execução da AppImage ocorre no download, verificação ou troca".into(),
        ),
        precondition(
            "appimage_update_recovery",
            "Interrupção deixa a versão antiga ativa antes da troca ou a nova ativa após a troca; backup retido não é rollback público automático".into(),
        ),
    ];
    unify_core::build_plan(PlanInput {
        action: OperationAction::Update,
        target,
        created_at: now,
        valid_for_secs: 300,
        to_version: Some(new_digest.into()),
        effects,
        preconditions,
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| anyhow::anyhow!("plano inválido: {error:?}"))
}

pub fn validate_appimage_plan(plan: &OperationPlan, home: &Path, now: u64) -> Result<()> {
    ensure!(
        plan.schema_version == unify_core::PLAN_SCHEMA_VERSION,
        "schema de plano incompatível"
    );
    ensure!(now < plan.expires_at, "plano expirado; replaneje");
    ensure!(
        plan.target.source.provider == ProviderId::AppImage,
        "provider divergente"
    );
    ensure!(
        plan.target.source.scope == Scope::User,
        "somente escopo user é suportado"
    );
    ensure!(
        plan.target.owner_uid.is_some_and(|uid| uid != 0),
        "owner_uid não-root é obrigatório"
    );
    let digest = &plan.target.native_id;
    validate_digest(digest)?;
    ensure!(
        plan.target.locator == format!("managed/{digest}"),
        "locator gerenciado divergente"
    );
    ensure!(
        plan.state_fingerprint == fingerprint_installation(&plan.target),
        "fingerprint de estado inválido"
    );
    match plan.action {
        OperationAction::Install => {
            let origin_hex = plan
                .target
                .origin
                .as_deref()
                .and_then(|v| v.strip_prefix("filehex:"))
                .context("origem hexadecimal ausente")?;
            let source = decode_path_hex(origin_hex)?;
            let inspection = inspect_appimage(&source)?;
            ensure!(
                inspection.digest == *digest,
                "arquivo substituído após planejamento"
            );
            ensure!(
                plan.to_version.as_deref() == Some(digest),
                "versão de destino diverge"
            );
            match verify_present(home, digest) {
                AppImageStateVerification::Unchanged => {}
                AppImageStateVerification::DesiredState => {
                    bail!("instalação gerenciada já existe")
                }
                AppImageStateVerification::UnexpectedState(detail) => {
                    bail!("estado gerenciado divergente: {detail}")
                }
                AppImageStateVerification::Inconclusive(detail) => {
                    bail!("estado gerenciado inconclusivo: {detail}")
                }
            }
        }
        OperationAction::Remove => {
            ensure!(
                plan.to_version.is_none(),
                "remoção não pode ter versão destino"
            );
            ensure!(
                plan.from_version.as_deref() == Some(digest),
                "versão origem diverge"
            );
            ensure!(
                verify_present(home, digest) == AppImageStateVerification::DesiredState,
                "estado gerenciado alterado ou inválido"
            );
        }
        OperationAction::Repair => {
            bail!("reparo AppImage permanece indisponível nesta revisão")
        }
        OperationAction::Update => {
            let new_digest = plan
                .to_version
                .as_deref()
                .context("atualização exige digest de destino")?;
            validate_digest(new_digest)?;
            ensure!(new_digest != digest, "digest da atualização é o mesmo");
            ensure!(
                plan.from_version.as_deref() == Some(digest),
                "versão origem diverge"
            );
            let encoded_origin = plan.target.origin.as_deref().context("origem ausente")?;
            let source = decode_update_source(encoded_origin)?;
            let ownership = match read_ownership(home, digest)? {
                ManagedState::Present(ownership) => ownership,
                _ => bail!("instalação atual ausente ou inválida"),
            };
            ensure!(
                plan.target.desktop_entry_id.as_deref()
                    == Some(desktop_id_for_key(ownership.app_key()).as_str()),
                "launcher estável diverge da linhagem"
            );
            ensure!(
                verify_present(home, digest) == AppImageStateVerification::DesiredState,
                "instalação atual alterada ou inválida"
            );
            ensure_managed_dir_exact(home, digest, &ownership)?;
            if let AppImageUpdateSource::File(path) = source {
                let inspection = inspect_appimage(&path)?;
                ensure!(
                    inspection.digest == new_digest,
                    "arquivo de atualização substituído após planejamento"
                );
                ensure!(
                    inspection.architecture == ownership.architecture,
                    "arquitetura da atualização diverge"
                );
            }
            ensure!(
                verify_present(home, new_digest) != AppImageStateVerification::DesiredState,
                "digest de destino já está instalado"
            );
        }
    }
    Ok(())
}

fn plan_launcher_path(home: &Path, plan: &OperationPlan, digest: &str) -> Result<PathBuf> {
    let Some(id) = plan.target.desktop_entry_id.as_deref() else {
        return Ok(launcher_path(home, digest));
    };
    ensure!(
        !id.is_empty()
            && id.ends_with(".desktop")
            && !id.contains('/')
            && !id.contains('\\')
            && id != "."
            && id != "..",
        "desktop_entry_id inseguro"
    );
    Ok(home.join(".local/share/applications").join(id))
}

fn verify_update_plan_state(plan: &OperationPlan, home: &Path) -> AppImageStateVerification {
    let current_digest = &plan.target.native_id;
    let Some(new_digest) = plan.to_version.as_deref() else {
        return AppImageStateVerification::UnexpectedState("digest destino ausente".into());
    };
    if validate_digest(new_digest).is_err() || new_digest == current_digest {
        return AppImageStateVerification::UnexpectedState("digest destino inválido".into());
    }
    let current = verify_present(home, current_digest);
    let new = verify_present(home, new_digest);
    if matches!(current, AppImageStateVerification::Inconclusive(_)) {
        return current;
    }
    if matches!(new, AppImageStateVerification::Inconclusive(_)) {
        return new;
    }
    if new == AppImageStateVerification::DesiredState {
        return if managed_dir(home, current_digest).exists() {
            AppImageStateVerification::UnexpectedState(
                "versão anterior residual após atualização".into(),
            )
        } else {
            AppImageStateVerification::DesiredState
        };
    }
    if current == AppImageStateVerification::DesiredState {
        return match new {
            AppImageStateVerification::Unchanged => AppImageStateVerification::Unchanged,
            _ => AppImageStateVerification::UnexpectedState(
                "artifact de destino parcial antes da troca".into(),
            ),
        };
    }
    AppImageStateVerification::UnexpectedState("nem versão atual nem destino estão íntegras".into())
}

pub fn verify_appimage_plan_state(plan: &OperationPlan, home: &Path) -> AppImageStateVerification {
    let verification = match plan.action {
        OperationAction::Install => verify_present(home, &plan.target.native_id),
        OperationAction::Remove => match plan_launcher_path(home, plan, &plan.target.native_id) {
            Ok(launcher) => verify_absent_for_launcher(home, &plan.target.native_id, &launcher),
            Err(error) => {
                return AppImageStateVerification::UnexpectedState(format!(
                    "launcher do plano inválido: {error:#}"
                ))
            }
        },
        OperationAction::Update => verify_update_plan_state(plan, home),
        OperationAction::Repair => {
            return AppImageStateVerification::UnexpectedState(
                "reparo AppImage não é uma operação executável nesta revisão".into(),
            )
        }
    };
    if verification == AppImageStateVerification::DesiredState
        && plan.action == OperationAction::Install
    {
        if let Ok(ManagedState::Present(ownership)) = read_ownership(home, &plan.target.native_id) {
            if Some(ownership.owner_uid) != plan.target.owner_uid {
                return AppImageStateVerification::UnexpectedState(
                    "owner uid diverge do plano".into(),
                );
            }
        }
    }
    verification
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &Path) {
        let mut bytes = vec![0; 128];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[6] = 1;
        bytes[8..10].copy_from_slice(b"AI");
        bytes[10] = 2;
        bytes[18] = 0x3e;
        bytes[19] = 0;
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn hex_preserves_non_utf8_path_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/a\xffb".to_vec()));
        assert_eq!(decode_path_hex(&encode_path_hex(&path)).unwrap(), path);
    }

    #[test]
    fn import_and_remove_manage_only_owned_files() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        assert_eq!(
            verify_present(&home, &inspection.digest),
            AppImageStateVerification::DesiredState
        );
        assert_ne!(
            fs::metadata(artifact_path(&home, &inspection.digest))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
        assert!(source.exists());
        remove_appimage(&home, &inspection.digest, 1000).unwrap();
        assert_eq!(
            verify_absent(&home, &inspection.digest),
            AppImageStateVerification::DesiredState
        );
        assert!(source.exists());
    }

    #[test]
    fn malformed_ownership_app_key_is_invalid_without_panicking() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let path = ownership_path(&home, &inspection.digest);
        let mut ownership: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        ownership["app_key"] = serde_json::Value::String("../curto".into());
        fs::write(&path, serde_json::to_vec_pretty(&ownership).unwrap()).unwrap();
        assert!(matches!(
            read_ownership(&home, &inspection.digest).unwrap(),
            ManagedState::Invalid(_)
        ));
        assert!(matches!(
            verify_present(&home, &inspection.digest),
            AppImageStateVerification::UnexpectedState(_)
        ));
    }

    #[test]
    fn unowned_launcher_is_not_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        let launcher = launcher_path(&home, &inspection.digest);
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        fs::write(&launcher, "external").unwrap();
        assert!(import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).is_err());
        assert_eq!(fs::read_to_string(&launcher).unwrap(), "external");
    }
    #[test]
    fn symlink_source_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real.AppImage");
        let link = temp.path().join("link.AppImage");
        fixture(&real);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(inspect_appimage(&link).is_err());
    }

    #[test]
    fn import_accepts_non_utf8_source_path_without_executing_it() {
        use std::os::unix::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join(std::ffi::OsString::from_vec(
            b"origem-\xff.AppImage".to_vec(),
        ));
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let ownership = match read_ownership(&home, &inspection.digest).unwrap() {
            ManagedState::Present(value) => value,
            other => panic!("ownership inesperado: {other:?}"),
        };
        assert_eq!(decode_path_hex(&ownership.origin_hex).unwrap(), source);
    }

    #[test]
    fn replacement_after_planning_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let plan = build_import_plan(&source, 1000, 1).unwrap();
        let mut bytes = fs::read(&source).unwrap();
        bytes[80] ^= 1;
        fs::write(&source, bytes).unwrap();
        assert!(validate_appimage_plan(&plan, &home, 2).is_err());
    }

    #[test]
    fn externally_modified_artifact_blocks_removal_and_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let artifact = artifact_path(&home, &inspection.digest);
        fs::write(&artifact, b"divergente").unwrap();
        assert!(remove_appimage(&home, &inspection.digest, 1000).is_err());
        assert_eq!(fs::read(&artifact).unwrap(), b"divergente");
    }

    #[test]
    fn extra_files_in_managed_directory_block_and_are_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let extra = managed_dir(&home, &inspection.digest).join("user-note.txt");
        fs::write(&extra, b"preserve").unwrap();
        assert!(remove_appimage(&home, &inspection.digest, 1000).is_err());
        assert_eq!(fs::read(&extra).unwrap(), b"preserve");
        assert_eq!(
            verify_absent(&home, &inspection.digest),
            AppImageStateVerification::Unchanged
        );
    }

    #[test]
    fn externally_replaced_launcher_blocks_removal_and_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let launcher = launcher_path(&home, &inspection.digest);
        fs::write(&launcher, "external").unwrap();
        assert!(remove_appimage(&home, &inspection.digest, 1000).is_err());
        assert_eq!(fs::read_to_string(&launcher).unwrap(), "external");
    }

    #[test]
    fn concurrent_same_digest_imports_do_not_replace_each_other() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        let mut threads = Vec::new();
        for _ in 0..2 {
            let home = home.clone();
            let source = source.clone();
            let digest = inspection.digest.clone();
            threads.push(std::thread::spawn(move || {
                import_appimage(&home, &source, &digest, "x86_64", 1000, 1)
            }));
        }
        let results: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert!(results.iter().any(Result::is_ok));
        assert!(results.iter().filter(|result| result.is_err()).count() <= 1);
        assert_eq!(
            verify_present(&home, &inspection.digest),
            AppImageStateVerification::DesiredState
        );
    }
    #[test]
    fn removal_rejects_other_owner_uid() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        assert!(remove_appimage(&home, &inspection.digest, 1001).is_err());
        assert_eq!(
            verify_present(&home, &inspection.digest),
            AppImageStateVerification::DesiredState
        );
    }
    #[test]
    fn symlinked_managed_directory_is_not_trusted() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).unwrap();
        let managed = managed_dir(&home, &inspection.digest);
        let real = temp.path().join("real-managed");
        fs::rename(&managed, &real).unwrap();
        std::os::unix::fs::symlink(&real, &managed).unwrap();
        assert!(matches!(
            verify_present(&home, &inspection.digest),
            AppImageStateVerification::UnexpectedState(_)
        ));
    }

    #[test]
    fn symlink_launcher_is_rejected_without_following_target() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let source = temp.path().join("fixture.AppImage");
        fixture(&source);
        let inspection = inspect_appimage(&source).unwrap();
        let launcher = launcher_path(&home, &inspection.digest);
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        let target = temp.path().join("external-target");
        fs::write(&target, "X-Unify-Managed=true\n").unwrap();
        std::os::unix::fs::symlink(&target, &launcher).unwrap();
        assert!(import_appimage(&home, &source, &inspection.digest, "x86_64", 1000, 1).is_err());
        assert!(fs::symlink_metadata(&launcher)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn absent_install_is_unchanged_for_failed_import_verification() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            verify_present(temp.path(), &"a".repeat(64)),
            AppImageStateVerification::Unchanged
        );
    }
    fn fixture_variant(path: &Path, byte: u8) {
        fixture(path);
        let mut bytes = fs::read(path).unwrap();
        bytes[90] = byte;
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn local_update_preserves_stable_launcher_permissions_and_backup() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let old_source = temp.path().join("old.AppImage");
        let new_source = temp.path().join("new.AppImage");
        fixture_variant(&old_source, 1);
        fixture_variant(&new_source, 2);
        let old = inspect_appimage(&old_source).unwrap();
        let new = inspect_appimage(&new_source).unwrap();
        import_appimage(&home, &old_source, &old.digest, "x86_64", 1000, 1).unwrap();
        let launcher = launcher_path(&home, &old.digest);
        let plan = build_update_plan(
            &home,
            &old.digest,
            &AppImageUpdateSource::File(new_source.clone()),
            &new.digest,
            1000,
            2,
        )
        .unwrap();
        validate_appimage_plan(&plan, &home, 3).unwrap();
        let encoded = plan.target.origin.clone().unwrap();
        update_appimage(&home, &old.digest, &new.digest, &encoded, 1000, 4).unwrap();
        assert_eq!(
            verify_appimage_plan_state(&plan, &home),
            AppImageStateVerification::DesiredState
        );
        assert_eq!(launcher, launcher_path(&home, &old.digest));
        assert_eq!(
            fs::metadata(&launcher).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let text = fs::read_to_string(&launcher).unwrap();
        assert!(text.contains(&format!("X-Unify-Managed-App-Key={}", old.digest)));
        assert!(text.contains(&format!("X-Unify-Managed-Digest={}", new.digest)));
        assert_ne!(
            fs::metadata(artifact_path(&home, &new.digest))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
        let ownership = match read_ownership(&home, &new.digest).unwrap() {
            ManagedState::Present(value) => value,
            other => panic!("ownership inesperado: {other:?}"),
        };
        assert_eq!(ownership.schema_version, 2);
        assert_eq!(ownership.app_key(), old.digest);
        assert_eq!(
            ownership.previous_digest.as_deref(),
            Some(old.digest.as_str())
        );
        assert_ne!(
            fs::metadata(backup_artifact_path(&home, &new.digest, &old.digest))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
        assert!(!managed_dir(&home, &old.digest).exists());
    }

    #[test]
    fn wrong_update_digest_never_replaces_active_version() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let old_source = temp.path().join("old.AppImage");
        let new_source = temp.path().join("new.AppImage");
        fixture_variant(&old_source, 1);
        fixture_variant(&new_source, 2);
        let old = inspect_appimage(&old_source).unwrap();
        import_appimage(&home, &old_source, &old.digest, "x86_64", 1000, 1).unwrap();
        let wrong = "0".repeat(64);
        let encoded = encode_update_source(&AppImageUpdateSource::File(new_source)).unwrap();
        assert!(update_appimage(&home, &old.digest, &wrong, &encoded, 1000, 2).is_err());
        assert_eq!(
            verify_present(&home, &old.digest),
            AppImageStateVerification::DesiredState
        );
        assert_eq!(
            verify_present(&home, &wrong),
            AppImageStateVerification::Unchanged
        );
    }

    #[test]
    fn remove_updated_installation_removes_stable_launcher_and_backup() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let old_source = temp.path().join("old.AppImage");
        let new_source = temp.path().join("new.AppImage");
        fixture_variant(&old_source, 1);
        fixture_variant(&new_source, 2);
        let old = inspect_appimage(&old_source).unwrap();
        let new = inspect_appimage(&new_source).unwrap();
        import_appimage(&home, &old_source, &old.digest, "x86_64", 1000, 1).unwrap();
        let encoded = encode_update_source(&AppImageUpdateSource::File(new_source)).unwrap();
        update_appimage(&home, &old.digest, &new.digest, &encoded, 1000, 2).unwrap();
        let launcher = launcher_path(&home, &old.digest);
        remove_appimage(&home, &new.digest, 1000).unwrap();
        assert!(!launcher.exists());
        assert!(!managed_dir(&home, &new.digest).exists());
        assert_eq!(
            verify_absent_for_launcher(&home, &new.digest, &launcher),
            AppImageStateVerification::DesiredState
        );
    }

    #[test]
    fn update_url_must_be_https_without_controls() {
        assert!(encode_update_source(&AppImageUpdateSource::Url(
            "http://example.invalid/a.AppImage".into()
        ))
        .is_err());
        assert!(encode_update_source(&AppImageUpdateSource::Url(
            "https://example.invalid/a\n.AppImage".into()
        ))
        .is_err());
        let encoded = encode_update_source(&AppImageUpdateSource::Url(
            "https://example.invalid/a.AppImage".into(),
        ))
        .unwrap();
        assert!(matches!(
            decode_update_source(&encoded).unwrap(),
            AppImageUpdateSource::Url(_)
        ));
    }
}
