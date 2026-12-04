use crate::ProviderId;
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::collections::BTreeSet;

pub const SOURCE_REGISTRY_SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRegistry {
    pub schema_version: u8,
    pub registry: RegistryMetadata,
    pub applications: Vec<RegisteredApplication>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryMetadata {
    pub id: String,
    pub channel: RegistryChannel,
    pub revision: u64,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryChannel {
    Stable,
    Beta,
    Nightly,
    Local,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredApplication {
    pub id: String,
    pub name: String,
    pub summary: Option<String>,
    pub sources: Vec<RegisteredSource>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredSource {
    pub id: String,
    pub channel: RegistryChannel,
    pub provider: ProviderId,
    pub artifact: Artifact,
    pub compatibility: Compatibility,
    pub limits: DownloadLimits,
    pub verification: Verification,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub id: String,
    pub format: ArtifactFormat,
    pub url: String,
    pub architectures: Vec<Architecture>,
    pub digest: Digest,
    pub signature: Option<Signature>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactFormat {
    FlatpakRef,
    NativePackage,
    AppImage,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Architecture {
    X86_64,
    Aarch64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Digest {
    pub algorithm: DigestAlgorithm,
    pub value: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DigestAlgorithm {
    Sha256,
    Sha512,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signature {
    pub kind: String,
    pub key_id: String,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    pub distributions: Vec<String>,
    pub min_registry_schema: u8,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadLimits {
    pub max_download_bytes: u64,
    pub connect_timeout_seconds: u64,
    pub read_timeout_seconds: u64,
    pub max_redirects: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub upstream_url: Option<String>,
    pub metadata_expires_at: Option<u64>,
    pub require_signature: bool,
}

pub fn parse_source_registry(input: &str) -> Result<SourceRegistry> {
    let registry: SourceRegistry = serde_json::from_str(input).context("registro JSON inválido")?;
    validate_source_registry(&registry)?;
    Ok(registry)
}

pub fn validate_source_registry(registry: &SourceRegistry) -> Result<()> {
    ensure!(
        registry.schema_version == SOURCE_REGISTRY_SCHEMA_VERSION,
        "schema_version de registro não suportada"
    );
    ensure!(valid_id(&registry.registry.id), "id de registro inválido");
    ensure!(registry.registry.revision > 0, "revision deve ser positiva");
    ensure!(!registry.applications.is_empty(), "registro sem aplicações");

    let mut application_ids = BTreeSet::new();
    let mut source_keys = BTreeSet::new();
    let mut artifact_ids = BTreeSet::new();
    for application in &registry.applications {
        ensure!(valid_id(&application.id), "id de aplicação inválido");
        ensure!(
            !application.name.trim().is_empty(),
            "nome de aplicação vazio"
        );
        ensure!(
            application_ids.insert(&application.id),
            "id de aplicação duplicado"
        );
        ensure!(!application.sources.is_empty(), "aplicação sem fontes");
        for source in &application.sources {
            ensure!(valid_id(&source.id), "id de fonte inválido");
            ensure!(
                source_keys.insert((&application.id, &source.id, source.channel)),
                "fonte/canal ambíguo"
            );
            ensure!(valid_id(&source.artifact.id), "id de artefato inválido");
            ensure!(
                artifact_ids.insert(&source.artifact.id),
                "id de artefato duplicado"
            );
            validate_source(source)?;
        }
    }
    Ok(())
}

fn validate_source(source: &RegisteredSource) -> Result<()> {
    let compatible = matches!(
        (source.provider, source.artifact.format),
        (ProviderId::Flatpak, ArtifactFormat::FlatpakRef)
            | (ProviderId::Pacman, ArtifactFormat::NativePackage)
            | (ProviderId::Apt, ArtifactFormat::NativePackage)
            | (ProviderId::Dnf, ArtifactFormat::NativePackage)
            | (ProviderId::Zypper, ArtifactFormat::NativePackage)
            | (ProviderId::Snap, ArtifactFormat::NativePackage)
            | (ProviderId::AppImage, ArtifactFormat::AppImage)
    );
    ensure!(compatible, "provider/formato de artefato incompatível");
    ensure!(
        https_url(&source.artifact.url),
        "url de artefato deve ser HTTPS"
    );
    if let Some(url) = &source.verification.upstream_url {
        ensure!(https_url(url), "url upstream deve ser HTTPS");
    }
    if let Some(signature) = &source.artifact.signature {
        ensure!(
            !signature.kind.trim().is_empty(),
            "tipo de assinatura vazio"
        );
        ensure!(
            !signature.key_id.trim().is_empty(),
            "key_id de assinatura vazio"
        );
        if let Some(url) = &signature.url {
            ensure!(https_url(url), "url de assinatura deve ser HTTPS");
        }
    } else if source.verification.require_signature {
        bail!("assinatura exigida ausente");
    }

    ensure!(
        !source.artifact.architectures.is_empty(),
        "artefato sem arquiteturas"
    );
    let mut architectures = BTreeSet::new();
    for architecture in &source.artifact.architectures {
        ensure!(architectures.insert(architecture), "arquitetura duplicada");
    }
    let expected_len = match source.artifact.digest.algorithm {
        DigestAlgorithm::Sha256 => 64,
        DigestAlgorithm::Sha512 => 128,
    };
    ensure!(
        source.artifact.digest.value.len() == expected_len
            && source
                .artifact
                .digest
                .value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit()),
        "digest não corresponde ao algoritmo"
    );
    ensure!(
        !source.compatibility.distributions.is_empty(),
        "compatibilidade sem distribuições"
    );
    let mut distributions = BTreeSet::new();
    for distribution in &source.compatibility.distributions {
        ensure!(valid_distribution(distribution), "distribuição inválida");
        ensure!(distributions.insert(distribution), "distribuição duplicada");
    }
    ensure!(
        source.compatibility.min_registry_schema <= SOURCE_REGISTRY_SCHEMA_VERSION,
        "compatibilidade exige esquema futuro"
    );
    ensure!(
        source.limits.max_download_bytes > 0,
        "limite de download deve ser positivo"
    );
    ensure!(
        (1..=300).contains(&source.limits.connect_timeout_seconds),
        "timeout de conexão fora do limite"
    );
    ensure!(
        (1..=600).contains(&source.limits.read_timeout_seconds),
        "timeout de leitura fora do limite"
    );
    ensure!(
        source.limits.max_redirects <= 5,
        "redirects excedem o limite"
    );
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id.split('.').all(|part| !part.is_empty())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn valid_distribution(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        })
}

fn https_url(url: &str) -> bool {
    url.starts_with("https://")
        && !url
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte == b'@')
}
