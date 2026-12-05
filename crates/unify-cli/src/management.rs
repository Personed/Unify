use anyhow::{ensure, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanConfirmation,
    PlanInput, PlanPrecondition, PlannedEffect, ProviderId, Scope,
};
use unify_ipc::{
    actionable_ipc_diagnostic, OperationView, SubmitPlannedOperationRequest, IPC_NAME, IPC_PATH,
};
use unify_providers::{
    appimage_managed::{
        appimage_user_resource_key, build_import_plan, build_remove_plan, build_update_plan,
        diagnose_managed_installation, AppImageUpdateSource,
    },
    apt::{
        apt_locks_busy, build_apt_plan, query_apt_search, AptSearchResult, APT_CACHE,
        APT_LOCK_ARCHIVES, APT_LOCK_DPKG, APT_LOCK_FRONTEND, APT_LOCK_LISTS,
        APT_SYSTEM_RESOURCE_KEY,
    },
    dnf::{
        build_dnf_plan, dnf_locks_busy, query_dnf_search, DnfSearchResult, DNF as DNF_BIN,
        DNF_SYSTEM_REPO_LOCKS, DNF_SYSTEM_RESOURCE_KEY,
    },
    flatpak::{
        build_flatpak_plan, flatpak_user_resource_key, lookup_host_user_account,
        query_installed_info_direct, query_remote_info_direct, query_remote_refs_direct,
        remotes_direct, repair_dry_run_direct, FlatpakReference, FLATPAK_SYSTEM_RESOURCE_KEY,
    },
    pacman::{
        build_full_system_upgrade_plan, build_package_plan, build_sync_database_repair_plan,
        query_local_package_with_executable, query_package_info, query_sync_search,
        sync_database_state, PacmanSearchResult, PACMAN_SYSTEM_RESOURCE_KEY,
    },
    snap_lifecycle::{
        build_snap_plan, query_snap_search, SnapSearchResult, SNAP_SYSTEM_RESOURCE_KEY,
    },
    zypper_lifecycle::{
        build_zypper_plan, query_zypper_search, zypper_locks_busy, ZypperSearchResult,
        ZYPPER as ZYPPER_BIN, ZYPPER_SYSTEM_LOCKS, ZYPPER_SYSTEM_RESOURCE_KEY,
    },
};

use crate::{cli_error, fatal_error, printable, usage_error};
use unify_core::ErrorCode;
use unify_inventory::InventoryDiagnostics;

const PACMAN: &str = "/usr/bin/pacman";
const APT_GET: &str = "/usr/bin/apt-get";
const FLATPAK: &str = "/usr/bin/flatpak";

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum ScopeArg {
    User,
    System,
}

impl ScopeArg {
    fn scope(self) -> Scope {
        match self {
            Self::User => Scope::User,
            Self::System => Scope::System,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum CatalogCommand {
    /// Pesquisa pacotes no catálogo APT nativo.
    Apt {
        /// Termo de busca repassado ao apt-cache.
        term: String,
    },
    /// Pesquisa pacotes no catálogo DNF/RPM nativo.
    Dnf {
        /// Termo de busca repassado ao dnf.
        term: String,
    },
    /// Pesquisa pacotes no catálogo Zypper/RPM nativo.
    Zypper {
        /// Termo de busca repassado ao zypper.
        term: String,
    },
    /// Pesquisa Snaps na loja consultada pelo snapd.
    Snap {
        /// Termo de busca repassado ao snapd.
        term: String,
    },
    /// Pesquisa pacotes no catálogo sync do Pacman.
    Pacman {
        /// Termo exato de busca repassado ao pacman.
        term: String,
    },
    /// Pesquisa refs app em um remote Flatpak explicitamente selecionado.
    Flatpak {
        /// Escopo Flatpak consultado.
        #[arg(long, value_enum)]
        scope: ScopeArg,
        /// Nome exato do remote Flatpak.
        remote: String,
        /// Termo de busca aplicado às refs completas.
        term: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum PacmanPlanCommand {
    /// Planeja instalação de um pacote sync exato.
    Install { package: String },
    /// Planeja atualização de um pacote instalado exato.
    Update { package: String },
    /// Planeja atualização completa do sistema pelo pacman.
    UpdateSystem,
    /// Planeja remoção de um pacote instalado exato.
    Remove { package: String },
    /// Planeja reparo limitado da base sync ausente/obsoleta; não altera pacotes instalados.
    RepairSyncDatabase,
    /// Planeja importação de pacote Pacman local .pkg.tar.zst com digest e origem explícitos.
    ImportExternal {
        file: PathBuf,
        /// URL HTTPS externa de onde o usuário obteve o pacote.
        #[arg(long)]
        origin_url: String,
        /// SHA-256 hexadecimal esperado e revisado pelo usuário.
        #[arg(long)]
        sha256: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum AptPlanCommand {
    /// Planeja instalação de pacote APT exato, opcionalmente nome:arquitetura.
    Install { package: String },
    /// Planeja atualização de pacote APT instalado exato.
    Update { package: String },
    /// Planeja remoção de pacote APT instalado exato sem purge.
    Remove { package: String },
}

#[derive(Subcommand)]
pub(crate) enum DnfPlanCommand {
    /// Planeja instalação de pacote RPM exato, opcionalmente nome:arquitetura.
    Install { package: String },
    /// Planeja atualização de pacote RPM instalado exato.
    Update { package: String },
    /// Planeja remoção de pacote RPM instalado exato.
    Remove { package: String },
}

#[derive(Subcommand)]
pub(crate) enum ZypperPlanCommand {
    /// Planeja instalação de pacote RPM exato, opcionalmente nome:arquitetura.
    Install { package: String },
    /// Planeja atualização de pacote RPM instalado exato.
    Update { package: String },
    /// Planeja remoção de pacote RPM instalado exato.
    Remove { package: String },
}

#[derive(Subcommand)]
pub(crate) enum SnapPlanCommand {
    /// Planeja instalação de Snap strict exato no formato nome@trilha/risco.
    Install { snap: String },
    /// Planeja refresh de Snap instalado exato no formato nome@trilha/risco.
    Update { snap: String },
    /// Planeja remoção de Snap instalado exato sem purge.
    Remove { snap: String },
}

#[derive(Subcommand)]
pub(crate) enum FlatpakPlanAction {
    /// Planeja instalação de ref app completa.
    Install { remote: String, reference: String },
    /// Planeja atualização de ref app completa.
    Update { remote: String, reference: String },
    /// Planeja remoção de ref app completa.
    Remove { remote: String, reference: String },
}

#[derive(Subcommand)]
pub(crate) enum AppImagePlanAction {
    /// Planeja importação de uma AppImage local byte-exata.
    Install { file: PathBuf },
    /// Planeja atualização digest-fixada de uma AppImage gerenciada.
    Update {
        current_digest: String,
        new_digest: String,
        /// Arquivo local da nova AppImage; mutuamente exclusivo com --url.
        #[arg(long, conflicts_with = "url")]
        file: Option<PathBuf>,
        /// URL HTTPS da nova AppImage; mutuamente exclusivo com --file.
        #[arg(long)]
        url: Option<String>,
    },
    /// Planeja remoção de uma AppImage gerenciada pelo digest.
    Remove { digest: String },
}

#[derive(Subcommand)]
pub(crate) enum PlanCommand {
    /// Planeja operação APT system em Ubuntu/Debian tradicional.
    Apt {
        #[command(subcommand)]
        action: AptPlanCommand,
    },
    /// Planeja operação DNF/RPM system em Fedora tradicional.
    Dnf {
        #[command(subcommand)]
        action: DnfPlanCommand,
    },
    /// Planeja operação Zypper/RPM system em openSUSE/SLES tradicional.
    Zypper {
        #[command(subcommand)]
        action: ZypperPlanCommand,
    },
    /// Planeja operação Snap system via snapd em Ubuntu tradicional.
    Snap {
        #[command(subcommand)]
        action: SnapPlanCommand,
    },
    /// Planeja operação Pacman system.
    Pacman {
        #[command(subcommand)]
        action: PacmanPlanCommand,
    },
    /// Planeja operação Flatpak com remote/ref/escopo explícitos.
    Flatpak {
        /// Escopo Flatpak da operação.
        #[arg(long, value_enum)]
        scope: ScopeArg,
        #[command(subcommand)]
        action: FlatpakPlanAction,
    },
    /// Planeja operação AppImage gerenciada do usuário atual.
    Appimage {
        #[command(subcommand)]
        action: AppImagePlanAction,
    },
}

#[derive(Parser)]
pub(crate) struct SubmitArgs {
    /// Arquivo com um plano JSON ou envelope `unify plan`.
    pub plan_file: PathBuf,
    /// Confirma que os efeitos/precondições do plano foram revisados.
    #[arg(long)]
    pub yes: bool,
    /// Aguarda o estado terminal da operação.
    #[arg(long)]
    pub wait: bool,
    /// Timeout de acompanhamento em segundos.
    #[arg(long, default_value_t = 600)]
    pub timeout_secs: u64,
    /// Chave idempotente explícita; o padrão deriva do plano.
    #[arg(long)]
    pub idempotency_key: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum OperationCommand {
    /// Lista operações recentes do journal durável pelo serviço IPC.
    List {
        #[arg(long, default_value_t = 30)]
        limit: u16,
    },
    /// Consulta uma operação durável pelo identificador.
    Get { operation_id: String },
    /// Aguarda/reconecta uma operação até estado terminal ou timeout.
    Wait {
        operation_id: String,
        #[arg(long, default_value_t = 600)]
        timeout_secs: u64,
    },
    /// Solicita cancelamento antes do início do provider.
    Cancel { operation_id: String },
}

pub(crate) struct CommandOutput {
    pub data: serde_json::Value,
    pub human: String,
    pub failed: bool,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn caller_uid() -> Result<u32> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .context("Uid real ausente")?
        .parse()
        .context("Uid inválido")
}

fn require_executable(path: &str, provider: &str) -> Result<()> {
    if Path::new(path).is_file() {
        return Ok(());
    }
    Err(cli_error(
        ErrorCode::ProviderToolMissing,
        format!(
            "comando indisponível neste host: provider {provider} exige {path}; nenhuma operação foi planejada ou enviada"
        ),
        false,
        3,
    ))
}

fn sync_state() -> Result<unify_providers::pacman::SyncDatabaseState> {
    sync_database_state(Path::new("/var/lib/pacman/sync"), now(), 7 * 86_400)
}

fn pacman_target(
    name: &str,
    version: &str,
    repository: Option<&str>,
    arch: Option<&str>,
) -> Installation {
    let mut target = Installation::new(ProviderId::Pacman, Scope::System, name, name);
    target.version = Some(version.into());
    target.origin = repository.map(str::to_string);
    target.architecture = arch.map(str::to_string);
    target
}

fn pacman_plan(action: &PacmanPlanCommand) -> Result<OperationPlan> {
    require_executable(PACMAN, "pacman")?;
    let state = sync_state()?;
    match action {
        PacmanPlanCommand::Install { package } => {
            let info = query_package_info(package, None)?;
            let target = pacman_target(
                &info.name,
                &info.version,
                Some(&info.repository),
                Some(&info.architecture),
            );
            build_package_plan(&info, OperationAction::Install, target, now(), state)
                .map_err(|error| anyhow::anyhow!("plano install Pacman inválido: {error:?}"))
        }
        PacmanPlanCommand::Update { package } => {
            let local = query_local_package_with_executable(PACMAN, package)
                .map_err(anyhow::Error::msg)?
                .ok_or_else(|| anyhow::anyhow!("pacote {package} não está instalado"))?;
            let info = query_package_info(package, None)?;
            let target = pacman_target(
                &local.name,
                &local.version,
                Some(&info.repository),
                Some(&info.architecture),
            );
            build_package_plan(&info, OperationAction::Update, target, now(), state)
                .map_err(|error| anyhow::anyhow!("plano update Pacman inválido: {error:?}"))
        }
        PacmanPlanCommand::UpdateSystem => build_full_system_upgrade_plan(now(), state)
            .map_err(|error| anyhow::anyhow!("plano update-system Pacman inválido: {error:?}")),
        PacmanPlanCommand::RepairSyncDatabase => {
            build_sync_database_repair_plan(now()).map_err(anyhow::Error::msg)
        }
        PacmanPlanCommand::ImportExternal {
            file,
            origin_url,
            sha256,
        } => unify_providers::pacman_external::build_external_package_plan(
            file,
            origin_url,
            sha256,
            now(),
            &unify_providers::pacman::PacmanLifecycleConfig::default(),
        )
        .map_err(anyhow::Error::msg),
        PacmanPlanCommand::Remove { package } => {
            let local = query_local_package_with_executable(PACMAN, package)
                .map_err(anyhow::Error::msg)?
                .ok_or_else(|| anyhow::anyhow!("pacote {package} não está instalado"))?;
            let target = pacman_target(&local.name, &local.version, None, None);
            build_plan(PlanInput {
                action: OperationAction::Remove,
                target,
                created_at: now(),
                valid_for_secs: 900,
                to_version: None,
                effects: vec![
                    PlannedEffect {
                        kind: "pacman_package".into(),
                        description: format!("Remove {}", local.name),
                        reversible: false,
                    },
                    PlannedEffect {
                        kind: "pacman_user_data".into(),
                        description:
                            "dados pessoais fora da base de pacotes são preservados por padrão"
                                .into(),
                        reversible: false,
                    },
                ],
                preconditions: vec![PlanPrecondition {
                    kind: "exact_installed_version".into(),
                    description: format!("{} {} permanece instalado", local.name, local.version),
                }],
                confidence: PlanConfidence::ProviderReported,
            })
            .map_err(|error| anyhow::anyhow!("plano remove Pacman inválido: {error:?}"))
        }
    }
}

fn apt_plan(action: &AptPlanCommand) -> Result<OperationPlan> {
    require_executable(APT_GET, "apt")?;
    require_executable(APT_CACHE, "apt")?;
    let (operation, package) = match action {
        AptPlanCommand::Install { package } => (OperationAction::Install, package),
        AptPlanCommand::Update { package } => (OperationAction::Update, package),
        AptPlanCommand::Remove { package } => (OperationAction::Remove, package),
    };
    build_apt_plan(operation, package, now()).map_err(anyhow::Error::msg)
}

fn dnf_plan(action: &DnfPlanCommand) -> Result<OperationPlan> {
    require_executable(DNF_BIN, "dnf")?;
    let (operation, package) = match action {
        DnfPlanCommand::Install { package } => (OperationAction::Install, package),
        DnfPlanCommand::Update { package } => (OperationAction::Update, package),
        DnfPlanCommand::Remove { package } => (OperationAction::Remove, package),
    };
    build_dnf_plan(operation, package, now()).map_err(anyhow::Error::msg)
}

fn zypper_plan(action: &ZypperPlanCommand) -> Result<OperationPlan> {
    require_executable(ZYPPER_BIN, "zypper")?;
    let (operation, package) = match action {
        ZypperPlanCommand::Install { package } => (OperationAction::Install, package),
        ZypperPlanCommand::Update { package } => (OperationAction::Update, package),
        ZypperPlanCommand::Remove { package } => (OperationAction::Remove, package),
    };
    build_zypper_plan(operation, package, now()).map_err(anyhow::Error::msg)
}

fn snap_plan(action: &SnapPlanCommand) -> Result<OperationPlan> {
    if !Path::new(unify_providers::snap::SNAPD_SOCKET).exists() {
        return Err(cli_error(
            ErrorCode::ProviderServiceUnavailable,
            "socket snapd /run/snapd.socket indisponível; nenhuma operação foi planejada ou enviada",
            false,
            3,
        ));
    }
    let (operation, snap) = match action {
        SnapPlanCommand::Install { snap } => (OperationAction::Install, snap),
        SnapPlanCommand::Update { snap } => (OperationAction::Update, snap),
        SnapPlanCommand::Remove { snap } => (OperationAction::Remove, snap),
    };
    build_snap_plan(operation, snap, now()).map_err(anyhow::Error::msg)
}

fn flatpak_target(scope: Scope, reference: &str, remote: &str) -> Result<Installation> {
    let parsed = FlatpakReference::app(reference).map_err(anyhow::Error::msg)?;
    let mut target = Installation::new(ProviderId::Flatpak, scope, &parsed.id, &parsed.full());
    target.origin = Some(remote.into());
    target.architecture = Some(parsed.arch);
    if scope == Scope::User {
        target.owner_uid = Some(caller_uid()?);
    }
    Ok(target)
}

fn flatpak_plan(action: &FlatpakPlanAction, scope: Scope) -> Result<OperationPlan> {
    let (operation, remote, reference) = match action {
        FlatpakPlanAction::Install { remote, reference } => {
            (OperationAction::Install, remote, reference)
        }
        FlatpakPlanAction::Update { remote, reference } => {
            (OperationAction::Update, remote, reference)
        }
        FlatpakPlanAction::Remove { remote, reference } => {
            (OperationAction::Remove, remote, reference)
        }
    };
    require_executable(FLATPAK, "flatpak")?;
    let target = flatpak_target(scope, reference, remote)?;
    let remote_info =
        query_remote_info_direct(FLATPAK, scope, remote, reference).map_err(anyhow::Error::msg)?;
    let installed =
        query_installed_info_direct(FLATPAK, scope, reference).map_err(anyhow::Error::msg)?;
    build_flatpak_plan(operation, target, &remote_info, installed.as_ref(), now())
        .map_err(anyhow::Error::msg)
}

fn appimage_plan(action: &AppImagePlanAction) -> Result<OperationPlan> {
    let uid = caller_uid()?;
    let account = lookup_host_user_account(uid).map_err(anyhow::Error::msg)?;
    match action {
        AppImagePlanAction::Install { file } => build_import_plan(file, uid, now()),
        AppImagePlanAction::Remove { digest } => {
            build_remove_plan(&account.home, digest, uid, now())
        }
        AppImagePlanAction::Update {
            current_digest,
            new_digest,
            file,
            url,
        } => {
            let source = match (file, url) {
                (Some(path), None) => AppImageUpdateSource::File(path.clone()),
                (None, Some(url)) => AppImageUpdateSource::Url(url.clone()),
                _ => {
                    return Err(usage_error(
                        "informe exatamente uma origem de atualização: --file ou --url",
                    ))
                }
            };
            build_update_plan(
                &account.home,
                current_digest,
                &source,
                new_digest,
                uid,
                now(),
            )
        }
    }
}

#[derive(Serialize)]
pub(crate) struct DiagnoseData {
    inventory: InventoryDiagnostics,
    service: DiagnosticCheck,
    providers: Vec<ProviderDiagnosis>,
}

#[derive(Serialize)]
struct DiagnosticCheck {
    status: &'static str,
    detail: String,
}

impl DiagnosticCheck {
    fn new(status: &'static str, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }
}

#[derive(Serialize)]
struct ProviderDiagnosis {
    source: unify_core::Source,
    installation: DiagnosticCheck,
    source_health: DiagnosticCheck,
    repair: DiagnosticCheck,
    rollback: DiagnosticCheck,
}

fn service_diagnostic() -> DiagnosticCheck {
    let result = std::panic::catch_unwind(|| {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => return format!("erro runtime: {error};false"),
        };
        runtime.block_on(async {
            match zbus::Connection::system().await {
                Ok(connection) => {
                    match zbus::Proxy::new(
                        &connection,
                        "org.freedesktop.DBus",
                        "/org/freedesktop/DBus",
                        "org.freedesktop.DBus",
                    )
                    .await
                    {
                        Ok(proxy) => {
                            match proxy.call::<_, _, bool>("NameHasOwner", &(IPC_NAME,)).await {
                                Ok(true) => {
                                    "nome dev.unify.Manager1 presente no barramento;true".into()
                                }
                                Ok(false) => {
                                    "nome dev.unify.Manager1 ausente no barramento;false".into()
                                }
                                Err(error) => format!("consulta D-Bus falhou: {error};false"),
                            }
                        }
                        Err(error) => format!("proxy D-Bus falhou: {error};false"),
                    }
                }
                Err(error) => format!("barramento de sistema indisponível: {error};false"),
            }
        })
    });
    let text = result.unwrap_or_else(|_| "consulta de serviço falhou;false".into());
    let (detail, ok) = text.rsplit_once(';').unwrap_or((text.as_str(), "false"));
    DiagnosticCheck::new(
        if ok == "true" { "ok" } else { "unavailable" },
        printable(detail),
    )
}

fn command_check(path: &str, label: &str) -> DiagnosticCheck {
    if Path::new(path).is_file() {
        DiagnosticCheck::new("ok", format!("{label} disponível em {path}"))
    } else {
        DiagnosticCheck::new("unavailable", format!("{label} ausente em {path}"))
    }
}

fn unsupported_row(provider: ProviderId, scope: Scope, detail: &str) -> ProviderDiagnosis {
    ProviderDiagnosis {
        source: unify_core::Source::new(provider, scope),
        installation: command_check("", "instalação"),
        source_health: DiagnosticCheck::new("unknown", detail),
        repair: DiagnosticCheck::new(
            "unsupported",
            "reparo não implementado/validado nesta revisão",
        ),
        rollback: DiagnosticCheck::new("unsupported", "nenhum rollback é anunciado"),
    }
}

fn pacman_diagnosis() -> ProviderDiagnosis {
    let installation = if Path::new(PACMAN).is_file() {
        match query_local_package_with_executable(PACMAN, "pacman") {
            Ok(Some(package)) => DiagnosticCheck::new(
                "ok",
                format!("base local acessível; pacman {}", package.version),
            ),
            Ok(None) => DiagnosticCheck::new(
                "degraded",
                "pacman existe, mas pacote pacman não consta na base local",
            ),
            Err(error) => DiagnosticCheck::new(
                "degraded",
                format!("consulta da base local falhou: {error}"),
            ),
        }
    } else {
        command_check(PACMAN, "pacman")
    };
    let source_health =
        match sync_database_state(Path::new("/var/lib/pacman/sync"), now(), 7 * 86_400) {
            Ok(unify_providers::pacman::SyncDatabaseState::Current { oldest_age_secs }) => {
                DiagnosticCheck::new(
                    "ok",
                    format!("base sync dentro da validade há {oldest_age_secs}s"),
                )
            }
            Ok(unify_providers::pacman::SyncDatabaseState::Missing) => {
                DiagnosticCheck::new("degraded", "base sync ausente; reparo limitado disponível")
            }
            Ok(unify_providers::pacman::SyncDatabaseState::Stale { oldest_age_secs }) => {
                DiagnosticCheck::new(
                    "degraded",
                    format!("base sync obsoleta há {oldest_age_secs}s; reparo limitado disponível"),
                )
            }
            Err(error) => DiagnosticCheck::new(
                "unknown",
                format!("estado da base sync não verificado: {error:#}"),
            ),
        };
    let repair = if installation.status == "unavailable" {
        DiagnosticCheck::new("unsupported", "host sem Pacman tradicional suportado")
    } else {
        DiagnosticCheck::new(
            "requires_authorization",
            "somente refresh da base sync via pacman -Sy, com plano, fingerprint e Polkit",
        )
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::Pacman, Scope::System),
        installation,
        source_health,
        repair,
        rollback: DiagnosticCheck::new(
            "not_guaranteed",
            "o estado anterior da base sync não é restaurado; nenhum rollback global é anunciado",
        ),
    }
}

fn flatpak_diagnosis(scope: Scope) -> ProviderDiagnosis {
    let executable_missing = !Path::new(FLATPAK).is_file();
    let installation = if executable_missing {
        command_check(FLATPAK, "flatpak")
    } else {
        match repair_dry_run_direct(FLATPAK, scope) {
            Ok(result) if result.clean => DiagnosticCheck::new(
                "ok",
                "flatpak repair --dry-run não encontrou inconsistências",
            ),
            Ok(result) => DiagnosticCheck::new(
                "degraded",
                format!("dry-run relatou achados: {}", result.findings.join("; ")),
            ),
            Err(error) => DiagnosticCheck::new(
                "unknown",
                format!("dry-run read-only indisponível: {error}"),
            ),
        }
    };
    let source_health = if executable_missing {
        command_check(FLATPAK, "flatpak")
    } else {
        match remotes_direct(FLATPAK, scope) {
            Ok(remotes) if remotes.is_empty() => {
                DiagnosticCheck::new("degraded", "nenhum remote configurado")
            }
            Ok(remotes) => DiagnosticCheck::new(
                "ok",
                format!("remotes configurados: {}", remotes.join(", ")),
            ),
            Err(error) => {
                DiagnosticCheck::new("unknown", format!("consulta de remotes falhou: {error}"))
            }
        }
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::Flatpak, scope),
        installation,
        source_health,
        repair: DiagnosticCheck::new(
            "unsupported",
            "nenhum reparo Flatpak mutável é oferecido nesta revisão",
        ),
        rollback: DiagnosticCheck::new("unsupported", "nenhum rollback Flatpak é anunciado"),
    }
}

fn apt_diagnosis() -> ProviderDiagnosis {
    let installation = if !Path::new(APT_GET).is_file()
        || !Path::new("/usr/bin/dpkg-query").is_file()
    {
        DiagnosticCheck::new(
            "unavailable",
            format!("apt-get/dpkg-query ausente em {APT_GET} ou /usr/bin/dpkg-query"),
        )
    } else if let Some(lock) = apt_locks_busy(&[
        Path::new(APT_LOCK_FRONTEND),
        Path::new(APT_LOCK_DPKG),
        Path::new(APT_LOCK_LISTS),
        Path::new(APT_LOCK_ARCHIVES),
    ]) {
        DiagnosticCheck::new(
            "degraded",
            format!(
                "lock fcntl nativo atualmente retido em {}; Unify não remove esse lock",
                lock.display()
            ),
        )
    } else {
        DiagnosticCheck::new(
            "ok",
            "apt-get/dpkg-query disponíveis e nenhum lock fcntl nativo retido no momento da leitura",
        )
    };
    let source_health = match std::fs::read_dir("/var/lib/apt/lists") {
        Ok(mut entries) => {
            if entries.any(|entry| {
                entry
                    .map(|entry| entry.file_name().to_string_lossy() != "lock")
                    .unwrap_or(false)
            }) {
                DiagnosticCheck::new("ok", "índices APT presentes; planejamento revalida simulação nativa antes da transação")
            } else {
                DiagnosticCheck::new(
                    "degraded",
                    "nenhum índice APT encontrado em /var/lib/apt/lists",
                )
            }
        }
        Err(error) => {
            DiagnosticCheck::new("unknown", format!("índices APT não verificados: {error}"))
        }
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::Apt, Scope::System),
        installation,
        source_health,
        repair: DiagnosticCheck::new(
            "unsupported",
            "nenhum reparo APT mutável é oferecido nesta revisão",
        ),
        rollback: DiagnosticCheck::new(
            "not_guaranteed",
            "transações APT/dpkg não têm rollback automático anunciado pelo Unify",
        ),
    }
}

fn dnf_diagnosis() -> ProviderDiagnosis {
    let installation = if !Path::new(DNF_BIN).is_file() || !Path::new("/usr/bin/rpm").is_file() {
        DiagnosticCheck::new(
            "unavailable",
            format!("dnf/rpm ausente em {DNF_BIN} ou /usr/bin/rpm"),
        )
    } else if let Some(lock) = dnf_locks_busy(&DNF_SYSTEM_REPO_LOCKS.map(Path::new)) {
        DiagnosticCheck::new(
            "degraded",
            format!(
                "lock fcntl do repositório de sistema DNF retido em {}; Unify não remove esse lock",
                lock.display()
            ),
        )
    } else {
        DiagnosticCheck::new(
            "ok",
            "dnf/rpm disponíveis e lock do repositório de sistema livre no momento da leitura",
        )
    };
    let source_health = match std::fs::read_dir("/etc/yum.repos.d") {
        Ok(mut entries) => {
            if entries.any(|entry| {
                entry
                    .map(|entry| entry.path().extension().is_some_and(|ext| ext == "repo"))
                    .unwrap_or(false)
            }) {
                DiagnosticCheck::new("ok", "repositórios DNF declarados; planejamento revalida resolução nativa antes da transação")
            } else {
                DiagnosticCheck::new(
                    "degraded",
                    "nenhum arquivo .repo encontrado em /etc/yum.repos.d",
                )
            }
        }
        Err(error) => DiagnosticCheck::new(
            "unknown",
            format!("repositórios DNF não verificados: {error}"),
        ),
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::Dnf, Scope::System),
        installation,
        source_health,
        repair: DiagnosticCheck::new(
            "unsupported",
            "nenhum reparo DNF mutável é oferecido nesta revisão",
        ),
        rollback: DiagnosticCheck::new(
            "not_guaranteed",
            "transações DNF/RPM não têm rollback automático anunciado pelo Unify",
        ),
    }
}

fn zypper_diagnosis() -> ProviderDiagnosis {
    let installation = if !Path::new(ZYPPER_BIN).is_file() || !Path::new("/usr/bin/rpm").is_file() {
        DiagnosticCheck::new(
            "unavailable",
            format!("zypper/rpm ausente em {ZYPPER_BIN} ou /usr/bin/rpm"),
        )
    } else if let Some(lock) = zypper_locks_busy(&ZYPPER_SYSTEM_LOCKS.map(Path::new)) {
        DiagnosticCheck::new(
            "degraded",
            format!(
                "lock nativo libzypp retido em {}; Unify não remove esse lock",
                lock.display()
            ),
        )
    } else {
        DiagnosticCheck::new(
            "ok",
            "zypper/rpm disponíveis e lock nativo livre no momento da leitura",
        )
    };
    let source_health = match std::fs::read_dir("/etc/zypp/repos.d") {
        Ok(mut entries) => {
            if entries.any(|entry| {
                entry
                    .map(|entry| entry.path().extension().is_some_and(|ext| ext == "repo"))
                    .unwrap_or(false)
            }) {
                DiagnosticCheck::new("ok", "repositórios Zypper declarados; planejamento revalida resolução nativa antes da transação")
            } else {
                DiagnosticCheck::new(
                    "degraded",
                    "nenhum arquivo .repo encontrado em /etc/zypp/repos.d",
                )
            }
        }
        Err(error) => DiagnosticCheck::new(
            "unknown",
            format!("repositórios Zypper não verificados: {error}"),
        ),
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::Zypper, Scope::System),
        installation,
        source_health,
        repair: DiagnosticCheck::new(
            "unsupported",
            "nenhum reparo Zypper mutável é oferecido nesta revisão",
        ),
        rollback: DiagnosticCheck::new(
            "not_guaranteed",
            "transações Zypper/RPM não têm rollback automático anunciado pelo Unify",
        ),
    }
}

fn appimage_diagnosis() -> ProviderDiagnosis {
    let uid = caller_uid().unwrap_or(0);
    let installation = match lookup_host_user_account(uid) {
        Ok(account) => match diagnose_managed_installation(&account.home, uid) {
            Ok(diag)
                if diag.malformed == 0
                    && diag.missing_artifacts == 0
                    && diag.missing_launchers == 0 =>
            {
                DiagnosticCheck::new(
                    "ok",
                    format!("{} instalações gerenciadas íntegras", diag.valid),
                )
            }
            Ok(diag) => DiagnosticCheck::new(
                "degraded",
                format!(
                    "{} válidas, {} malformadas, {} sem artefato, {} sem launcher",
                    diag.valid, diag.malformed, diag.missing_artifacts, diag.missing_launchers
                ),
            ),
            Err(error) => DiagnosticCheck::new(
                "unknown",
                format!("diagnóstico gerenciado falhou: {error:#}"),
            ),
        },
        Err(error) => DiagnosticCheck::new("unknown", error),
    };
    ProviderDiagnosis {
        source: unify_core::Source::new(ProviderId::AppImage, Scope::User),
        installation,
        source_health: DiagnosticCheck::new(
            "unknown",
            "não há fonte global nativa; origens são arquivo/URL byte-exatos registrados por instalação",
        ),
        repair: DiagnosticCheck::new("unsupported", "nenhum reparo AppImage mutável é oferecido nesta revisão"),
        rollback: DiagnosticCheck::new("unsupported", "backup interno existe para atualização, mas não há rollback público/anunciado"),
    }
}

pub(crate) fn run_diagnose(inventory: InventoryDiagnostics) -> Result<CommandOutput> {
    let mut providers = vec![
        pacman_diagnosis(),
        flatpak_diagnosis(Scope::User),
        flatpak_diagnosis(Scope::System),
        appimage_diagnosis(),
        apt_diagnosis(),
        dnf_diagnosis(),
        zypper_diagnosis(),
        unsupported_row(
            ProviderId::Snap,
            Scope::System,
            "provider de inventário; lifecycle/reparo não validado",
        ),
        unsupported_row(
            ProviderId::DesktopEntry,
            Scope::User,
            "metadado passivo; não há reparo de aplicação",
        ),
    ];
    for row in &mut providers {
        if row.installation.detail == "instalação ausente em " {
            row.installation = DiagnosticCheck::new("unknown", "não inspecionado nesta revisão");
        }
    }
    let service = service_diagnostic();
    let data = DiagnoseData {
        inventory,
        service,
        providers,
    };
    let mut human = format!(
        "inventário: integridade {}\nserviço: {} — {}\n",
        printable(&data.inventory.integrity_check.join("; ")),
        data.service.status,
        printable(&data.service.detail)
    );
    for row in &data.providers {
        human.push_str(&format!(
            "{}/{}: instalação={} fonte={} reparo={} rollback={}\n",
            row.source.provider.as_str(),
            row.source.scope.as_str(),
            row.installation.status,
            row.source_health.status,
            row.repair.status,
            row.rollback.status
        ));
    }
    Ok(CommandOutput {
        data: serde_json::to_value(data)?,
        human,
        failed: false,
    })
}

#[derive(Serialize)]
struct CatalogData {
    provider: ProviderId,
    scope: Scope,
    term: String,
    remote: Option<String>,
    results: Vec<CatalogEntry>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum CatalogEntry {
    Apt(AptSearchResult),
    Dnf(DnfSearchResult),
    Zypper(ZypperSearchResult),
    Snap(SnapSearchResult),
    Pacman(PacmanSearchResult),
    Flatpak { reference: String },
}

pub(crate) fn run_catalog(command: &CatalogCommand) -> Result<CommandOutput> {
    match command {
        CatalogCommand::Apt { term } => {
            require_executable(APT_CACHE, "apt")?;
            let results = query_apt_search(term)
                .map_err(anyhow::Error::msg)?
                .into_iter()
                .map(CatalogEntry::Apt)
                .collect();
            let data = CatalogData {
                provider: ProviderId::Apt,
                scope: Scope::System,
                term: term.clone(),
                remote: None,
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Apt(row) = row else {
                    continue;
                };
                human.push_str(&format!(
                    "{}	{}
",
                    row.name,
                    printable(&row.summary)
                ));
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
        CatalogCommand::Dnf { term } => {
            require_executable(DNF_BIN, "dnf")?;
            let results = query_dnf_search(term)
                .map_err(anyhow::Error::msg)?
                .into_iter()
                .map(CatalogEntry::Dnf)
                .collect();
            let data = CatalogData {
                provider: ProviderId::Dnf,
                scope: Scope::System,
                term: term.clone(),
                remote: None,
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Dnf(row) = row else {
                    continue;
                };
                human.push_str(&format!("{}\t{}\n", row.name, printable(&row.summary)));
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
        CatalogCommand::Zypper { term } => {
            require_executable(ZYPPER_BIN, "zypper")?;
            let results = query_zypper_search(term)
                .map_err(anyhow::Error::msg)?
                .into_iter()
                .map(CatalogEntry::Zypper)
                .collect();
            let data = CatalogData {
                provider: ProviderId::Zypper,
                scope: Scope::System,
                term: term.clone(),
                remote: None,
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Zypper(row) = row else {
                    continue;
                };
                human.push_str(&format!("{}\t{}\n", row.name, printable(&row.summary)));
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
        CatalogCommand::Snap { term } => {
            if !Path::new(unify_providers::snap::SNAPD_SOCKET).exists() {
                return Err(cli_error(
                    ErrorCode::ProviderServiceUnavailable,
                    "socket snapd /run/snapd.socket indisponível; nenhuma busca foi executada",
                    false,
                    3,
                ));
            }
            let results = query_snap_search(term)
                .map_err(anyhow::Error::msg)?
                .into_iter()
                .map(CatalogEntry::Snap)
                .collect();
            let data = CatalogData {
                provider: ProviderId::Snap,
                scope: Scope::System,
                term: term.clone(),
                remote: None,
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Snap(row) = row else {
                    continue;
                };
                human.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    row.name,
                    row.version,
                    printable(&row.publisher),
                    printable(&row.summary)
                ));
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
        CatalogCommand::Pacman { term } => {
            require_executable(PACMAN, "pacman")?;
            ensure!(
                !term.trim().is_empty() && term.len() <= 128 && !term.chars().any(char::is_control),
                "termo de busca Pacman inválido"
            );
            let results = query_sync_search(term, None)?
                .into_iter()
                .map(CatalogEntry::Pacman)
                .collect();
            let data = CatalogData {
                provider: ProviderId::Pacman,
                scope: Scope::System,
                term: term.clone(),
                remote: None,
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Pacman(row) = row else {
                    continue;
                };
                human.push_str(&format!(
                    "{}/{}\t{}{}\n",
                    row.repository,
                    row.name,
                    row.version,
                    if row.installed { " [instalado]" } else { "" }
                ));
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
        CatalogCommand::Flatpak {
            scope,
            remote,
            term,
        } => {
            ensure!(
                !term.trim().is_empty() && term.len() <= 128 && !term.chars().any(char::is_control),
                "termo de busca Flatpak inválido"
            );
            require_executable(FLATPAK, "flatpak")?;
            let scope_value = scope.scope();
            let refs = query_remote_refs_direct(FLATPAK, scope_value, remote)
                .map_err(anyhow::Error::msg)?;
            let needle = term.to_ascii_lowercase();
            let results = refs
                .into_iter()
                .filter(|reference| reference.to_ascii_lowercase().contains(&needle))
                .map(|reference| CatalogEntry::Flatpak { reference })
                .collect();
            let data = CatalogData {
                provider: ProviderId::Flatpak,
                scope: scope_value,
                term: term.clone(),
                remote: Some(remote.clone()),
                results,
            };
            let mut human = String::new();
            for row in &data.results {
                let CatalogEntry::Flatpak { reference } = row else {
                    continue;
                };
                human.push_str(reference);
                human.push('\n');
            }
            Ok(CommandOutput {
                data: serde_json::to_value(data)?,
                human,
                failed: false,
            })
        }
    }
}

fn plan_summary(plan: &OperationPlan) -> String {
    let mut output = format!(
        "plano {}: {} {} alvo={}\n",
        plan.id,
        plan.target.source.provider.as_str(),
        match plan.action {
            OperationAction::Install => "install",
            OperationAction::Update => "update",
            OperationAction::Remove => "remove",
            OperationAction::Repair => "repair",
        },
        plan.target.key()
    );
    output.push_str("efeitos:\n");
    for effect in &plan.effects {
        output.push_str(&format!(
            "- {}: {}\n",
            effect.kind,
            printable(&effect.description)
        ));
    }
    output.push_str("precondições:\n");
    for precondition in &plan.preconditions {
        output.push_str(&format!(
            "- {}: {}\n",
            precondition.kind,
            printable(&precondition.description)
        ));
    }
    output
}

pub(crate) fn run_plan(command: &PlanCommand) -> Result<CommandOutput> {
    let plan = match command {
        PlanCommand::Apt { action } => apt_plan(action)?,
        PlanCommand::Dnf { action } => dnf_plan(action)?,
        PlanCommand::Zypper { action } => zypper_plan(action)?,
        PlanCommand::Snap { action } => snap_plan(action)?,
        PlanCommand::Pacman { action } => pacman_plan(action)?,
        PlanCommand::Flatpak { scope, action } => flatpak_plan(action, scope.scope())?,
        PlanCommand::Appimage { action } => appimage_plan(action)?,
    };
    let mut human = plan_summary(&plan);
    human.push_str(
        "Para capturar o contrato use `unify --json plan ... > plano.json`; execute somente com `unify submit plano.json --yes` após revisar os efeitos.\n",
    );
    Ok(CommandOutput {
        data: serde_json::json!({"plan": plan}),
        human,
        failed: false,
    })
}

fn extract_plan(text: &str) -> Result<OperationPlan> {
    let value: serde_json::Value = serde_json::from_str(text).context("plano JSON inválido")?;
    if let Some(plan) = value.get("data").and_then(|data| data.get("plan")) {
        return serde_json::from_value(plan.clone()).context("plano no envelope inválido");
    }
    if let Some(plan) = value.get("plan") {
        return serde_json::from_value(plan.clone()).context("plano inválido");
    }
    serde_json::from_value(value).context("arquivo não contém um plano conhecido")
}

fn resource_key_for_plan(plan: &OperationPlan) -> Result<String> {
    match plan.target.source.provider {
        ProviderId::Apt if plan.target.source.scope == Scope::System => {
            Ok(APT_SYSTEM_RESOURCE_KEY.into())
        }
        ProviderId::Dnf if plan.target.source.scope == Scope::System => {
            Ok(DNF_SYSTEM_RESOURCE_KEY.into())
        }
        ProviderId::Zypper if plan.target.source.scope == Scope::System => {
            Ok(ZYPPER_SYSTEM_RESOURCE_KEY.into())
        }
        ProviderId::Snap if plan.target.source.scope == Scope::System => {
            Ok(SNAP_SYSTEM_RESOURCE_KEY.into())
        }
        ProviderId::Pacman if plan.target.source.scope == Scope::System => {
            Ok(PACMAN_SYSTEM_RESOURCE_KEY.into())
        }
        ProviderId::Flatpak => match plan.target.source.scope {
            Scope::System => Ok(FLATPAK_SYSTEM_RESOURCE_KEY.into()),
            Scope::User => {
                let uid = plan
                    .target
                    .owner_uid
                    .filter(|uid| *uid != 0)
                    .context("plano Flatpak user sem owner_uid válido")?;
                Ok(flatpak_user_resource_key(uid))
            }
        },
        ProviderId::AppImage if plan.target.source.scope == Scope::User => {
            let uid = plan
                .target
                .owner_uid
                .filter(|uid| *uid != 0)
                .context("plano AppImage sem owner_uid válido")?;
            Ok(appimage_user_resource_key(uid))
        }
        provider => Err(cli_error(
            ErrorCode::InvalidUsage,
            format!(
                "comando indisponível: provider/escopo {} {} não possui execução CLI validada nesta revisão; nenhuma operação foi enviada",
                provider.as_str(),
                plan.target.source.scope.as_str()
            ),
            false,
            2,
        )),
    }
}

struct IpcClient {
    runtime: tokio::runtime::Runtime,
    connection: zbus::Connection,
}

impl IpcClient {
    fn new() -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("criar runtime Tokio")?;
        let connection = runtime
            .block_on(zbus::Connection::system())
            .map_err(|error| {
                fatal_error(
                    ErrorCode::ProviderServiceUnavailable,
                    actionable_ipc_diagnostic(&format!(
                        "serviço dev.unify.Manager1 indisponível: {error}"
                    )),
                    true,
                )
            })?;
        Ok(Self {
            runtime,
            connection,
        })
    }

    fn call(&self, method: &str, argument: &str) -> Result<String> {
        self.runtime
            .block_on(async {
                let proxy =
                    zbus::Proxy::new(&self.connection, IPC_NAME, IPC_PATH, IPC_NAME).await?;
                proxy.call(method, &(argument,)).await
            })
            .map_err(|error| {
                let text = format!("chamada IPC {method}: {error}");
                if text.contains("AccessDenied") || text.contains("not authorized") {
                    fatal_error(
                        ErrorCode::ProviderAuthorizationDenied,
                        actionable_ipc_diagnostic(&text),
                        false,
                    )
                } else {
                    fatal_error(
                        ErrorCode::ProviderServiceUnavailable,
                        actionable_ipc_diagnostic(&text),
                        true,
                    )
                }
            })
    }
}

fn wait_terminal(
    client: &IpcClient,
    operation_id: &str,
    timeout_secs: u64,
) -> Result<(OperationView, Vec<String>, bool)> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut progress = Vec::new();
    let mut last = String::new();
    loop {
        let text = match client.call("GetOperation", operation_id) {
            Ok(text) => text,
            Err(error) => {
                let detail = format!("{error:#}");
                if detail.contains("operação inexistente")
                    || detail.contains("AccessDenied")
                    || detail.contains("autoriz")
                {
                    return Err(error);
                }
                if Instant::now() >= deadline {
                    return Err(error);
                }
                if last != "ipc_unavailable" {
                    progress.push("ipc_unavailable".into());
                    last = "ipc_unavailable".into();
                }
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
        };
        let view: OperationView = serde_json::from_str(&text).context("OperationView inválida")?;
        let state = match view.outcome_detail.as_deref() {
            Some(detail) if !detail.is_empty() => {
                format!("{}/{} [{}]", view.status, view.phase, detail)
            }
            _ => format!("{}/{}", view.status, view.phase),
        };
        if state != last {
            progress.push(state.clone());
            last = state.clone();
        }
        let terminal = matches!(
            view.status.as_str(),
            "SuccessConfirmed" | "Failed" | "Cancelled" | "PartialFailure"
        );
        if terminal {
            let failed = view.status != "SuccessConfirmed";
            return Ok((view, progress, failed));
        }
        if Instant::now() >= deadline {
            return Err(fatal_error(
                ErrorCode::ProviderTimeout,
                format!(
                    "timeout aguardando operação {operation_id}; último estado {state}; use `unify operation wait {operation_id}` para reconectar"
                ),
                true,
            ));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn default_idempotency_key(plan: &OperationPlan) -> String {
    let mut random = [0u8; 8];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = file.read_exact(&mut random);
    }
    format!("unify-cli-{}-{}", plan.id, hex_encode(&random))
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut output, byte| {
        let _ = write!(output, "{byte:02x}");
        output
    })
}

fn confirm_plan(plan: &OperationPlan, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(cli_error(
            ErrorCode::InvalidUsage,
            "confirmação obrigatória: revise o plano e repita `unify submit` com --yes; nenhuma operação foi enviada",
            false,
            2,
        ));
    }
    eprintln!("{}", plan_summary(plan));
    eprint!("Digite o identificador exato do plano para confirmar: ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    ensure!(
        answer.trim() == plan.id,
        "confirmação diverge do plano; nenhuma operação foi enviada"
    );
    Ok(())
}

#[derive(Serialize)]
struct SubmitData {
    submission: serde_json::Value,
    operation: Option<OperationView>,
    progress: Vec<String>,
}

pub(crate) fn run_submit(args: &SubmitArgs) -> Result<CommandOutput> {
    let text = std::fs::read_to_string(&args.plan_file).map_err(|error| {
        usage_error(format!(
            "não foi possível ler plano {}: {error}",
            args.plan_file.display()
        ))
    })?;
    let plan = extract_plan(&text)?;
    if plan.expires_at <= now() {
        return Err(cli_error(
            ErrorCode::InvalidUsage,
            "plano expirado; gere um novo plano com `unify plan`; nenhuma operação foi enviada",
            false,
            2,
        ));
    }
    confirm_plan(&plan, args.yes)?;
    let confirmation = PlanConfirmation {
        plan_id: plan.id.clone(),
        effects_fingerprint: plan.effects_fingerprint.clone(),
        confirmed_at: now(),
    };
    let request = SubmitPlannedOperationRequest {
        schema_version: unify_ipc::IPC_SCHEMA_VERSION,
        idempotency_key: args
            .idempotency_key
            .clone()
            .unwrap_or_else(|| default_idempotency_key(&plan)),
        plan,
        confirmation,
        resource_key: String::new(),
    };
    let request = SubmitPlannedOperationRequest {
        resource_key: resource_key_for_plan(&request.plan)?,
        ..request
    };
    let encoded = serde_json::to_string(&request)?;
    let client = IpcClient::new()?;
    let submission_text = client.call("SubmitPlannedOperation", &encoded)?;
    let submission: serde_json::Value =
        serde_json::from_str(&submission_text).context("resposta de submissão inválida")?;
    let operation_id = submission
        .get("operation_id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    let (operation, progress, failed) = if args.wait {
        let id = operation_id
            .as_deref()
            .context("submissão sem operation_id")?;
        let (view, progress, failed) = wait_terminal(&client, id, args.timeout_secs)?;
        (Some(view), progress, failed)
    } else {
        (None, Vec::new(), false)
    };
    let data = SubmitData {
        submission,
        operation: operation.clone(),
        progress,
    };
    let mut human = String::new();
    if let Some(view) = &operation {
        human.push_str(&format!(
            "operação {}: {} ({}) progresso={}\n",
            view.operation_id,
            view.status,
            view.phase,
            data.progress.join(" -> ")
        ));
    } else {
        human.push_str(&format!(
            "operação enfileirada: {}; acompanhe/reconecte com `unify operation wait {}`\n",
            operation_id.clone().unwrap_or_default(),
            operation_id.unwrap_or_default()
        ));
    }
    Ok(CommandOutput {
        data: serde_json::to_value(data)?,
        human,
        failed,
    })
}

pub(crate) fn run_operation(command: &OperationCommand) -> Result<CommandOutput> {
    let client = IpcClient::new()?;
    match command {
        OperationCommand::List { limit } => {
            let text = client.call("ListOperations", &limit.to_string())?;
            let operations: serde_json::Value = serde_json::from_str(&text)?;
            let mut human = String::new();
            if let Some(rows) = operations.as_array() {
                for operation in rows {
                    human.push_str(&format!(
                        "{}	{}	{}	{}	{}
",
                        operation["operation_id"].as_str().unwrap_or("?"),
                        operation["action"].as_str().unwrap_or("?"),
                        operation["target_key"].as_str().unwrap_or("?"),
                        operation["status"].as_str().unwrap_or("?"),
                        operation["outcome_detail"].as_str().unwrap_or("")
                    ));
                }
            }
            Ok(CommandOutput {
                data: serde_json::json!({"operations": operations}),
                human,
                failed: false,
            })
        }
        OperationCommand::Get { operation_id } => {
            let text = client.call("GetOperation", operation_id)?;
            let operation: serde_json::Value = serde_json::from_str(&text)?;
            Ok(CommandOutput {
                data: serde_json::json!({"operation": operation.clone(), "progress": []}),
                human: format!(
                    "{}: {} ({}) cancelamento={}\n",
                    operation["operation_id"].as_str().unwrap_or(operation_id),
                    operation["status"].as_str().unwrap_or("desconhecido"),
                    operation["phase"].as_str().unwrap_or("desconhecido"),
                    operation["cancel_requested"].as_bool().unwrap_or(false)
                ),
                failed: false,
            })
        }
        OperationCommand::Wait {
            operation_id,
            timeout_secs,
        } => {
            let (view, progress, failed) = wait_terminal(&client, operation_id, *timeout_secs)?;
            Ok(CommandOutput {
                data: serde_json::json!({"operation": view.clone(), "progress": progress}),
                human: format!(
                    "{}: {} ({}) progresso={}\n",
                    view.operation_id,
                    view.status,
                    view.phase,
                    progress.join(" -> ")
                ),
                failed,
            })
        }
        OperationCommand::Cancel { operation_id } => {
            let text = client.call("CancelOperation", operation_id)?;
            let operation: serde_json::Value = serde_json::from_str(&text)?;
            let outcome = operation["outcome"].as_str().unwrap_or("desconhecido");
            Ok(CommandOutput {
                data: serde_json::json!({"operation": operation, "progress": []}),
                human: format!("cancelamento de {operation_id}: {outcome}\n"),
                failed: false,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unify_core::{fingerprint_effects, fingerprint_installation, PLAN_SCHEMA_VERSION};

    fn test_plan() -> OperationPlan {
        let target = Installation::new(ProviderId::Pacman, Scope::System, "pkg", "pkg");
        let effects = vec![PlannedEffect {
            kind: "test".into(),
            description: "efeito".into(),
            reversible: false,
        }];
        OperationPlan {
            schema_version: PLAN_SCHEMA_VERSION,
            id: "plan-test".into(),
            action: OperationAction::Install,
            target: target.clone(),
            created_at: 1,
            expires_at: 100,
            from_version: None,
            to_version: None,
            effects: effects.clone(),
            preconditions: Vec::new(),
            confidence: PlanConfidence::ProviderReported,
            state_fingerprint: fingerprint_installation(&target),
            effects_fingerprint: fingerprint_effects(&effects),
        }
    }

    #[test]
    fn extract_plan_accepts_envelope_and_rejects_unknown_shape() {
        let plan = test_plan();
        let envelope = serde_json::json!({"data": {"plan": plan.clone()}});
        assert_eq!(
            extract_plan(&serde_json::to_string(&envelope).unwrap())
                .unwrap()
                .id,
            "plan-test"
        );
        assert!(extract_plan("{}").is_err());
    }

    #[test]
    fn resource_keys_cover_validated_system_providers() {
        let plan = test_plan();
        assert_eq!(
            resource_key_for_plan(&plan).unwrap(),
            PACMAN_SYSTEM_RESOURCE_KEY
        );
        let mut apt = plan.clone();
        apt.target.source.provider = ProviderId::Apt;
        assert_eq!(
            resource_key_for_plan(&apt).unwrap(),
            APT_SYSTEM_RESOURCE_KEY
        );
        let mut dnf = plan.clone();
        dnf.target.source.provider = ProviderId::Dnf;
        assert_eq!(
            resource_key_for_plan(&dnf).unwrap(),
            DNF_SYSTEM_RESOURCE_KEY
        );
        let mut zypper = plan.clone();
        zypper.target.source.provider = ProviderId::Zypper;
        assert_eq!(
            resource_key_for_plan(&zypper).unwrap(),
            ZYPPER_SYSTEM_RESOURCE_KEY
        );
        let mut snap = plan.clone();
        snap.target.source.provider = ProviderId::Snap;
        assert_eq!(
            resource_key_for_plan(&snap).unwrap(),
            SNAP_SYSTEM_RESOURCE_KEY
        );
        let mut unsupported = plan;
        unsupported.target.source.provider = ProviderId::DesktopEntry;
        assert!(resource_key_for_plan(&unsupported).is_err());
    }
}
