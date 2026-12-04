use crate::process::{run_native_transaction, TransactionOutput};
use anyhow::{bail, ensure, Context, Result};
use rustix::fs::{open, renameat_with, Mode, OFlags, RenameFlags, CWD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as FmtWrite,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::ffi::OsStrExt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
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
    pub origin_hex: String,
    pub architecture: String,
    pub owner_uid: u32,
    pub artifact: String,
    pub launcher: String,
    pub imported_at: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppImageMutationMarker {
    schema_version: u8,
    digest: String,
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
            && marker.digest == digest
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
        OperationAction::Update => {
            return Err("atualização de AppImage não implementada nesta fatia".into())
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
    Present(AppImageOwnership),
    Invalid(String),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AppImageStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn appimage_user_resource_key(uid: u32) -> String {
    format!("{APPIMAGE_USER_RESOURCE_PREFIX}/{uid}")
}

pub fn encode_path_hex(path: &Path) -> String {
    let bytes = path.as_os_str().as_bytes();
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02x}").expect("escrever hex em String");
    }
    encoded
}

pub fn decode_path_hex(encoded: &str) -> Result<PathBuf> {
    ensure!(
        !encoded.is_empty() && encoded.len() % 2 == 0,
        "hex de caminho inválido"
    );
    ensure!(
        encoded.len() <= 16 * 1024,
        "caminho excede limite de codificação"
    );
    let mut bytes = Vec::with_capacity(encoded.len() / 2);
    for pair in encoded.as_bytes().chunks_exact(2) {
        let text = std::str::from_utf8(pair).expect("chunks hex ASCII");
        bytes.push(u8::from_str_radix(text, 16).context("hex de caminho inválido")?);
    }
    ensure!(
        bytes.first() == Some(&b'/'),
        "caminho de AppImage deve ser absoluto"
    );
    ensure!(!bytes.contains(&0), "caminho não pode conter NUL");
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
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

pub fn launcher_path(home: &Path, digest: &str) -> PathBuf {
    home.join(".local/share/applications")
        .join(format!("unify-appimage-{}.desktop", &digest[..16]))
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
        Ok(ownership) if ownership.schema_version == 1 && ownership.digest == digest => {
            Ok(ManagedState::Present(ownership))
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

fn launcher_is_owned(path: &Path, digest: &str) -> Result<bool> {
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
    Ok(text.contains("X-Unify-Managed=true")
        && text.contains(&format!("X-Unify-Managed-Digest={digest}")))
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
    if ownership.artifact != artifact_path(home, digest).to_string_lossy()
        || ownership.launcher != launcher_path(home, digest).to_string_lossy()
    {
        return AppImageStateVerification::UnexpectedState(
            "ownership aponta para caminhos divergentes".into(),
        );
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
    let launcher = launcher_path(home, digest);
    match launcher_is_owned(&launcher, digest) {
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

pub fn verify_absent(home: &Path, digest: &str) -> AppImageStateVerification {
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
    let launcher = launcher_path(home, digest);
    match launcher_is_owned(&launcher, digest) {
        Ok(true) => {
            AppImageStateVerification::UnexpectedState("launcher gerenciado ainda existe".into())
        }
        Ok(false) => AppImageStateVerification::DesiredState,
        Err(error) => {
            AppImageStateVerification::Inconclusive(format!("launcher ilegível: {error}"))
        }
    }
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

fn write_launcher(home: &Path, digest: &str, artifact: &Path) -> Result<PathBuf> {
    let launcher = launcher_path(home, digest);
    if launcher.exists() {
        ensure!(
            launcher_is_owned(&launcher, digest)?,
            "launcher existente não pertence a esta instalação"
        );
    }
    let parent = launcher.parent().expect("launcher tem parent");
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".unify-appimage-{}-{}-{}",
        &digest[..16],
        std::process::id(),
        unique_suffix()
    ));
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Unify AppImage {}\nExec={}\nTerminal=false\nX-Unify-Managed=true\nX-Unify-Managed-Digest={}\n",
        &digest[..12],
        artifact.display(),
        digest
    );
    fs::write(&tmp, content)?;
    let file = File::open(&tmp)?;
    file.sync_all()?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644))?;
    rename_noreplace(&tmp, &launcher).or_else(|error| {
        if launcher_is_owned(&launcher, digest).unwrap_or(false) {
            fs::remove_file(&tmp).ok();
            Ok(())
        } else {
            Err(error)
        }
    })?;
    sync_dir(parent);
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
    let _mutation_marker = begin_mutation_marker(home, expected_digest, "import", now)?;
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
            origin_hex: encode_path_hex(source),
            architecture: architecture.into(),
            owner_uid,
            artifact: artifact.to_string_lossy().into_owned(),
            launcher: launcher.to_string_lossy().into_owned(),
            imported_at: now,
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
        write_launcher(home, expected_digest, &artifact)?;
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

pub fn remove_appimage(home: &Path, digest: &str, owner_uid: u32) -> Result<()> {
    validate_digest(digest)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let _mutation_marker = begin_mutation_marker(home, digest, "remove", now)?;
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
    ensure!(
        entries.len() == 2
            && entries.iter().any(|n| n == "artifact.AppImage")
            && entries.iter().any(|n| n == "ownership.json"),
        "diretório gerenciado contém arquivos externos; preserve e reconcile"
    );
    let launcher = launcher_path(home, digest);
    if launcher.exists() {
        ensure!(
            launcher_is_owned(&launcher, digest)?,
            "launcher não pertence a esta instalação; não será removido"
        );
        fs::remove_file(&launcher)?;
        sync_dir(launcher.parent().expect("launcher tem parent"));
    }
    fs::remove_file(dir.join("artifact.AppImage"))?;
    fs::remove_file(dir.join("ownership.json"))?;
    fs::remove_dir(&dir)?;
    sync_dir(&managed_root(home));
    drop(_mutation_marker);
    ensure!(
        verify_absent(home, digest) == AppImageStateVerification::DesiredState,
        "verificação final da remoção falhou"
    );
    Ok(())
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

pub fn appimage_target(
    digest: &str,
    origin_hex: &str,
    architecture: &str,
    owner_uid: u32,
    revision: Option<String>,
) -> Result<Installation> {
    validate_digest(digest)?;
    let locator = format!("managed/{digest}");
    let mut target = Installation::new(ProviderId::AppImage, Scope::User, digest, &locator);
    target.origin = Some(format!("filehex:{origin_hex}"));
    target.architecture = Some(architecture.into());
    target.owner_uid = Some(owner_uid);
    target.revision = revision;
    Ok(target)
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
    let target = appimage_target(
        digest,
        &ownership.origin_hex,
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
        OperationAction::Update => {
            bail!("atualização de AppImage é UNI-027 e não está implementada")
        }
    }
    Ok(())
}

pub fn verify_appimage_plan_state(plan: &OperationPlan, home: &Path) -> AppImageStateVerification {
    let verification = match plan.action {
        OperationAction::Install => verify_present(home, &plan.target.native_id),
        OperationAction::Remove => verify_absent(home, &plan.target.native_id),
        OperationAction::Update => {
            return AppImageStateVerification::UnexpectedState(
                "atualização não implementada".into(),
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
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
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
}
