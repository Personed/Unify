mod management;
mod metadata;

use anyhow::{bail, ensure, Context, Result};
use clap::{Parser, Subcommand};
use rustix::process::{getegid, geteuid, getgid, getuid};
use serde::Serialize;
use std::{
    env,
    io::{self, BufWriter, Write},
    path::PathBuf,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};
use unify_core::{
    AvailabilityState, BackendDescription, BackendKind, Envelope, ErrorCode, IdentityIndex,
    Provider, ProviderAvailability, ProviderId, PublicError, ResponseStatus, Scope, Source,
};
use unify_inventory::{
    watch::{sleep_with_cancel, PollingWatcher, WatchCancellation, WatchLimits},
    InstalledApplication, Inventory,
};
use unify_providers::{
    native_capabilities, AppImages, DesktopEntries, Distribution, NativeQuery, QueryError,
    SnapQuery, ZypperQuery,
};

#[derive(Parser)]
#[command(
    version,
    about = "Inventário de aplicativos Linux de múltiplas origens"
)]
struct Cli {
    /// Caminho do inventário SQLite privado.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// Exibe a saída como JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Consulta as fontes locais e atualiza o inventário.
    Scan {
        /// Diretório de AppImages. Pode ser repetido e substitui os padrões.
        #[arg(long, value_name = "DIRETÓRIO")]
        appimage_dir: Vec<PathBuf>,
        /// Manifesto TOML explícito de identidades. Pode ser repetido.
        #[arg(long, value_name = "ARQUIVO")]
        manifest: Vec<PathBuf>,
        /// Catálogo AppStream XML ou DEP-11 YAML, opcionalmente gzip.
        #[arg(long, value_name = "ARQUIVO")]
        appstream: Vec<PathBuf>,
    },
    /// Observa raízes limitadas e reconcilia mudanças por scan completo.
    Watch {
        /// Diretório de AppImages. Pode ser repetido e substitui os padrões.
        #[arg(long, value_name = "DIRETÓRIO")]
        appimage_dir: Vec<PathBuf>,
        /// Manifesto TOML explícito de identidades. Pode ser repetido.
        #[arg(long, value_name = "ARQUIVO")]
        manifest: Vec<PathBuf>,
        /// Catálogo AppStream XML ou DEP-11 YAML, opcionalmente gzip.
        #[arg(long, value_name = "ARQUIVO")]
        appstream: Vec<PathBuf>,
        /// Intervalo mínimo entre observações de metadados.
        #[arg(long, default_value_t = 2000)]
        poll_interval_ms: u64,
        /// Janela para agrupar rajadas antes da reconciliação.
        #[arg(long, default_value_t = 750)]
        debounce_ms: u64,
        /// Máximo de eventos preservados por lote antes de declarar perda.
        #[arg(long, default_value_t = 256)]
        max_batch_events: usize,
        /// Limite de ciclos para execução controlada; sem ele, aguarda interrupção.
        #[arg(long, value_name = "N")]
        max_cycles: Option<u64>,
    },
    /// Pesquisa catálogos de providers com seleção explícita.
    Catalog {
        #[command(subcommand)]
        command: management::CatalogCommand,
    },
    /// Cria um plano versionado sem executar a operação.
    Plan {
        #[command(subcommand)]
        command: management::PlanCommand,
    },
    /// Envia um plano revisado ao serviço IPC para execução autorizada.
    Submit(management::SubmitArgs),
    /// Consulta, acompanha/reconecta ou cancela operações duráveis.
    Operation {
        #[command(subcommand)]
        command: management::OperationCommand,
    },
    /// Lista os aplicativos do último inventário.
    List,
    /// Exibe a disponibilidade e as capacidades de cada provider.
    Providers,
    /// Verifica somente a integridade e o estado do inventário local.
    Doctor,
    /// Diagnostica inventário, instalação, fontes e serviço sem mutar o sistema.
    Diagnose,
    /// Pesquisa o inventário local por nome, identidade ou identificador nativo.
    Search { query: String },
    /// Exibe um aplicativo pelo ID exato mostrado em list.
    Info { id: String },
}

#[derive(Serialize)]
struct ScanReport {
    distribution: Distribution,
    sources: Vec<SourceReport>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct WatchReport {
    mode: &'static str,
    cycles_completed: u64,
    cancelled: bool,
    event_batches: usize,
    events_observed: usize,
    dropped_events: usize,
    observations: usize,
    max_entries_seen: usize,
    max_path_bytes: usize,
    limit_observations: usize,
    reconciliations: usize,
    reconciliation_failures: usize,
    limits: WatchLimits,
    last_scan: Option<ScanReport>,
}

#[derive(Serialize)]
struct SourceReport {
    source: Source,
    #[serde(flatten)]
    status: ScanStatus,
    last_success: Option<u64>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ScanStatus {
    Updated { installations: usize },
    Unavailable { availability: ProviderAvailability },
    Failed { error: PublicError },
}

fn scan_errors(report: &ScanReport) -> Vec<PublicError> {
    report
        .sources
        .iter()
        .filter_map(|source| match &source.status {
            ScanStatus::Failed { error } => Some(error.clone()),
            _ => None,
        })
        .collect()
}

#[derive(Serialize)]
struct ApplicationsData {
    applications: Vec<InstalledApplication>,
}

#[derive(Serialize)]
struct ProvidersData {
    providers: Vec<ProviderStatus>,
}

#[derive(Debug)]
pub(crate) struct CliError {
    code: ErrorCode,
    message: String,
    retryable: bool,
    exit_code: u8,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}

pub(crate) fn cli_error(
    code: ErrorCode,
    message: impl Into<String>,
    retryable: bool,
    exit_code: u8,
) -> anyhow::Error {
    CliError {
        code,
        message: message.into(),
        retryable,
        exit_code,
    }
    .into()
}

pub(crate) fn usage_error(message: impl Into<String>) -> anyhow::Error {
    cli_error(ErrorCode::InvalidUsage, message, false, 2)
}

pub(crate) fn fatal_error(
    code: ErrorCode,
    message: impl Into<String>,
    retryable: bool,
) -> anyhow::Error {
    cli_error(code, message, retryable, 3)
}

impl Action {
    const fn name(&self) -> &'static str {
        match self {
            Self::Catalog { .. } => "catalog",
            Self::Plan { .. } => "plan",
            Self::Submit(_) => "submit",
            Self::Operation { .. } => "operation",
            Self::Scan { .. } => "scan",
            Self::Watch { .. } => "watch",
            Self::List => "list",
            Self::Providers => "providers",
            Self::Doctor => "doctor",
            Self::Diagnose => "diagnose",
            Self::Search { .. } => "search",
            Self::Info { .. } => "info",
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    let command = cli.command.name();
    let out = io::stdout().lock();
    let mut out = BufWriter::new(out);
    match run(cli, &mut out).and_then(|status| {
        out.flush()?;
        Ok(status)
    }) {
        Ok(status) => status,
        Err(error) => {
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            {
                return ExitCode::SUCCESS;
            }
            let (public, exit_code) = public_failure(&error);
            if json {
                let envelope: Envelope<()> = Envelope::<()>::failure(command, public);
                if let Ok(encoded) = serde_json::to_string_pretty(&envelope) {
                    let _ = writeln!(out, "{encoded}");
                    let _ = out.flush();
                } else {
                    eprintln!("unify: erro fatal de serialização do contrato JSON");
                }
            } else {
                eprintln!("unify: {}", printable(&format!("{error:#}")));
            }
            ExitCode::from(exit_code)
        }
    }
}

fn public_failure(error: &anyhow::Error) -> (PublicError, u8) {
    if let Some(cli_error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<CliError>())
    {
        return (
            PublicError::new(cli_error.code, format!("{error:#}"), cli_error.retryable),
            cli_error.exit_code,
        );
    }
    if error.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
    }) {
        return (
            PublicError::new(ErrorCode::PermissionDenied, format!("{error:#}"), false),
            3,
        );
    }
    (
        PublicError::new(ErrorCode::InternalError, format!("{error:#}"), false),
        3,
    )
}

fn open_inventory(path: Option<PathBuf>) -> Result<Inventory> {
    let path = path.map_or_else(default_database, Ok)?;
    Inventory::open(&path).map_err(|error| {
        fatal_error(
            ErrorCode::InventoryUnavailable,
            format!("inventário {}: {error:#}", path.display()),
            true,
        )
    })
}

fn run(cli: Cli, out: &mut impl Write) -> Result<ExitCode> {
    if geteuid().is_root() || getuid() != geteuid() || getgid() != getegid() {
        return Err(cli_error(
            ErrorCode::PrivilegeProhibited,
            "execute o Unify como usuário comum, sem elevação de privilégios",
            false,
            2,
        ));
    }

    match cli.command {
        Action::Catalog { command } => {
            let output = management::run_catalog(&command)?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("catalog", ResponseStatus::Ok, &output.data, Vec::new()),
                )?;
            } else {
                write!(out, "{}", output.human)?;
            }
        }
        Action::Plan { command } => {
            let output = management::run_plan(&command)?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("plan", ResponseStatus::Ok, &output.data, Vec::new()),
                )?;
            } else {
                write!(out, "{}", output.human)?;
            }
        }
        Action::Submit(args) => {
            let output = management::run_submit(&args)?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new(
                        "submit",
                        if output.failed {
                            ResponseStatus::Failed
                        } else {
                            ResponseStatus::Ok
                        },
                        &output.data,
                        Vec::new(),
                    ),
                )?;
            } else {
                write!(out, "{}", output.human)?;
            }
            if output.failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Operation { command } => {
            let output = management::run_operation(&command)?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new(
                        "operation",
                        if output.failed {
                            ResponseStatus::Failed
                        } else {
                            ResponseStatus::Ok
                        },
                        &output.data,
                        Vec::new(),
                    ),
                )?;
            } else {
                write!(out, "{}", output.human)?;
            }
            if output.failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Scan {
            appimage_dir,
            manifest,
            appstream,
        } => {
            let mut inventory = open_inventory(cli.db.clone())?;
            let report = scan(&mut inventory, appimage_dir, manifest, appstream)?;
            let errors = scan_errors(&report);
            let response_status = if errors.is_empty() {
                ResponseStatus::Ok
            } else {
                ResponseStatus::PartialFailure
            };
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("scan", response_status, &report, errors),
                )?;
            } else {
                writeln!(out, "Distribuição: {:?}", report.distribution)?;
                for source in &report.sources {
                    match &source.status {
                        ScanStatus::Updated { installations } => writeln!(
                            out,
                            "{}  {} instalações",
                            source.source.key(),
                            installations
                        )?,
                        ScanStatus::Unavailable { availability } => writeln!(
                            out,
                            "{}  indisponível: {}",
                            source.source.key(),
                            printable(
                                availability
                                    .reason
                                    .as_deref()
                                    .unwrap_or("sem motivo informado")
                            )
                        )?,
                        ScanStatus::Failed { error } => writeln!(
                            out,
                            "{}  falha: {}",
                            source.source.key(),
                            printable(&error.message)
                        )?,
                    }
                }
                for warning in &report.warnings {
                    eprintln!("AppStream: {}", printable(warning));
                }
            }
            if response_status == ResponseStatus::PartialFailure {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Watch {
            appimage_dir,
            manifest,
            appstream,
            poll_interval_ms,
            debounce_ms,
            max_batch_events,
            max_cycles,
        } => {
            let mut inventory = open_inventory(cli.db.clone())?;
            let roots = watch_roots(&appimage_dir)?;
            let limits = WatchLimits {
                poll_interval_ms,
                debounce_ms,
                max_batch_events,
                ..WatchLimits::default()
            };
            limits.validate().map_err(|error| {
                usage_error(format!("limites do observador inválidos: {error:#}"))
            })?;
            let mut watcher = PollingWatcher::new(roots, limits.clone())
                .map_err(|error| usage_error(format!("observador inválido: {error:#}")))?;
            let cancellation = WatchCancellation::new();
            let handler_cancel = cancellation.clone();
            ctrlc::set_handler(move || handler_cancel.cancel()).map_err(|error| {
                fatal_error(
                    ErrorCode::InternalError,
                    format!("registrar interrupção do observador: {error}"),
                    false,
                )
            })?;
            let baseline = watcher.observe_once().map_err(|error| {
                fatal_error(
                    ErrorCode::InternalError,
                    format!("observação inicial: {error:#}"),
                    false,
                )
            })?;
            let initial = scan(
                &mut inventory,
                appimage_dir.clone(),
                manifest.clone(),
                appstream.clone(),
            )?;
            let report = watch_loop(
                &mut inventory,
                &mut watcher,
                cancellation,
                appimage_dir,
                manifest,
                appstream,
                max_cycles,
                limits,
                baseline,
                initial,
            )?;
            let errors = report
                .last_scan
                .as_ref()
                .map(scan_errors)
                .unwrap_or_default();
            let response_status = if errors.is_empty() {
                ResponseStatus::Ok
            } else {
                ResponseStatus::PartialFailure
            };
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("watch", response_status, &report, errors),
                )?;
            } else {
                writeln!(
                    out,
                    "observador {}: ciclos={} eventos={} lotes={} reconciliacoes={} perdas={}",
                    if report.cancelled {
                        "cancelado"
                    } else {
                        "concluído"
                    },
                    report.cycles_completed,
                    report.events_observed,
                    report.event_batches,
                    report.reconciliations,
                    report.dropped_events,
                )?;
            }
            if response_status == ResponseStatus::PartialFailure {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Providers => {
            let providers = provider_statuses();
            if cli.json {
                write_json(
                    out,
                    &Envelope::new(
                        "providers",
                        ResponseStatus::Ok,
                        ProvidersData {
                            providers: providers.clone(),
                        },
                        Vec::new(),
                    ),
                )?;
            } else {
                for provider in providers {
                    writeln!(
                        out,
                        "{}\t{}\tdiscovery={}\tsearch={}\tinfo={}\tcheck_updates={}\tinstall={}\tupdate={}\tremove={}\tdiagnose={}\trepair={}\trollback={}\tintegrity={}\tupdate_semantics={}",
                        provider.source.key(),
                        availability_text(&provider.availability),
                        provider.capabilities.discovery,
                        operation_name(provider.capabilities.search),
                        operation_name(provider.capabilities.information),
                        operation_name(provider.capabilities.check_updates),
                        operation_name(provider.capabilities.install),
                        operation_name(provider.capabilities.update),
                        operation_name(provider.capabilities.remove),
                        operation_name(provider.capabilities.diagnose),
                        operation_name(provider.capabilities.repair),
                        operation_name(provider.capabilities.rollback),
                        operation_name(provider.capabilities.integrity),
                        update_semantics_name(provider.capabilities.update_semantics),
                    )?;
                    if let Some(note) = &provider.capabilities.write_operations_note {
                        writeln!(out, "  escrita nativa: {}", printable(note))?;
                    }
                }
            }
        }
        Action::Doctor => {
            let inventory = open_inventory(cli.db.clone())?;
            let diagnostics = inventory.diagnostics().map_err(|error| {
                fatal_error(
                    ErrorCode::InventoryUnavailable,
                    format!("diagnóstico do inventário: {error:#}"),
                    true,
                )
            })?;
            let integrity_ok =
                diagnostics.integrity_check.len() == 1 && diagnostics.integrity_check[0] == "ok";
            if cli.json {
                let (response_status, errors) = if integrity_ok {
                    (ResponseStatus::Ok, Vec::new())
                } else {
                    (
                        ResponseStatus::Failed,
                        vec![PublicError::new(
                            ErrorCode::InventoryCorrupt,
                            "verificação de integridade do SQLite falhou",
                            false,
                        )],
                    )
                };
                write_json(
                    out,
                    &Envelope::new("doctor", response_status, &diagnostics, errors),
                )?;
            } else {
                writeln!(
                    out,
                    "SQLite: {} | esquema {} | {} instalações em {} fontes | {} páginas de {} bytes",
                    printable(&diagnostics.integrity_check.join("; ")),
                    diagnostics.schema_version,
                    diagnostics.installation_count,
                    diagnostics.source_count,
                    diagnostics.page_count,
                    diagnostics.page_size,
                )?;
            }
            if !integrity_ok {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Diagnose => {
            let inventory = open_inventory(cli.db.clone())?;
            let diagnostics = inventory.diagnostics().map_err(|error| {
                fatal_error(
                    ErrorCode::InventoryUnavailable,
                    format!("diagnóstico do inventário: {error:#}"),
                    true,
                )
            })?;
            let output = management::run_diagnose(diagnostics)?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("diagnose", ResponseStatus::Ok, &output.data, Vec::new()),
                )?;
            } else {
                write!(out, "{}", output.human)?;
            }
        }
        Action::List => {
            let inventory = open_inventory(cli.db.clone())?;
            let apps = inventory.list().map_err(|error| {
                fatal_error(
                    ErrorCode::InventoryUnavailable,
                    format!("leitura do inventário: {error:#}"),
                    true,
                )
            })?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new(
                        "list",
                        ResponseStatus::Ok,
                        ApplicationsData { applications: apps },
                        Vec::new(),
                    ),
                )?;
            } else {
                for app in apps {
                    writeln!(
                        out,
                        "{}\t{}\t{}",
                        printable(&app.application.id),
                        printable(&app.application.name),
                        app.installations.len()
                    )?;
                }
            }
        }
        Action::Search { query } => {
            let inventory = open_inventory(cli.db.clone())?;
            let query = query.trim().to_lowercase();
            if query.is_empty() {
                return Err(usage_error("informe um termo de pesquisa não vazio"));
            }
            let apps: Vec<_> =
                inventory
                    .list()
                    .map_err(|error| {
                        fatal_error(
                            ErrorCode::InventoryUnavailable,
                            format!("leitura do inventário: {error:#}"),
                            true,
                        )
                    })?
                    .into_iter()
                    .filter(|app| {
                        app.application.name.to_lowercase().contains(&query)
                            || app.application.id.to_lowercase().contains(&query)
                            || app.installations.iter().any(|row| {
                                row.installation.native_id.to_lowercase().contains(&query)
                                    || row.installation.locator.to_lowercase().contains(&query)
                                    || row.installation.origin.as_ref().is_some_and(|origin| {
                                        origin.to_lowercase().contains(&query)
                                    })
                            })
                    })
                    .collect();
            if cli.json {
                write_json(
                    out,
                    &Envelope::new(
                        "search",
                        ResponseStatus::Ok,
                        ApplicationsData { applications: apps },
                        Vec::new(),
                    ),
                )?;
            } else {
                for app in apps {
                    writeln!(
                        out,
                        "{}\t{}\t{}",
                        printable(&app.application.id),
                        printable(&app.application.name),
                        app.installations.len()
                    )?;
                }
            }
        }
        Action::Info { id } => {
            let inventory = open_inventory(cli.db.clone())?;
            let app = inventory
                .info(&id)
                .map_err(|error| {
                    fatal_error(
                        ErrorCode::InventoryUnavailable,
                        format!("leitura do inventário: {error:#}"),
                        true,
                    )
                })?
                .ok_or_else(|| {
                    cli_error(
                        ErrorCode::NotFound,
                        format!("aplicativo não encontrado: {id}"),
                        false,
                        2,
                    )
                })?;
            if cli.json {
                write_json(
                    out,
                    &Envelope::new("info", ResponseStatus::Ok, &app, Vec::new()),
                )?;
            } else {
                print_info(out, &app)?;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Clone, Serialize)]
struct ProviderStatus {
    source: Source,
    backend: BackendDescription,
    availability: ProviderAvailability,
    capabilities: unify_core::Capabilities,
}

fn command_availability(executable: &'static str) -> ProviderAvailability {
    if std::path::Path::new(executable).is_file() {
        ProviderAvailability::new(
            AvailabilityState::Unknown,
            format!("executável {executable} presente; o backend ou serviço não foi exercido por esta consulta"),
        )
    } else {
        ProviderAvailability::new(
            AvailabilityState::ToolMissing,
            format!("executável {executable} ausente"),
        )
    }
}

fn command_status(
    provider: ProviderId,
    scope: Scope,
    kind: BackendKind,
    executable: &'static str,
) -> ProviderStatus {
    ProviderStatus {
        source: Source::new(provider, scope),
        backend: BackendDescription::command(kind, executable),
        availability: command_availability(executable),
        capabilities: native_capabilities(provider),
    }
}

fn integrated_status(provider: ProviderId, scope: Scope) -> ProviderStatus {
    ProviderStatus {
        source: Source::new(provider, scope),
        backend: BackendDescription::integrated(),
        availability: ProviderAvailability::available(),
        capabilities: unify_core::Capabilities::READ_ONLY,
    }
}

fn provider_statuses() -> Vec<ProviderStatus> {
    vec![
        command_status(
            ProviderId::Apt,
            Scope::System,
            BackendKind::NativeCommand,
            "/usr/bin/dpkg-query",
        ),
        command_status(
            ProviderId::Dnf,
            Scope::System,
            BackendKind::NativeCommand,
            "/usr/bin/rpm",
        ),
        command_status(
            ProviderId::Pacman,
            Scope::System,
            BackendKind::NativeCommand,
            "/usr/bin/pacman",
        ),
        command_status(
            ProviderId::Zypper,
            Scope::System,
            BackendKind::NativeCommand,
            "/usr/bin/zypper",
        ),
        command_status(
            ProviderId::Snap,
            Scope::System,
            BackendKind::SystemService,
            "/usr/bin/snap",
        ),
        command_status(
            ProviderId::Flatpak,
            Scope::User,
            BackendKind::SystemService,
            "/usr/bin/flatpak",
        ),
        command_status(
            ProviderId::Flatpak,
            Scope::System,
            BackendKind::SystemService,
            "/usr/bin/flatpak",
        ),
        integrated_status(ProviderId::DesktopEntry, Scope::User),
        integrated_status(ProviderId::DesktopEntry, Scope::System),
        integrated_status(ProviderId::AppImage, Scope::User),
    ]
}

fn operation_name(operation: unify_core::Operation) -> &'static str {
    match operation {
        unify_core::Operation::Unsupported => "não suportado",
        unify_core::Operation::Unprivileged => "sem privilégio",
        unify_core::Operation::RequiresAuthorization => "requer autorização",
    }
}

fn update_semantics_name(semantics: unify_core::UpdateSemantics) -> &'static str {
    match semantics {
        unify_core::UpdateSemantics::Unsupported => "não suportada",
        unify_core::UpdateSemantics::BestEffort => "melhor esforço",
        unify_core::UpdateSemantics::Transactional => "transacional",
    }
}

fn availability_text(availability: &ProviderAvailability) -> String {
    let state = match availability.state {
        AvailabilityState::Available => "disponível",
        AvailabilityState::Unknown => "não verificado",
        AvailabilityState::ToolMissing => "ferramenta ausente",
        AvailabilityState::ServiceUnavailable => "serviço indisponível",
        AvailabilityState::AuthorizationRequired => "autorização necessária",
        AvailabilityState::AuthorizationDenied => "autorização negada",
    };
    match &availability.reason {
        Some(reason) => format!("{} ({})", state, printable(reason)),
        None => state.into(),
    }
}

fn scan(
    inventory: &mut Inventory,
    appimage_dir: Vec<PathBuf>,
    manifests: Vec<PathBuf>,
    catalogs: Vec<PathBuf>,
) -> Result<ScanReport> {
    let distribution = Distribution::detect().map_err(|error| {
        fatal_error(
            ErrorCode::InternalError,
            format!("detecção da distribuição: {error:#}"),
            false,
        )
    })?;
    let mut providers: Vec<Box<dyn Provider>> = Vec::new();
    let mut unavailable = Vec::new();
    if let Some(native) = distribution.provider() {
        if native == ProviderId::Zypper {
            let zypper = ZypperQuery;
            if zypper.available() {
                providers.push(Box::new(zypper));
            } else {
                unavailable.push((
                    Source::new(ProviderId::Zypper, Scope::System),
                    command_availability("/usr/bin/zypper"),
                ));
            }
        } else {
            let query = NativeQuery::new(native, Scope::System);
            if query.available() {
                providers.push(Box::new(query));
            } else {
                let executable = match native {
                    ProviderId::Apt => "/usr/bin/dpkg-query",
                    ProviderId::Dnf => "/usr/bin/rpm",
                    ProviderId::Pacman => "/usr/bin/pacman",
                    _ => unreachable!("provider nativo sem executável de consulta"),
                };
                unavailable.push((query.source(), command_availability(executable)));
            }
        }
    }
    let snap = SnapQuery;
    if snap.available() {
        providers.push(Box::new(snap));
    } else {
        unavailable.push((
            Source::new(ProviderId::Snap, Scope::System),
            ProviderAvailability::new(
                AvailabilityState::ToolMissing,
                "socket /run/snapd.socket ausente",
            ),
        ));
    }
    for scope in [Scope::User, Scope::System] {
        let flatpak = NativeQuery::new(ProviderId::Flatpak, scope);
        if flatpak.available() {
            providers.push(Box::new(flatpak));
        } else {
            unavailable.push((
                flatpak.source(),
                ProviderAvailability::new(
                    AvailabilityState::ToolMissing,
                    "executável /usr/bin/flatpak ausente",
                ),
            ));
        }
    }
    let (user_desktop, system_desktop) = desktop_entry_roots()?;
    providers.push(Box::new(DesktopEntries::new(
        Source::new(ProviderId::DesktopEntry, Scope::User),
        vec![user_desktop],
    )));
    providers.push(Box::new(DesktopEntries::new(
        Source::new(ProviderId::DesktopEntry, Scope::System),
        system_desktop,
    )));
    let explicit_roots = !appimage_dir.is_empty();
    let roots = if explicit_roots {
        appimage_dir
    } else {
        default_appimage_roots()?
    };
    providers.push(Box::new(AppImages::new(roots, explicit_roots)));

    let mut index = IdentityIndex::default();
    for path in catalogs {
        metadata::load_catalog(&mut index, &path).map_err(|error| {
            cli_error(
                ErrorCode::MetadataInvalid,
                format!("catálogo {}: {error:#}", path.display()),
                false,
                2,
            )
        })?;
    }
    let warnings = metadata::load_defaults(&mut index);
    for path in manifests {
        metadata::load_manifest(&mut index, &path).map_err(|error| {
            cli_error(
                ErrorCode::MetadataInvalid,
                format!("manifesto {}: {error:#}", path.display()),
                false,
                2,
            )
        })?;
    }

    let sources = scan_sources(inventory, providers, unavailable, &index)?;
    Ok(ScanReport {
        distribution,
        sources,
        warnings,
    })
}

fn watch_roots(appimage_dir: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut roots = if appimage_dir.is_empty() {
        default_appimage_roots()?
    } else {
        appimage_dir.to_vec()
    };
    let (user_desktop, system_desktop) = desktop_entry_roots()?;
    roots.push(user_desktop);
    roots.extend(system_desktop);

    if let Ok(distribution) = Distribution::detect() {
        match distribution.provider() {
            Some(ProviderId::Apt) => roots.push(PathBuf::from("/var/lib/dpkg/status")),
            Some(ProviderId::Dnf) | Some(ProviderId::Zypper) => {
                roots.push(PathBuf::from("/var/lib/rpm/rpmdb.sqlite"))
            }
            Some(ProviderId::Pacman) => roots.push(PathBuf::from("/var/lib/pacman/local")),
            _ => {}
        }
    }
    if let Some(home) = env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/flatpak/repo/refs/heads"));
    }
    roots.push(PathBuf::from("/var/lib/flatpak/repo/refs/heads"));
    roots.push(PathBuf::from("/var/lib/snapd/state.json"));
    roots.sort();
    roots.dedup();
    Ok(roots)
}

#[allow(clippy::too_many_arguments)]
fn watch_loop(
    inventory: &mut Inventory,
    watcher: &mut PollingWatcher,
    cancellation: WatchCancellation,
    appimage_dir: Vec<PathBuf>,
    manifest: Vec<PathBuf>,
    appstream: Vec<PathBuf>,
    max_cycles: Option<u64>,
    limits: WatchLimits,
    baseline: unify_inventory::watch::WatchObservation,
    initial_scan: ScanReport,
) -> Result<WatchReport> {
    let mut report = WatchReport {
        mode: "polling_reconcile",
        cycles_completed: 0,
        cancelled: false,
        event_batches: 0,
        events_observed: 0,
        dropped_events: 0,
        observations: 1,
        max_entries_seen: baseline.entries_seen,
        max_path_bytes: baseline.path_bytes,
        limit_observations: usize::from(baseline.limit_exceeded),
        reconciliations: 0,
        reconciliation_failures: 0,
        limits,
        last_scan: Some(initial_scan),
    };
    let poll_interval = std::time::Duration::from_millis(report.limits.poll_interval_ms);
    let debounce = std::time::Duration::from_millis(report.limits.debounce_ms);
    let mut pending_since: Option<std::time::Instant> = None;
    let mut pending_events = 0_usize;
    let mut pending_dropped = 0_usize;
    loop {
        if cancellation.cancelled() || max_cycles.is_some_and(|max| report.cycles_completed >= max)
        {
            break;
        }
        if sleep_with_cancel(poll_interval, &cancellation) {
            report.cancelled = true;
            break;
        }
        report.cycles_completed += 1;
        let observation = watcher.observe_once()?;
        report.observations += 1;
        report.max_entries_seen = report.max_entries_seen.max(observation.entries_seen);
        report.max_path_bytes = report.max_path_bytes.max(observation.path_bytes);
        report.limit_observations += usize::from(observation.limit_exceeded);
        if !observation.events.is_empty() || observation.reconcile_required {
            if pending_since.is_none() {
                pending_since = Some(std::time::Instant::now());
                report.event_batches += 1;
            }
            pending_events += observation.events.len();
            pending_dropped += observation.dropped_events;
        }
        if pending_since.is_some_and(|started| started.elapsed() >= debounce) {
            match scan(
                inventory,
                appimage_dir.clone(),
                manifest.clone(),
                appstream.clone(),
            ) {
                Ok(scan_report) => {
                    report.reconciliations += 1;
                    report.events_observed += pending_events;
                    report.dropped_events += pending_dropped;
                    report.last_scan = Some(scan_report);
                }
                Err(error) => {
                    report.reconciliation_failures += 1;
                    report.events_observed += pending_events;
                    report.dropped_events += pending_dropped;
                    if report.reconciliation_failures >= 3 {
                        return Err(error.context("três reconciliações consecutivas falharam"));
                    }
                }
            }
            pending_since = None;
            pending_events = 0;
            pending_dropped = 0;
        }
    }
    report.cancelled |= cancellation.cancelled();
    Ok(report)
}

fn public_provider_error(source: Source, error: &anyhow::Error) -> PublicError {
    if let Some(query_error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<QueryError>())
    {
        let (code, retryable) = match query_error {
            QueryError::Timeout { .. } => (ErrorCode::ProviderTimeout, true),
            QueryError::OutputLimitExceeded { .. } => (ErrorCode::ProviderOutputLimit, false),
            QueryError::InvalidExecutable { .. } | QueryError::SupervisorUnavailable => {
                (ErrorCode::ProviderToolMissing, true)
            }
            QueryError::Spawn { source, .. }
                if source.kind() == io::ErrorKind::PermissionDenied =>
            {
                (ErrorCode::PermissionDenied, false)
            }
            QueryError::Spawn { source, .. } if source.kind() == io::ErrorKind::NotFound => {
                (ErrorCode::ProviderToolMissing, true)
            }
            _ => (ErrorCode::ProviderFailed, true),
        };
        return PublicError::for_source(code, format!("{error:#}"), retryable, source);
    }

    let message = format!("{error:#}");
    let normalized = message.to_lowercase();
    let code = if normalized.contains("cannot communicate")
        || normalized.contains("can't connect")
        || normalized.contains("system bus")
        || normalized.contains("daemon")
        || normalized.contains("serviço indisponível")
    {
        ErrorCode::ProviderServiceUnavailable
    } else if normalized.contains("authorization")
        || normalized.contains("access denied")
        || normalized.contains("permission denied")
        || normalized.contains("autorização negada")
    {
        ErrorCode::ProviderAuthorizationDenied
    } else {
        ErrorCode::ProviderFailed
    };
    PublicError::for_source(code, message, true, source)
}

fn scan_sources(
    inventory: &mut Inventory,
    providers: Vec<Box<dyn Provider>>,
    unavailable: Vec<(Source, ProviderAvailability)>,
    index: &IdentityIndex,
) -> Result<Vec<SourceReport>> {
    let source_set: Vec<_> = providers.iter().map(|provider| provider.source()).collect();
    let scan_sequence = inventory.reserve_scan()?;
    let mut previous = std::collections::BTreeMap::new();
    for source in source_set
        .into_iter()
        .chain(unavailable.iter().map(|(source, _)| *source))
    {
        previous.insert(source, inventory.last_success(source)?);
    }

    let mut sources = Vec::new();
    for provider in providers {
        let source = provider.source();
        ensure!(
            provider.capabilities().discovery,
            "fonte sem capability de inventário"
        );
        let (status, last_success) = match provider.discover() {
            Ok(installs) => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
                let rows: Vec<_> = installs
                    .into_iter()
                    .map(|install| (index.resolve(&install), install))
                    .collect();
                let published = inventory.publish_source(scan_sequence, source, &rows, now)?;
                if published {
                    (
                        ScanStatus::Updated {
                            installations: rows.len(),
                        },
                        Some(now),
                    )
                } else {
                    (
                        ScanStatus::Failed {
                            error: PublicError::for_source(
                                ErrorCode::ScanSuperseded,
                                "observação substituída por um scan mais recente antes da publicação",
                                true,
                                source,
                            ),
                        },
                        previous[&source],
                    )
                }
            }
            Err(error) => (
                ScanStatus::Failed {
                    error: public_provider_error(source, &error),
                },
                previous[&source],
            ),
        };
        sources.push(SourceReport {
            source,
            status,
            last_success,
        });
    }
    for (source, availability) in unavailable {
        sources.push(SourceReport {
            source,
            status: ScanStatus::Unavailable { availability },
            last_success: previous[&source],
        });
    }
    sources.sort_by_key(|row| row.source);
    Ok(sources)
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(|error| {
        fatal_error(
            ErrorCode::SerializationFailed,
            format!("serialização JSON: {error}"),
            false,
        )
    })?;
    writeln!(out, "{json}")?;
    Ok(())
}

fn print_info(out: &mut impl Write, app: &InstalledApplication) -> Result<()> {
    writeln!(
        out,
        "{} [{}]",
        printable(&app.application.name),
        printable(&app.application.id)
    )?;
    for row in &app.installations {
        let install = &row.installation;
        writeln!(
            out,
            "  {}  {}  versão {}  evidência {:?}  confiança da identidade {}  observada em {} (Unix)",
            install.source.key(),
            printable(&install.locator),
            printable(install.version.as_deref().unwrap_or("desconhecida")),
            row.identity_evidence,
            row.identity_trust.as_str(),
            row.last_seen
        )?;
        if let Some(origin) = &install.origin {
            writeln!(out, "    origem {}", printable(origin))?;
        }
    }
    Ok(())
}

pub(crate) fn printable(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_control() {
            output.extend(ch.escape_default());
        } else {
            output.push(ch);
        }
    }
    output
}

fn home() -> Result<PathBuf> {
    absolute_env("HOME").context("HOME deve ser um caminho absoluto")
}

fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn default_database() -> Result<PathBuf> {
    let root = match absolute_env("XDG_STATE_HOME") {
        Some(path) => path,
        None => home()?.join(".local/state"),
    };
    Ok(root.join("unify/inventory.sqlite3"))
}

fn default_appimage_roots() -> Result<Vec<PathBuf>> {
    let home = home()?;
    if home == std::path::Path::new("/") {
        bail!("HOME inválido para descoberta de AppImages");
    }
    Ok(vec![
        home.join("Applications"),
        home.join("Downloads"),
        home.join(".local/bin"),
    ])
}

fn desktop_entry_roots() -> Result<(PathBuf, Vec<PathBuf>)> {
    let user_home = home()?;
    let user_data = absolute_env("XDG_DATA_HOME").unwrap_or(user_home.join(".local/share"));
    let system_data: Vec<_> = env::var_os("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .map(|value| env::split_paths(&value).collect())
        .unwrap_or_default();
    let system_data: Vec<_> = system_data
        .into_iter()
        .filter(|path| path.is_absolute())
        .map(|path| path.join("applications"))
        .collect();
    let system_data = if system_data.is_empty() {
        vec![
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/usr/share/applications"),
        ]
    } else {
        system_data
    };
    Ok((user_data.join("applications"), system_data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use unify_core::{Capabilities, Installation};

    struct FakeProvider {
        source: Source,
        installations: Option<Vec<Installation>>,
    }

    impl Provider for FakeProvider {
        fn source(&self) -> Source {
            self.source
        }

        fn capabilities(&self) -> Capabilities {
            Capabilities::READ_ONLY
        }

        fn discover(&self) -> Result<Vec<Installation>> {
            self.installations
                .clone()
                .ok_or_else(|| anyhow::anyhow!("falha controlada da consulta limitada"))
        }
    }

    #[test]
    fn provider_failure_preserves_the_last_committed_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let mut inventory = Inventory::open(&directory.path().join("inventory.sqlite3")).unwrap();
        let source = Source::new(ProviderId::Apt, Scope::System);
        let installation =
            Installation::new(ProviderId::Apt, Scope::System, "editor", "editor:amd64");
        let index = IdentityIndex::default();

        let successful: Vec<Box<dyn Provider>> = vec![Box::new(FakeProvider {
            source,
            installations: Some(vec![installation]),
        })];
        let first = scan_sources(&mut inventory, successful, Vec::new(), &index).unwrap();
        assert!(matches!(
            first[0].status,
            ScanStatus::Updated { installations: 1 }
        ));
        let committed = inventory.list().unwrap();
        assert_eq!(committed.len(), 1);
        assert_eq!(committed[0].installations.len(), 1);
        let last_seen = committed[0].installations[0].last_seen;

        let failing: Vec<Box<dyn Provider>> = vec![Box::new(FakeProvider {
            source,
            installations: None,
        })];
        let second = scan_sources(&mut inventory, failing, Vec::new(), &index).unwrap();
        assert!(matches!(second[0].status, ScanStatus::Failed { .. }));
        assert_eq!(second[0].last_success, Some(last_seen));

        let retained = inventory.list().unwrap();
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].installations.len(), 1);
        assert_eq!(retained[0].installations[0].last_seen, last_seen);
        assert_eq!(
            retained[0].installations[0].installation.native_id,
            "editor"
        );
    }
}
