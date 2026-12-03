//! SQLite persistence for source snapshots.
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
    fs::{DirBuilder, File},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
    time::Duration,
};
use unify_core::{Application, IdentityEvidence, Installation, Source};

const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_inventory.sql")];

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
    pub last_seen: u64,
}

impl Inventory {
    pub fn open(path: &Path) -> Result<Self> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(parent)?;
        let file = open(
            path,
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
        let mut conn = Connection::open_with_flags(path, flags)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "trusted_schema", false)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn begin_scan(&mut self) -> Result<Snapshot<'_>> {
        Ok(Snapshot(self.conn.transaction_with_behavior(
            TransactionBehavior::Immediate,
        )?))
    }

    pub fn list(&self) -> Result<Vec<InstalledApplication>> {
        self.read(None)
    }

    pub fn info(&self, id: &str) -> Result<Option<InstalledApplication>> {
        Ok(self.read(Some(id))?.pop())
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

pub struct Snapshot<'db>(Transaction<'db>);

impl Snapshot<'_> {
    pub fn last_success(&self, source: Source) -> Result<Option<u64>> {
        Ok(self
            .0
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
        let savepoint = self.0.savepoint()?;
        savepoint.execute(
            "DELETE FROM inventory_installations WHERE source_key = ?1",
            [&source_key],
        )?;
        {
            let mut insert = savepoint.prepare_cached(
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
        savepoint.execute(
            "INSERT INTO inventory_sources (source_key, last_success) VALUES (?1, ?2)
             ON CONFLICT(source_key) DO UPDATE SET last_success = excluded.last_success",
            params![source_key, observed_at],
        )?;
        savepoint.commit()?;
        Ok(())
    }

    pub fn commit(self) -> Result<()> {
        Ok(self.0.commit()?)
    }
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
        IdentityEvidence::NativeInstallation => 0,
        IdentityEvidence::FlatpakApplicationRef => 1,
        IdentityEvidence::AppStreamPackage => 2,
        IdentityEvidence::Manifest => 3,
    }
}
