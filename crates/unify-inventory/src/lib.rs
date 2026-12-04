//! SQLite persistence for source snapshots.
pub mod watch;
use anyhow::{ensure, Context, Result};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use rustix::{
    fs::{open, Mode, OFlags},
    process::geteuid,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    time::Duration,
};
use unify_core::{Application, IdentityEvidence, IdentityTrust, Installation, Source};

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_inventory.sql"),
    include_str!("../migrations/0002_identity_trust.sql"),
    include_str!("../migrations/0003_scan_ordering.sql"),
];

pub struct Inventory {
    conn: Connection,
}

#[derive(Debug, Serialize)]
pub struct InstalledApplication {
    pub application: Application,
    pub installations: Vec<ObservedInstallation>,
}

#[derive(Debug, Serialize)]
pub struct ObservedInstallation {
    pub installation: Installation,
    pub identity_evidence: IdentityEvidence,
    pub identity_trust: IdentityTrust,
    pub last_seen: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct InventoryDiagnostics {
    pub schema_version: u64,
    pub integrity_check: Vec<String>,
    pub page_count: u64,
    pub page_size: u64,
    pub source_count: u64,
    pub installation_count: u64,
}

impl Inventory {
    pub fn open(path: &Path) -> Result<Self> {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("/"));
        create_and_validate_parent(parent)?;
        let parent = fs::canonicalize(parent)?;
        validate_parent(&parent)?;
        let filename = path
            .file_name()
            .context("caminho do inventário sem nome de arquivo")?;
        let path = parent.join(filename);
        let file = open(
            &path,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .with_context(|| format!("inventário {}", path.display()))?;
        let metadata = File::from(file).metadata()?;
        ensure!(
            metadata.is_file()
                && metadata.uid() == geteuid().as_raw()
                && metadata.mode() & 0o077 == 0
                && metadata.nlink() == 1,
            "o inventário deve ser um arquivo privado do usuário (modo 0600)"
        );

        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut conn = Connection::open_with_flags(&path, flags)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "trusted_schema", false)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn begin_scan(&mut self) -> Result<Snapshot<'_>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sequence = allocate_scan_sequence(&tx)?;
        Ok(Snapshot { tx, sequence })
    }

    pub fn reserve_scan(&mut self) -> Result<u64> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sequence = allocate_scan_sequence(&tx)?;
        tx.commit()?;
        Ok(sequence)
    }

    pub fn last_success(&self, source: Source) -> Result<Option<u64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT last_success FROM inventory_sources WHERE source_key = ?1",
                [source.key()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn publish_source(
        &mut self,
        scan_sequence: u64,
        source: Source,
        rows: &[(Application, Installation)],
        observed_at: u64,
    ) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let committed_sequence: Option<u64> = tx
            .query_row(
                "SELECT scan_sequence FROM inventory_sources WHERE source_key = ?1",
                [source.key()],
                |row| row.get(0),
            )
            .optional()?;
        if committed_sequence.is_some_and(|committed| committed >= scan_sequence) {
            return Ok(false);
        }
        replace_rows(&tx, source, rows, observed_at, scan_sequence)?;
        tx.commit()?;
        Ok(true)
    }

    pub fn list(&self) -> Result<Vec<InstalledApplication>> {
        self.read(None)
    }

    pub fn info(&self, id: &str) -> Result<Option<InstalledApplication>> {
        Ok(self.read(Some(id))?.pop())
    }

    pub fn diagnostics(&self) -> Result<InventoryDiagnostics> {
        let mut integrity_query = self.conn.prepare("PRAGMA integrity_check")?;
        let integrity_check = integrity_query
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let schema_version = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
        let page_count = self
            .conn
            .pragma_query_value(None, "page_count", |row| row.get::<_, i64>(0))?;
        let page_size = self
            .conn
            .pragma_query_value(None, "page_size", |row| row.get::<_, i64>(0))?;
        let source_count: i64 =
            self.conn
                .query_row("SELECT count(*) FROM inventory_sources", [], |row| {
                    row.get(0)
                })?;
        let installation_count: i64 =
            self.conn
                .query_row("SELECT count(*) FROM inventory_installations", [], |row| {
                    row.get(0)
                })?;

        Ok(InventoryDiagnostics {
            schema_version: diagnostic_u64(schema_version)?,
            integrity_check,
            page_count: diagnostic_u64(page_count)?,
            page_size: diagnostic_u64(page_size)?,
            source_count: diagnostic_u64(source_count)?,
            installation_count: diagnostic_u64(installation_count)?,
        })
    }

    fn read(&self, id: Option<&str>) -> Result<Vec<InstalledApplication>> {
        let mut query = self.conn.prepare(if id.is_some() {
            "SELECT application, installation, last_seen FROM inventory_installations
             WHERE app_id = ?1 ORDER BY installation_key"
        } else {
            "SELECT application, installation, last_seen FROM inventory_installations
             ORDER BY installation_key"
        })?;
        let mut rows = match id {
            Some(id) => query.query([id])?,
            None => query.query([])?,
        };
        let mut applications = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let app: Application = serde_json::from_str(&row.get::<_, String>(0)?)?;
            let install = ObservedInstallation {
                installation: serde_json::from_str(&row.get::<_, String>(1)?)?,
                identity_evidence: app.evidence.clone(),
                identity_trust: app.identity_trust,
                last_seen: row.get(2)?,
            };
            let entry =
                applications
                    .entry(app.id.clone())
                    .or_insert_with(|| InstalledApplication {
                        application: app.clone(),
                        installations: Vec::new(),
                    });
            if evidence_rank(&app.evidence) > evidence_rank(&entry.application.evidence) {
                entry.application = app;
            }
            entry.installations.push(install);
        }
        Ok(applications.into_values().collect())
    }
}

fn diagnostic_u64(value: i64) -> Result<u64> {
    Ok(value.try_into()?)
}

pub struct Snapshot<'db> {
    tx: Transaction<'db>,
    sequence: u64,
}

impl Snapshot<'_> {
    pub fn last_success(&self, source: Source) -> Result<Option<u64>> {
        Ok(self
            .tx
            .query_row(
                "SELECT last_success FROM inventory_sources WHERE source_key = ?1",
                [source.key()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn replace(
        &mut self,
        source: Source,
        rows: &[(Application, Installation)],
        observed_at: u64,
    ) -> Result<()> {
        let savepoint = self.tx.savepoint()?;
        replace_rows(&savepoint, source, rows, observed_at, self.sequence)?;
        savepoint.commit()?;
        Ok(())
    }

    pub fn commit(self) -> Result<()> {
        Ok(self.tx.commit()?)
    }
}

fn allocate_scan_sequence(tx: &Transaction<'_>) -> Result<u64> {
    let sequence: u64 = tx.query_row(
        "SELECT next_sequence FROM inventory_scan_state WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    tx.execute(
        "UPDATE inventory_scan_state SET next_sequence = next_sequence + 1 WHERE id = 1",
        [],
    )?;
    Ok(sequence)
}

fn replace_rows(
    tx: &Connection,
    source: Source,
    rows: &[(Application, Installation)],
    observed_at: u64,
    scan_sequence: u64,
) -> Result<()> {
    let source_key = source.key();
    let mut keys = BTreeSet::new();
    for (_, install) in rows {
        ensure!(
            install.source == source,
            "instalação pertence a outra fonte"
        );
        ensure!(
            keys.insert(install.key()),
            "instalação duplicada: {}",
            install.key()
        );
    }
    tx.execute(
        "DELETE FROM inventory_installations WHERE source_key = ?1",
        [&source_key],
    )?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO inventory_installations
             (installation_key, source_key, app_id, application, installation, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (app, install) in rows {
            insert.execute(params![
                install.key(),
                source_key,
                app.id,
                serde_json::to_string(app)?,
                serde_json::to_string(install)?,
                observed_at
            ])?;
        }
    }
    tx.execute(
        "INSERT INTO inventory_sources (source_key, last_success, scan_sequence) VALUES (?1, ?2, ?3)
         ON CONFLICT(source_key) DO UPDATE SET
             last_success = excluded.last_success,
             scan_sequence = excluded.scan_sequence",
        params![source_key, observed_at, scan_sequence],
    )?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let current: usize = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == MIGRATIONS.len() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: usize = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    ensure!(
        version <= MIGRATIONS.len(),
        "inventário criado por uma versão mais recente do Unify"
    );
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index + 1)?;
    }
    tx.commit()?;
    Ok(())
}

fn evidence_rank(evidence: &IdentityEvidence) -> u8 {
    match evidence {
        IdentityEvidence::NativeInstallation | IdentityEvidence::DesktopEntry => 0,
        IdentityEvidence::FlatpakApplicationRef => 1,
        IdentityEvidence::AppStreamPackage | IdentityEvidence::AppStreamLaunchable => 2,
        IdentityEvidence::Manifest => 3,
    }
}

fn create_and_validate_parent(parent: &Path) -> Result<()> {
    ensure!(
        parent.is_absolute(),
        "diretório do inventário deve ser absoluto"
    );
    let mut current = PathBuf::from("/");
    for component in parent.components() {
        match component {
            Component::RootDir => continue,
            Component::Normal(name) => current.push(name),
            Component::CurDir => continue,
            Component::ParentDir | Component::Prefix(_) => {
                anyhow::bail!("componentes de caminho não normalizados no inventário")
            }
        }

        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                ensure!(
                    metadata.file_type().is_dir(),
                    "ancestral do inventário não é um diretório real: {}",
                    current.display()
                );
                validate_directory(&metadata, &current)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::DirBuilder::new().mode(0o700).create(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(error)
                            .with_context(|| format!("criando diretório {}", current.display()))
                    }
                }
                let metadata = fs::symlink_metadata(&current)
                    .with_context(|| format!("validando diretório {}", current.display()))?;
                ensure!(
                    metadata.file_type().is_dir(),
                    "ancestral do inventário não é um diretório real: {}",
                    current.display()
                );
                validate_directory(&metadata, &current)?;
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("validando diretório {}", current.display()))
            }
        }
    }
    Ok(())
}

fn validate_parent(parent: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(parent)?;
    ensure!(
        metadata.file_type().is_dir(),
        "pai do inventário deve ser diretório real"
    );
    validate_directory(&metadata, parent)
}

fn validate_directory(metadata: &fs::Metadata, path: &Path) -> Result<()> {
    let owned_by_user = metadata.uid() == rustix::process::geteuid().as_raw();
    let trusted_system_directory =
        metadata.uid() == 0 && metadata.permissions().mode() & 0o022 == 0;
    let sticky_shared_directory =
        metadata.uid() == 0 && metadata.permissions().mode() & 0o1000 != 0;
    ensure!(
        owned_by_user || trusted_system_directory || sticky_shared_directory,
        "proprietário não confiável no diretório do inventário: {}",
        path.display()
    );
    ensure!(
        metadata.permissions().mode() & 0o022 == 0 || sticky_shared_directory,
        "diretório do inventário gravável por grupo ou outros: {}",
        path.display()
    );
    Ok(())
}
