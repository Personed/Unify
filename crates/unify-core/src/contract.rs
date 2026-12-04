//! Tipos do contrato público versionado compartilhados por CLI e futuros consumidores.

use crate::Source;
use serde::{Deserialize, Serialize};

pub const CONTRACT_NAME: &str = "unify.cli";
pub const CONTRACT_VERSION: u16 = 1;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContractRef {
    pub name: String,
    pub version: u16,
}

impl Default for ContractRef {
    fn default() -> Self {
        Self {
            name: CONTRACT_NAME.into(),
            version: CONTRACT_VERSION,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseStatus {
    Ok,
    PartialFailure,
    Failed,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub contract: ContractRef,
    pub command: String,
    pub status: ResponseStatus,
    pub data: Option<T>,
    pub errors: Vec<PublicError>,
}

impl<T> Envelope<T> {
    pub fn new(
        command: impl Into<String>,
        status: ResponseStatus,
        data: T,
        errors: Vec<PublicError>,
    ) -> Self {
        Self {
            contract: ContractRef::default(),
            command: command.into(),
            status,
            data: Some(data),
            errors,
        }
    }

    pub fn failure(command: impl Into<String>, error: PublicError) -> Envelope<()> {
        Envelope {
            contract: ContractRef::default(),
            command: command.into(),
            status: ResponseStatus::Failed,
            data: None,
            errors: vec![error],
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidUsage,
    PrivilegeProhibited,
    NotFound,
    PermissionDenied,
    InventoryUnavailable,
    InventoryCorrupt,
    MetadataInvalid,
    ProviderToolMissing,
    ProviderServiceUnavailable,
    ProviderAuthorizationDenied,
    ProviderTimeout,
    ProviderOutputLimit,
    ProviderFailed,
    SerializationFailed,
    ScanSuperseded,
    InternalError,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PublicError {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

impl PublicError {
    pub fn new(code: ErrorCode, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code,
            message: message.into(),
            retryable,
            source: None,
        }
    }

    pub fn for_source(
        code: ErrorCode,
        message: impl Into<String>,
        retryable: bool,
        source: Source,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            retryable,
            source: Some(source),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityState {
    Available,
    Unknown,
    ToolMissing,
    ServiceUnavailable,
    AuthorizationRequired,
    AuthorizationDenied,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProviderAvailability {
    pub state: AvailabilityState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ProviderAvailability {
    pub const fn available() -> Self {
        Self {
            state: AvailabilityState::Available,
            reason: None,
        }
    }

    pub fn new(state: AvailabilityState, reason: impl Into<String>) -> Self {
        Self {
            state,
            reason: Some(reason.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendKind {
    NativeCommand,
    SystemService,
    Integrated,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackendDescription {
    pub kind: BackendKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable: Option<String>,
}

impl BackendDescription {
    pub const fn integrated() -> Self {
        Self {
            kind: BackendKind::Integrated,
            executable: None,
        }
    }

    pub fn command(kind: BackendKind, executable: impl Into<String>) -> Self {
        Self {
            kind,
            executable: Some(executable.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProviderId, Scope};

    #[test]
    fn fatal_error_envelope_has_a_stable_shape() {
        let error = PublicError::new(ErrorCode::NotFound, "aplicativo ausente", false);
        let envelope = Envelope::<()>::failure("info", error);
        let json = serde_json::to_value(envelope).unwrap();
        assert_eq!(json["contract"]["name"], CONTRACT_NAME);
        assert_eq!(json["contract"]["version"], CONTRACT_VERSION);
        assert_eq!(json["command"], "info");
        assert_eq!(json["status"], "failed");
        assert!(json["data"].is_null());
        assert_eq!(json["errors"][0]["code"], "not_found");
        assert_eq!(json["errors"][0]["retryable"], false);
    }

    #[test]
    fn scan_superseded_has_a_stable_machine_value() {
        assert_eq!(
            serde_json::to_value(ErrorCode::ScanSuperseded).unwrap(),
            "scan_superseded"
        );
    }

    #[test]
    fn availability_states_are_distinct_machine_values() {
        let values = [
            AvailabilityState::Available,
            AvailabilityState::Unknown,
            AvailabilityState::ToolMissing,
            AvailabilityState::ServiceUnavailable,
            AvailabilityState::AuthorizationRequired,
            AvailabilityState::AuthorizationDenied,
        ];
        let encoded: Vec<_> = values
            .iter()
            .map(|value| serde_json::to_string(value).unwrap())
            .collect();
        assert_eq!(
            encoded,
            [
                "\"available\"",
                "\"unknown\"",
                "\"tool_missing\"",
                "\"service_unavailable\"",
                "\"authorization_required\"",
                "\"authorization_denied\""
            ]
        );
    }

    #[test]
    fn source_scoped_errors_keep_provider_and_scope() {
        let error = PublicError::for_source(
            ErrorCode::ProviderToolMissing,
            "ferramenta ausente",
            true,
            Source::new(ProviderId::Flatpak, Scope::User),
        );
        let json = serde_json::to_value(error).unwrap();
        assert_eq!(json["source"]["provider"], "flatpak");
        assert_eq!(json["source"]["scope"], "user");
    }
}
