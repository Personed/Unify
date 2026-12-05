use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MIGRATION: &str = include_str!("../migrations/0001_operation_journal.sql");
const MIGRATION_V2: &str = include_str!("../migrations/0002_operation_plan_payload.sql");
const ACTIVE: &[&str] = &[
    "queued",
    "dispatching",
    "provider_started",
    "success_reported",
    "unknown",
    "partial_failure",
];

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    Queued,
    Dispatching,
    ProviderStarted,
    SuccessReported,
    SuccessConfirmed,
    PartialFailure,
    Failed,
    Cancelled,
    Unknown,
}

impl OperationStatus {
    fn parse(value: &str) -> Self {
        match value {
            "queued" => Self::Queued,
            "dispatching" => Self::Dispatching,
            "provider_started" => Self::ProviderStarted,
            "success_reported" => Self::SuccessReported,
            "success_confirmed" => Self::SuccessConfirmed,
            "partial_failure" => Self::PartialFailure,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown,
        }
    }

    const fn active(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Dispatching
                | Self::ProviderStarted
                | Self::SuccessReported
                | Self::Unknown
                | Self::PartialFailure
        )
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationPhase {
    Queued,
    Validating,
    Dispatching,
    ProviderTransaction,
    Verifying,
    Completed,
}

impl OperationPhase {
    fn parse(value: &str) -> Self {
        match value {
            "validating" => Self::Validating,
            "dispatching" => Self::Dispatching,
            "provider_transaction" => Self::ProviderTransaction,
            "verifying" => Self::Verifying,
            "completed" => Self::Completed,
            _ => Self::Queued,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct EnqueueRequest {
    pub idempotency_key: String,
    pub plan_id: String,
    pub provider: String,
    pub scope: String,
    pub action: String,
    pub target_key: String,
    pub resource_key: String,
    pub plan_json: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct OperationRecord {
    pub operation_id: String,
    pub idempotency_key: String,
    pub plan_id: String,
    pub provider: String,
    pub scope: String,
    pub action: String,
    pub target_key: String,
    pub resource_key: String,
    pub status: OperationStatus,
    pub phase: OperationPhase,
    pub cancel_requested: bool,
    pub outcome_detail: Option<String>,
    pub plan_json: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum EnqueueOutcome {
    Queued(String),
    AlreadyQueued(String),
    Conflict {
        operation_id: String,
        reason: String,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum BeginOutcome {
    Dispatching,
    ExternalLockBusy(PathBuf),
    NotQueued(OperationStatus),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum CancelCapability {
    NotSupported,
    BeforeProviderStart,
    Cooperative,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CancelOutcome {
    Cancelled,
    Deferred,
    Rejected(&'static str),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum VerificationResult {
    ConfirmedSuccess,
    PartialFailure,
    Inconclusive,
}

pub struct OperationJournal {
    conn: Connection,
}

impl OperationJournal {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("journal {}", path.display()))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let table_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='operation_journal')",
            [],
            |row| row.get(0),
        )?;
        if version == 0 && !table_exists {
            conn.execute_batch(MIGRATION)?;
        }
        let has_plan_json = table_exists
            && conn
                .prepare("PRAGMA table_info(operation_journal)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .any(|column| column.is_ok_and(|name| name == "plan_json"));
        if version < 2 && !has_plan_json {
            conn.execute_batch(MIGRATION_V2)?;
        }
        if version < 2 {
            conn.pragma_update(None, "user_version", 2)?;
        }
        Ok(Self { conn })
    }

    pub fn enqueue(&mut self, request: &EnqueueRequest, now: u64) -> Result<EnqueueOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(existing) = find_by_idempotency(&tx, &request.idempotency_key)? {
            let same_operation = existing.plan_id == request.plan_id
                && existing.provider == request.provider
                && existing.scope == request.scope
                && existing.action == request.action
                && existing.target_key == request.target_key
                && existing.resource_key == request.resource_key
                && existing.plan_json == request.plan_json;
            if same_operation {
                return Ok(EnqueueOutcome::AlreadyQueued(existing.operation_id));
            }
            return Ok(EnqueueOutcome::Conflict {
                operation_id: existing.operation_id,
                reason: "idempotency_key_reuse".into(),
            });
        }
        if let Some((id, target)) =
            active_conflict(&tx, &request.target_key, &request.resource_key)?
        {
            let reason = if target { "target" } else { "resource" };
            return Ok(EnqueueOutcome::Conflict {
                operation_id: id,
                reason: reason.into(),
            });
        }
        let operation_id = operation_id(&request.idempotency_key);
        tx.execute(
            "INSERT INTO operation_journal (operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,created_at,updated_at,plan_json)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'queued','queued',?9,?9,?10)",
            params![
                operation_id,
                request.idempotency_key,
                request.plan_id,
                request.provider,
                request.scope,
                request.action,
                request.target_key,
                request.resource_key,
                now,
                request.plan_json,
            ],
        )?;
        tx.commit()?;
        Ok(EnqueueOutcome::Queued(operation_id))
    }

    pub fn get(&self, operation_id: &str) -> Result<Option<OperationRecord>> {
        self.conn
            .query_row(
                "SELECT operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,plan_json FROM operation_journal WHERE operation_id=?1",
                [operation_id],
                record,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn begin_dispatch(
        &mut self,
        operation_id: &str,
        external_locks: &[&Path],
        now: u64,
    ) -> Result<BeginOutcome> {
        if let Some(lock) = external_locks.iter().find(|path| path.exists()) {
            return Ok(BeginOutcome::ExternalLockBusy((*lock).to_path_buf()));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let status: Option<String> = tx
            .query_row(
                "SELECT status FROM operation_journal WHERE operation_id=?1",
                [operation_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(status) = status else {
            return Ok(BeginOutcome::NotQueued(OperationStatus::Unknown));
        };
        if status != "queued" {
            return Ok(BeginOutcome::NotQueued(OperationStatus::parse(&status)));
        }
        tx.execute("UPDATE operation_journal SET status='dispatching',phase='dispatching',updated_at=?2 WHERE operation_id=?1", params![operation_id, now])?;
        tx.commit()?;
        Ok(BeginOutcome::Dispatching)
    }

    pub fn mark_provider_started(&mut self, id: &str, now: u64) -> Result<bool> {
        self.transition(
            id,
            "dispatching",
            "provider_started",
            "provider_transaction",
            now,
            None,
        )
    }

    pub fn update_active_detail(&mut self, id: &str, detail: &str, now: u64) -> Result<bool> {
        self.conn.execute(
            "UPDATE operation_journal SET outcome_detail=?2,updated_at=?3 WHERE operation_id=?1 AND status IN ('dispatching','provider_started')",
            params![id, detail, now],
        )?;
        Ok(self.conn.changes() == 1)
    }

    pub fn mark_unknown(&mut self, id: &str, detail: &str, now: u64) -> Result<bool> {
        self.conn.execute("UPDATE operation_journal SET status='unknown',phase='verifying',outcome_detail=?2,updated_at=?3 WHERE operation_id=?1 AND status IN ('dispatching','provider_started')", params![id, detail, now])?;
        Ok(self.conn.changes() == 1)
    }

    pub fn mark_success_reported(&mut self, id: &str, now: u64) -> Result<bool> {
        self.conn.execute("UPDATE operation_journal SET status='success_reported',phase='verifying',updated_at=?2 WHERE operation_id=?1 AND status='provider_started'", params![id, now])?;
        Ok(self.conn.changes() == 1)
    }

    pub fn mark_partial_failure(&mut self, id: &str, detail: &str, now: u64) -> Result<bool> {
        self.conn.execute("UPDATE operation_journal SET status='partial_failure',phase='verifying',outcome_detail=?2,updated_at=?3 WHERE operation_id=?1 AND status IN ('provider_started','success_reported','unknown','partial_failure')", params![id, detail, now])?;
        Ok(self.conn.changes() == 1)
    }

    pub fn mark_failed(&mut self, id: &str, detail: &str, now: u64) -> Result<bool> {
        self.conn.execute("UPDATE operation_journal SET status='failed',phase='completed',outcome_detail=?2,updated_at=?3 WHERE operation_id=?1 AND status IN ('queued','dispatching','provider_started','success_reported','unknown','partial_failure')", params![id, detail, now])?;
        Ok(self.conn.changes() == 1)
    }

    pub fn reconcile(
        &mut self,
        id: &str,
        verification: VerificationResult,
        now: u64,
    ) -> Result<bool> {
        let (status, detail) = match verification {
            VerificationResult::ConfirmedSuccess => (
                "success_confirmed",
                Some("confirmado por nova consulta do provider"),
            ),
            VerificationResult::PartialFailure => (
                "partial_failure",
                Some("nova consulta confirmou efeito parcial"),
            ),
            VerificationResult::Inconclusive => ("unknown", Some("nova consulta inconclusiva")),
        };
        self.conn.execute("UPDATE operation_journal SET status=?2,phase=CASE WHEN ?2='success_confirmed' THEN 'completed' ELSE 'verifying' END,outcome_detail=?3,updated_at=?4 WHERE operation_id=?1 AND status IN ('success_reported','unknown','partial_failure')", params![id,status,detail,now])?;
        Ok(self.conn.changes() == 1)
    }

    pub fn list_recent(&self, limit: usize) -> Result<Vec<OperationRecord>> {
        let limit = limit.clamp(1, 100) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,plan_json FROM operation_journal ORDER BY updated_at DESC, operation_id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], record)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn next_queued_for_provider(&self, provider: &str) -> Result<Option<OperationRecord>> {
        self.conn
            .query_row(
                "SELECT operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,plan_json FROM operation_journal WHERE status='queued' AND provider=?1 ORDER BY created_at, operation_id LIMIT 1",
                [provider],
                record,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn operations_pending_verification_for_provider(
        &self,
        provider: &str,
    ) -> Result<Vec<OperationRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,plan_json FROM operation_journal WHERE provider=?1 AND status IN ('success_reported','unknown','partial_failure') ORDER BY updated_at, operation_id",
        )?;
        let rows = stmt.query_map([provider], record)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn recover_interrupted(&mut self, now: u64) -> Result<usize> {
        let changed = self.conn.execute("UPDATE operation_journal SET status='unknown',phase='verifying',outcome_detail='processo interrompido antes do resultado',updated_at=?1 WHERE status IN ('dispatching','provider_started')", [now])?;
        Ok(changed)
    }

    pub fn cancel(
        &mut self,
        id: &str,
        capability: CancelCapability,
        now: u64,
    ) -> Result<CancelOutcome> {
        let Some(record) = self.get(id)? else {
            return Ok(CancelOutcome::Rejected("operação inexistente"));
        };
        if !record.status.active() {
            return Ok(CancelOutcome::Rejected("operação já encerrada"));
        }
        if capability == CancelCapability::NotSupported {
            return Ok(CancelOutcome::Rejected("provider não oferece cancelamento"));
        }
        match record.phase {
            OperationPhase::Queued | OperationPhase::Validating | OperationPhase::Dispatching => {
                self.conn.execute("UPDATE operation_journal SET status='cancelled',phase='completed',updated_at=?2 WHERE operation_id=?1", params![id, now])?;
                Ok(CancelOutcome::Cancelled)
            }
            OperationPhase::ProviderTransaction | OperationPhase::Verifying => {
                if capability != CancelCapability::Cooperative {
                    return Ok(CancelOutcome::Rejected("transação nativa em andamento"));
                }
                self.conn.execute("UPDATE operation_journal SET cancel_requested=1,updated_at=?2 WHERE operation_id=?1", params![id, now])?;
                Ok(CancelOutcome::Deferred)
            }
            OperationPhase::Completed => Ok(CancelOutcome::Rejected("operação já encerrada")),
        }
    }

    fn transition(
        &mut self,
        id: &str,
        from: &str,
        to: &str,
        phase: &str,
        now: u64,
        detail: Option<&str>,
    ) -> Result<bool> {
        self.conn.execute("UPDATE operation_journal SET status=?3,phase=?4,outcome_detail=COALESCE(?5,outcome_detail),updated_at=?6 WHERE operation_id=?1 AND status=?2", params![id, from, to, phase, detail, now])?;
        Ok(self.conn.changes() == 1)
    }
}

fn operation_id(idempotency_key: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in idempotency_key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("op-{hash:016x}")
}

fn record(row: &rusqlite::Row<'_>) -> rusqlite::Result<OperationRecord> {
    let status: String = row.get(8)?;
    let phase: String = row.get(9)?;
    Ok(OperationRecord {
        operation_id: row.get(0)?,
        idempotency_key: row.get(1)?,
        plan_id: row.get(2)?,
        provider: row.get(3)?,
        scope: row.get(4)?,
        action: row.get(5)?,
        target_key: row.get(6)?,
        resource_key: row.get(7)?,
        status: OperationStatus::parse(&status),
        phase: OperationPhase::parse(&phase),
        cancel_requested: row.get::<_, i64>(10)? != 0,
        outcome_detail: row.get(11)?,
        plan_json: row.get(12)?,
    })
}

fn find_by_idempotency(conn: &Transaction<'_>, key: &str) -> Result<Option<OperationRecord>> {
    conn.query_row("SELECT operation_id,idempotency_key,plan_id,provider,scope,action,target_key,resource_key,status,phase,cancel_requested,outcome_detail,plan_json FROM operation_journal WHERE idempotency_key=?1", [key], record).optional().map_err(Into::into)
}

fn active_conflict(
    tx: &Transaction<'_>,
    target_key: &str,
    resource_key: &str,
) -> Result<Option<(String, bool)>> {
    let mut stmt = tx.prepare("SELECT operation_id,target_key,status FROM operation_journal WHERE target_key=?1 OR resource_key=?2")?;
    let rows = stmt.query_map(params![target_key, resource_key], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (id, target, status) = row?;
        if ACTIVE.contains(&status.as_str()) {
            return Ok(Some((id, target == target_key)));
        }
    }
    Ok(None)
}
