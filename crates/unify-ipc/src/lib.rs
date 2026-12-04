use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use unify_operations::{EnqueueOutcome, EnqueueRequest, OperationJournal};
use zbus::{fdo, interface};

pub const IPC_SCHEMA_VERSION: u16 = 1;
pub const IPC_NAME: &str = "dev.unify.Manager1";
pub const IPC_PATH: &str = "/dev/unify/Manager1";
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubmitOperationRequest {
    pub schema_version: u16,
    pub idempotency_key: String,
    pub plan_id: String,
    pub provider: String,
    pub scope: String,
    pub action: String,
    pub target_key: String,
    pub resource_key: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubmitOperationReply {
    pub schema_version: u16,
    pub operation_id: String,
    pub duplicate: bool,
    pub caller: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationView {
    pub schema_version: u16,
    pub operation_id: String,
    pub status: String,
    pub phase: String,
    pub cancel_requested: bool,
    pub idempotency_key: String,
}

pub fn validate_submit_json(input: &str) -> Result<SubmitOperationRequest> {
    ensure!(input.len() <= MAX_MESSAGE_BYTES, "mensagem excede 64 KiB");
    let request: SubmitOperationRequest =
        serde_json::from_str(input).context("JSON de submissão inválido")?;
    ensure!(
        request.schema_version == IPC_SCHEMA_VERSION,
        "versão IPC incompatível"
    );
    for value in [
        &request.idempotency_key,
        &request.plan_id,
        &request.provider,
        &request.scope,
        &request.action,
        &request.target_key,
        &request.resource_key,
    ] {
        ensure!(
            !value.is_empty()
                && value.len() <= 256
                && !value.chars().any(|c| c == '\0' || c == '\n' || c == '\r'),
            "campo IPC inseguro"
        );
    }
    Ok(request)
}

pub async fn serve_session(manager: Manager) -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::session()?
        .name(IPC_NAME)?
        .serve_at(IPC_PATH, manager)?
        .build()
        .await
}

pub struct Manager {
    journal_path: PathBuf,
}

impl Manager {
    pub fn new(journal_path: PathBuf) -> Self {
        Self { journal_path }
    }
}

#[interface(name = "dev.unify.Manager1")]
impl Manager {
    async fn ping(&self, schema_version: u16) -> fdo::Result<u16> {
        if schema_version == 0 {
            return Err(fdo::Error::InvalidArgs(
                "schema_version deve ser positiva".into(),
            ));
        }
        Ok(IPC_SCHEMA_VERSION.min(schema_version))
    }

    async fn submit_operation(
        &self,
        request_json: String,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> fdo::Result<String> {
        let caller = header
            .sender()
            .map(|v| v.as_str().to_string())
            .unwrap_or_else(|| "unknown".into());
        let request = validate_submit_json(&request_json)
            .map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        let mut journal = OperationJournal::open(&self.journal_path)
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let enqueue = EnqueueRequest {
            idempotency_key: request.idempotency_key,
            plan_id: request.plan_id,
            provider: request.provider,
            scope: request.scope,
            action: request.action,
            target_key: request.target_key,
            resource_key: request.resource_key,
        };
        let outcome = journal
            .enqueue(&enqueue, unix_now())
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let (operation_id, duplicate) = match outcome {
            EnqueueOutcome::Queued(id) => (id, false),
            EnqueueOutcome::AlreadyQueued(id) => (id, true),
            EnqueueOutcome::Conflict {
                operation_id,
                reason,
            } => {
                return Err(fdo::Error::Failed(format!(
                    "conflito {reason} com {operation_id}"
                )))
            }
        };
        serde_json::to_string(&SubmitOperationReply {
            schema_version: IPC_SCHEMA_VERSION,
            operation_id,
            duplicate,
            caller,
        })
        .map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    async fn get_operation(&self, operation_id: String) -> fdo::Result<String> {
        ensure_id(&operation_id).map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        let journal = OperationJournal::open(&self.journal_path)
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let record = journal
            .get(&operation_id)
            .map_err(|e| fdo::Error::Failed(e.to_string()))?
            .ok_or_else(|| fdo::Error::Failed("operação inexistente".into()))?;
        serde_json::to_string(&OperationView {
            schema_version: IPC_SCHEMA_VERSION,
            operation_id,
            status: format!("{:?}", record.status),
            phase: format!("{:?}", record.phase),
            cancel_requested: record.cancel_requested,
            idempotency_key: record.idempotency_key,
        })
        .map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

fn ensure_id(value: &str) -> Result<()> {
    ensure!(
        value.len() <= 128 && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "operation_id inválido"
    );
    Ok(())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
