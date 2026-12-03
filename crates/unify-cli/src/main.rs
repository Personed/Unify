mod metadata;

use anyhow::{anyhow, bail, ensure, Context, Result};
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
use unify_core::{IdentityIndex, Provider, ProviderId, Scope, Source};
use unify_inventory::{InstalledApplication, Inventory};
use unify_providers::{
    AppImages, DesktopEntries, Distribution, NativeQuery, SnapQuery, ZypperQuery,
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
    /// Lista os aplicativos do último inventário.
    List,
    /// Exibe a disponibilidade e as capacidades de cada provider.
    Providers,
    /// Verifica somente a integridade e o estado do inventário local.
    Doctor,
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
    Unavailable,
    Failed { error: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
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
            eprintln!("unify: {}", printable(&format!("{error:#}")));
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli, out: &mut impl Write) -> Result<ExitCode> {
    ensure!(
        !geteuid().is_root() && getuid() == geteuid() && getgid() == getegid(),
        "execute o Unify como usuário comum, sem elevação de privilégios"
    );

    let path = cli.db.map_or_else(default_database, Ok)?;
    let mut inventory =
        Inventory::open(&path).with_context(|| format!("inventário {}", path.display()))?;
    match cli.command {
        Action::Scan {
            appimage_dir,
            manifest,
            appstream,
        } => {
            let report = scan(&mut inventory, appimage_dir, manifest, appstream)?;
            if cli.json {
                write_json(out, &report)?;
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
                        ScanStatus::Unavailable => {
                            writeln!(out, "{}  ferramenta indisponível", source.source.key())?
                        }
                        ScanStatus::Failed { error } => {
                            writeln!(out, "{}  falha: {}", source.source.key(), printable(error))?
                        }
                    }
                }
                for warning in &report.warnings {
                    eprintln!("AppStream: {}", printable(warning));
                }
            }
            if report
                .sources
                .iter()
                .any(|source| matches!(source.status, ScanStatus::Failed { .. }))
            {
                return Ok(ExitCode::FAILURE);
            }
        }
        Action::Providers => {
            let providers = provider_statuses();
            if cli.json {
                write_json(out, &providers)?;
            } else {
                for provider in providers {
                    writeln!(
                        out,
                        "{}\t{}\tdiscovery={}\tsearch={}\tinfo={}\tcheck_updates={}\tinstall={}\tupdate={}\tremove={}\tdiagnose={}\trepair={}\trollback={}\tintegrity={}\tupdate_semantics={}",
                        provider.provider.as_str(),
                        match provider.executable_installed {
                            Some(true) => "executável presente",
                            Some(false) => "executável ausente",
                            None => "integrado",
                        },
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
                }
            }
        }
        Action::Doctor => {
            let diagnostics = inventory.diagnostics()?;
            let integrity_ok =
                diagnostics.integrity_check.len() == 1 && diagnostics.integrity_check[0] == "ok";
            if cli.json {
                write_json(out, &diagnostics)?;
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
        Action::List => {
            let apps = inventory.list()?;
            if cli.json {
                write_json(out, &apps)?;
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
            let query = query.trim().to_lowercase();
            ensure!(!query.is_empty(), "informe um termo de pesquisa não vazio");
            let apps: Vec<_> =
                inventory
                    .list()?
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
                write_json(out, &apps)?;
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
            let app = inventory
                .info(&id)?
                .ok_or_else(|| anyhow!("aplicativo não encontrado: {id}"))?;
            if cli.json {
                write_json(out, &app)?;
            } else {
                print_info(out, &app)?;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Serialize)]
struct ProviderStatus {
    provider: ProviderId,
    executable_installed: Option<bool>,
    capabilities: unify_core::Capabilities,
}

fn provider_statuses() -> Vec<ProviderStatus> {
    let flatpak_available = NativeQuery::new(ProviderId::Flatpak, Scope::User).available()
        || NativeQuery::new(ProviderId::Flatpak, Scope::System).available();
    let native = [
        (
            ProviderId::Apt,
            NativeQuery::new(ProviderId::Apt, Scope::System).available(),
        ),
        (
            ProviderId::Dnf,
            NativeQuery::new(ProviderId::Dnf, Scope::System).available(),
        ),
        (
            ProviderId::Pacman,
            NativeQuery::new(ProviderId::Pacman, Scope::System).available(),
        ),
        (ProviderId::Zypper, ZypperQuery.available()),
        (ProviderId::Snap, SnapQuery.available()),
        (ProviderId::Flatpak, flatpak_available),
    ];
    native
        .into_iter()
        .map(|(provider, executable_installed)| ProviderStatus {
            provider,
            executable_installed: Some(executable_installed),
            capabilities: unify_core::Capabilities::READ_ONLY,
        })
        .chain([
            ProviderStatus {
                provider: ProviderId::DesktopEntry,
                executable_installed: None,
                capabilities: unify_core::Capabilities::READ_ONLY,
            },
            ProviderStatus {
                provider: ProviderId::AppImage,
                executable_installed: None,
                capabilities: unify_core::Capabilities::READ_ONLY,
            },
        ])
        .collect()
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

fn scan(
    inventory: &mut Inventory,
    appimage_dir: Vec<PathBuf>,
    manifests: Vec<PathBuf>,
    catalogs: Vec<PathBuf>,
) -> Result<ScanReport> {
    let distribution = Distribution::detect()?;
    let mut providers: Vec<Box<dyn Provider>> = Vec::new();
    if let Some(native) = distribution.provider() {
        if native == ProviderId::Zypper {
            let zypper = ZypperQuery;
            if zypper.available() {
                providers.push(Box::new(zypper));
            }
        } else {
            providers.push(Box::new(NativeQuery::new(native, Scope::System)));
        }
    }
    let mut unavailable = Vec::new();
    let snap = SnapQuery;
    if snap.available() {
        providers.push(Box::new(snap));
    } else {
        unavailable.push(Source::new(ProviderId::Snap, Scope::System));
    }
    for scope in [Scope::User, Scope::System] {
        let flatpak = NativeQuery::new(ProviderId::Flatpak, scope);
        if flatpak.available() {
            providers.push(Box::new(flatpak));
        } else {
            unavailable.push(flatpak.source());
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
        metadata::load_catalog(&mut index, &path)
            .with_context(|| format!("catálogo {}", path.display()))?;
    }
    let warnings = metadata::load_defaults(&mut index);
    for path in manifests {
        metadata::load_manifest(&mut index, &path)
            .with_context(|| format!("manifesto {}", path.display()))?;
    }

    let sources = scan_sources(inventory, providers, unavailable, &index)?;
    Ok(ScanReport {
        distribution,
        sources,
        warnings,
    })
}

fn scan_sources(
    inventory: &mut Inventory,
    providers: Vec<Box<dyn Provider>>,
    unavailable: Vec<Source>,
    index: &IdentityIndex,
) -> Result<Vec<SourceReport>> {
    let source_set: Vec<_> = providers.iter().map(|provider| provider.source()).collect();
    let mut previous = std::collections::BTreeMap::new();
    // Acquire the writer lock before collecting snapshots so concurrent scans
    // cannot commit in reverse discovery order.
    let mut snapshot = inventory.begin_scan()?;
    for source in source_set.into_iter().chain(unavailable.iter().copied()) {
        previous.insert(source, snapshot.last_success(source)?);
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
                snapshot.replace(source, &rows, now)?;
                (
                    ScanStatus::Updated {
                        installations: rows.len(),
                    },
                    Some(now),
                )
            }
            Err(error) => (
                ScanStatus::Failed {
                    error: format!("{error:#}"),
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
    for source in unavailable {
        sources.push(SourceReport {
            source,
            status: ScanStatus::Unavailable,
            last_success: previous[&source],
        });
    }
    snapshot.commit()?;
    sources.sort_by_key(|row| row.source);
    Ok(sources)
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> Result<()> {
    let json = serde_json::to_string_pretty(value)?;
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

fn printable(input: &str) -> String {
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
