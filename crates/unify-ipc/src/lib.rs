use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use unify_operations::{EnqueueOutcome, EnqueueRequest, OperationJournal};
use zbus::{fdo, interface};
pub mod polkit;
use polkit::{
    check_unix_process_authorization_with_cancellation, unix_process_identity,
    AuthorizationOutcome, AuthorizationRequest,
};

pub const IPC_SCHEMA_VERSION: u16 = 1;
pub const IPC_NAME: &str = "dev.unify.Manager1";
pub const IPC_PATH: &str = "/dev/unify/Manager1";
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
            !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control),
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

pub fn recover_interrupted_operations(path: &std::path::Path) -> Result<usize> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut journal = OperationJournal::open(path)?;
    journal.recover_interrupted(unix_now())
}

pub fn actionable_ipc_diagnostic(error_text: &str) -> String {
    let lower = error_text.to_ascii_lowercase();
    if lower.contains("serviceunknown")
        || lower.contains("service_unknown")
        || lower.contains("namehasnoowner")
        || lower.contains("name_has_no_owner")
    {
        return "servico_unify_indisponivel: verifique `systemctl status unifyd` e `journalctl -u unifyd`; inicie o serviço antes de reenviar a operação".into();
    }
    if lower.contains("authorization_agent_unavailable") {
        return "agente_autenticacao_ausente: abra uma sessão gráfica com agente Polkit ativo ou configure a política local; não execute a GUI como root".into();
    }
    if lower.contains("authorization_denied") {
        return "autorizacao_negada: o usuário/chamador não tem permissão Polkit para esta ação"
            .into();
    }
    if lower.contains("authorization_cancelled") {
        return "autorizacao_cancelada: a autenticação foi cancelada; nenhuma operação foi enfileirada".into();
    }
    format!("falha_ipc: {error_text}")
}

pub async fn serve_system(manager: Manager) -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::system()?
        .name(IPC_NAME)?
        .serve_at(IPC_PATH, manager)?
        .build()
        .await
}

pub fn submit_effects_fingerprint(request: &SubmitOperationRequest) -> String {
    let canonical = [
        request.plan_id.as_str(),
        request.provider.as_str(),
        request.scope.as_str(),
        request.action.as_str(),
        request.target_key.as_str(),
        request.resource_key.as_str(),
    ]
    .join("\x1f");
    format!("{:x}", Sha256::digest(canonical.as_bytes()))
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AuthorizationMode {
    Disabled,
    Polkit,
}

pub struct Manager {
    journal_path: PathBuf,
    authorization_mode: AuthorizationMode,
    cancellation_counter: AtomicU64,
}

impl Manager {
    pub fn new(journal_path: PathBuf) -> Self {
        Self {
            journal_path,
            authorization_mode: AuthorizationMode::Disabled,
            cancellation_counter: AtomicU64::new(0),
        }
    }

    pub fn with_polkit_authorization(mut self) -> Self {
        self.authorization_mode = AuthorizationMode::Polkit;
        self
    }

    fn next_cancellation_id(&self) -> String {
        format!(
            "unify-{}-{}",
            std::process::id(),
            self.cancellation_counter.fetch_add(1, Ordering::SeqCst)
        )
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
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> fdo::Result<String> {
        let caller = header
            .sender()
            .map(|v| v.as_str().to_string())
            .unwrap_or_else(|| "unknown".into());
        let request = validate_submit_json(&request_json)
            .map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        if self.authorization_mode == AuthorizationMode::Polkit {
            if request.scope != "system" {
                return Err(fdo::Error::InvalidArgs(
                    "o serviço de sistema só aceita escopo system".into(),
                ));
            }
            if !caller.starts_with(':') {
                return Err(fdo::Error::AccessDenied(
                    "identidade nativa do barramento indisponível".into(),
                ));
            }
            let authorization = AuthorizationRequest {
                caller_bus_name: caller.clone(),
                operation_action: request.action.clone(),
                plan_id: request.plan_id.clone(),
                target_key: request.target_key.clone(),
                effects_fingerprint: submit_effects_fingerprint(&request),
            };
            let (pid, start_time) =
                unix_process_identity(connection, &caller)
                    .await
                    .map_err(|e| {
                        fdo::Error::AccessDenied(format!("identidade nativa inválida: {e}"))
                    })?;
            let cancellation_id = self.next_cancellation_id();
            let outcome = check_unix_process_authorization_with_cancellation(
                connection,
                pid,
                start_time,
                &authorization,
                true,
                &cancellation_id,
            )
            .await
            .map_err(|e| fdo::Error::Failed(format!("falha ao consultar Polkit: {e}")))?;
            match outcome {
                AuthorizationOutcome::Authorized => {}
                AuthorizationOutcome::Denied => {
                    return Err(fdo::Error::AccessDenied("authorization_denied".into()))
                }
                AuthorizationOutcome::ChallengeRequired => {
                    return Err(fdo::Error::AccessDenied(
                        "authorization_challenge_required".into(),
                    ))
                }
                AuthorizationOutcome::Cancelled => {
                    return Err(fdo::Error::AccessDenied("authorization_cancelled".into()))
                }
                AuthorizationOutcome::AgentUnavailable => {
                    return Err(fdo::Error::Failed("authorization_agent_unavailable".into()))
                }
                AuthorizationOutcome::Failed(reason) => {
                    return Err(fdo::Error::Failed(format!("authorization_failed:{reason}")))
                }
            }
        }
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
