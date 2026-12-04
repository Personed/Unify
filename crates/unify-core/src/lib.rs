//! Shared identity model and read-only provider boundary.
mod contract;
mod identity;
mod operation;
pub mod registry;
pub mod registry_trust;

pub use contract::{
    AvailabilityState, BackendDescription, BackendKind, ContractRef, Envelope, ErrorCode,
    ProviderAvailability, PublicError, ResponseStatus, CONTRACT_NAME, CONTRACT_VERSION,
};
pub use identity::{appstream_id, fallback_id, IdentityIndex};
pub use operation::{
    build_plan, fingerprint_effects, fingerprint_installation, select_exact_target,
    validate_confirmation, validate_plan, validate_target, OperationAction, OperationPlan,
    PlanConfidence, PlanConfirmation, PlanError, PlanInput, PlanPrecondition, PlannedEffect,
    PLAN_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Dnf,
    Apt,
    Pacman,
    Zypper,
    Snap,
    Flatpak,
    AppImage,
    #[serde(rename = "desktop_entry")]
    DesktopEntry,
}

impl ProviderId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dnf => "dnf",
            Self::Apt => "apt",
            Self::Pacman => "pacman",
            Self::Zypper => "zypper",
            Self::Snap => "snap",
            Self::Flatpak => "flatpak",
            Self::AppImage => "appimage",
            Self::DesktopEntry => "desktop_entry",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    System,
    User,
}

impl Scope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Source {
    pub provider: ProviderId,
    pub scope: Scope,
}

impl Source {
    pub const fn new(provider: ProviderId, scope: Scope) -> Self {
        Self { provider, scope }
    }

    pub fn key(self) -> String {
        format!("{}:{}", self.provider.as_str(), self.scope.as_str())
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Installation {
    pub source: Source,
    pub native_id: String,
    pub locator: String,
    pub version: Option<String>,
    pub architecture: Option<String>,
    pub origin: Option<String>,
    pub path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_uid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_entry_id: Option<String>,
}

impl Installation {
    pub fn new(provider: ProviderId, scope: Scope, native_id: &str, locator: &str) -> Self {
        Self {
            source: Source::new(provider, scope),
            native_id: native_id.into(),
            locator: locator.into(),
            version: None,
            architecture: None,
            origin: None,
            path: None,
            revision: None,
            owner_uid: None,
            display_name: None,
            desktop_entry_id: None,
        }
    }

    pub fn key(&self) -> String {
        let base = format!("{}:{}", self.source.key(), self.locator);
        self.owner_uid
            .map(|uid| format!("{base}#uid={uid}"))
            .unwrap_or(base)
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityEvidence {
    Manifest,
    AppStreamPackage,
    AppStreamLaunchable,
    FlatpakApplicationRef,
    DesktopEntry,
    NativeInstallation,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityTrust {
    #[default]
    Unverified,
    ProviderReported,
    CatalogMatched,
    ExplicitMapping,
}

impl IdentityTrust {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::ProviderReported => "provider_reported",
            Self::CatalogMatched => "catalog_matched",
            Self::ExplicitMapping => "explicit_mapping",
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub evidence: IdentityEvidence,
    #[serde(default)]
    pub identity_trust: IdentityTrust,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Unsupported,
    Unprivileged,
    RequiresAuthorization,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateSemantics {
    Unsupported,
    BestEffort,
    Transactional,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub discovery: bool,
    pub search: Operation,
    pub information: Operation,
    pub check_updates: Operation,
    pub install: Operation,
    pub update: Operation,
    pub remove: Operation,
    pub diagnose: Operation,
    pub repair: Operation,
    pub rollback: Operation,
    pub integrity: Operation,
    pub update_semantics: UpdateSemantics,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_operations_note: Option<String>,
}

impl Capabilities {
    pub const READ_ONLY: Self = Self {
        discovery: true,
        search: Operation::Unsupported,
        information: Operation::Unsupported,
        check_updates: Operation::Unsupported,
        install: Operation::Unsupported,
        update: Operation::Unsupported,
        remove: Operation::Unsupported,
        diagnose: Operation::Unsupported,
        repair: Operation::Unsupported,
        rollback: Operation::Unsupported,
        integrity: Operation::Unsupported,
        update_semantics: UpdateSemantics::Unsupported,
        write_operations_note: None,
    };

    pub fn with_write_operations_note(mut self, note: impl Into<String>) -> Self {
        self.write_operations_note = Some(note.into());
        self
    }
}

/// Each invocation returns a complete snapshot for exactly one source.
pub trait Provider {
    fn source(&self) -> Source;
    fn capabilities(&self) -> Capabilities;
    fn discover(&self) -> anyhow::Result<Vec<Installation>>;
}
