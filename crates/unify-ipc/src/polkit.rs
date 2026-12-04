use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zbus::DBusError;
use zvariant::Value;

pub const POLKIT_SERVICE: &str = "org.freedesktop.PolicyKit1";
pub const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
pub const POLKIT_INTERFACE: &str = "org.freedesktop.PolicyKit1.Authority";
pub const ALLOW_USER_INTERACTION: u32 = 1;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorizationOutcome {
    Authorized,
    Denied,
    ChallengeRequired,
    Cancelled,
    AgentUnavailable,
    Failed(String),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct AuthorizationRequest {
    pub caller_bus_name: String,
    pub operation_action: String,
    pub plan_id: String,
    pub target_key: String,
    pub effects_fingerprint: String,
}

impl AuthorizationRequest {
    pub fn action_id(&self) -> anyhow::Result<String> {
        anyhow::ensure!(
            matches!(
                self.operation_action.as_str(),
                "install"
                    | "update"
                    | "remove"
                    | "cancel"
                    | "user.install"
                    | "user.update"
                    | "user.remove"
                    | "user.cancel"
                    | "repair"
            ),
            "ação Polkit desconhecida"
        );
        for value in [&self.plan_id, &self.target_key, &self.effects_fingerprint] {
            anyhow::ensure!(
                !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control),
                "vínculo de autorização inseguro"
            );
        }
        anyhow::ensure!(
            self.caller_bus_name.starts_with(':'),
            "chamador deve ser nome único do barramento"
        );
        Ok(format!("dev.unify.operation.{}", self.operation_action))
    }
}

pub async fn unix_process_identity(
    connection: &zbus::Connection,
    caller_bus_name: &str,
) -> anyhow::Result<(u32, u64)> {
    anyhow::ensure!(
        caller_bus_name.starts_with(':'),
        "chamador deve ser nome único do barramento"
    );
    let proxy = zbus::Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await?;
    let pid: u32 = proxy
        .call("GetConnectionUnixProcessID", &(caller_bus_name,))
        .await?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let after_comm = stat
        .rsplit_once(") ")
        .ok_or_else(|| anyhow::anyhow!("stat de processo inválido"))?
        .1;
    let start_time: u64 = after_comm
        .split_ascii_whitespace()
        .nth(19)
        .ok_or_else(|| anyhow::anyhow!("start-time ausente"))?
        .parse()?;
    Ok((pid, start_time))
}

pub async fn unix_user_uid(
    connection: &zbus::Connection,
    caller_bus_name: &str,
) -> anyhow::Result<u32> {
    anyhow::ensure!(
        caller_bus_name.starts_with(':'),
        "chamador deve ser nome único do barramento"
    );
    let proxy = zbus::Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await?;
    Ok(proxy
        .call("GetConnectionUnixUser", &(caller_bus_name,))
        .await?)
}

pub async fn check_authorization(
    connection: &zbus::Connection,
    request: &AuthorizationRequest,
    allow_interaction: bool,
) -> anyhow::Result<AuthorizationOutcome> {
    check_authorization_with_cancellation(connection, request, allow_interaction, "").await
}

pub async fn check_authorization_with_cancellation(
    connection: &zbus::Connection,
    request: &AuthorizationRequest,
    allow_interaction: bool,
    cancellation_id: &str,
) -> anyhow::Result<AuthorizationOutcome> {
    let mut subject_details = HashMap::new();
    subject_details.insert("name", Value::from(request.caller_bus_name.as_str()));
    check_with_subject(
        connection,
        ("system-bus-name", subject_details),
        request,
        allow_interaction,
        cancellation_id,
    )
    .await
}

pub async fn check_unix_process_authorization_with_cancellation(
    connection: &zbus::Connection,
    pid: u32,
    start_time: u64,
    request: &AuthorizationRequest,
    allow_interaction: bool,
    cancellation_id: &str,
) -> anyhow::Result<AuthorizationOutcome> {
    let mut subject_details = HashMap::new();
    subject_details.insert("pid", Value::from(pid));
    subject_details.insert("start-time", Value::from(start_time));
    check_with_subject(
        connection,
        ("unix-process", subject_details),
        request,
        allow_interaction,
        cancellation_id,
    )
    .await
}

async fn check_with_subject<'a>(
    connection: &zbus::Connection,
    subject: (&'a str, HashMap<&'a str, Value<'a>>),
    request: &AuthorizationRequest,
    allow_interaction: bool,
    cancellation_id: &str,
) -> anyhow::Result<AuthorizationOutcome> {
    let action_id = request.action_id()?;
    let proxy = zbus::Proxy::new(connection, POLKIT_SERVICE, POLKIT_PATH, POLKIT_INTERFACE).await?;
    let mut details = HashMap::new();
    details.insert("plan_id".to_string(), request.plan_id.clone());
    details.insert("target_key".to_string(), request.target_key.clone());
    details.insert(
        "effects_fingerprint".to_string(),
        request.effects_fingerprint.clone(),
    );
    let flags = if allow_interaction {
        ALLOW_USER_INTERACTION
    } else {
        0
    };
    let call = proxy
        .call_method(
            "CheckAuthorization",
            &(subject, action_id.as_str(), details, flags, cancellation_id),
        )
        .await;
    match call {
        Ok(message) => {
            let (authorized, challenge, details): (bool, bool, HashMap<String, String>) =
                message.body().deserialize()?;
            Ok(
                if details.get("polkit.dismissed").map(String::as_str) == Some("true") {
                    AuthorizationOutcome::Cancelled
                } else if authorized {
                    AuthorizationOutcome::Authorized
                } else if challenge && allow_interaction {
                    AuthorizationOutcome::AgentUnavailable
                } else if challenge {
                    AuthorizationOutcome::ChallengeRequired
                } else {
                    AuthorizationOutcome::Denied
                },
            )
        }
        Err(zbus::Error::FDO(error))
            if error
                .name()
                .as_str()
                .to_ascii_lowercase()
                .contains("cancelled") =>
        {
            Ok(AuthorizationOutcome::Cancelled)
        }
        Err(error)
            if error
                .to_string()
                .to_ascii_lowercase()
                .contains("authentication agent")
                || error
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("no session for pid") =>
        {
            Ok(AuthorizationOutcome::AgentUnavailable)
        }
        Err(zbus::Error::FDO(error)) => Ok(AuthorizationOutcome::Failed(
            error.name().as_str().to_string(),
        )),
        Err(error) => Err(error.into()),
    }
}
