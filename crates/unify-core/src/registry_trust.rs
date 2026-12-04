use crate::registry::{
    parse_source_registry, Artifact, DigestAlgorithm, RegisteredSource, SourceRegistry,
};
use anyhow::{bail, ensure, Context, Result};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};
use std::collections::BTreeSet;

pub const TRUST_SCHEMA_VERSION: u8 = 1;
pub const SIGNATURE_SCHEMA_VERSION: u8 = 1;
pub const ROTATION_SCHEMA_VERSION: u8 = 1;
const CLOCK_SKEW_SECONDS: u64 = 300;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryTrustPolicy {
    pub schema_version: u8,
    pub registry_id: String,
    pub keys: Vec<TrustedKey>,
    pub offline: OfflinePolicy,
    pub download: MetadataDownloadPolicy,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedKey {
    pub key_id: String,
    pub algorithm: SignatureAlgorithm,
    pub public_key: String,
    pub valid_from: u64,
    pub valid_until: Option<u64>,
    pub revoked_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignatureAlgorithm {
    Ed25519,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfflinePolicy {
    pub mode: OfflineMode,
    pub max_cache_age_seconds: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineMode {
    Disabled,
    AllowValidCache,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataDownloadPolicy {
    pub max_metadata_bytes: u64,
    pub connect_timeout_seconds: u64,
    pub read_timeout_seconds: u64,
    pub max_redirects: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrySignature {
    pub schema_version: u8,
    pub registry_id: String,
    pub revision: u64,
    pub algorithm: SignatureAlgorithm,
    pub key_id: String,
    pub signed_at: u64,
    pub expires_at: u64,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyRotation {
    pub schema_version: u8,
    pub registry_id: String,
    pub signer_key_id: String,
    pub new_key: TrustedKey,
    pub effective_at: u64,
    pub expires_at: Option<u64>,
    pub signature: String,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct VerifiedArtifact {
    pub artifact_id: String,
    pub digest_algorithm: DigestAlgorithm,
    pub digest: String,
    pub signature_key_id: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct VerifiedRegistry {
    pub registry_id: String,
    pub revision: u64,
    pub key_id: String,
    pub expires_at: u64,
}

pub fn bootstrap_key(
    registry_id: &str,
    public_key_hex: &str,
    valid_from: u64,
) -> Result<TrustedKey> {
    ensure!(!registry_id.trim().is_empty(), "registry_id vazio");
    let public_key = decode_hex::<32>(public_key_hex).context("public_key ed25519 inválida")?;
    Ok(TrustedKey {
        key_id: key_fingerprint(&public_key),
        algorithm: SignatureAlgorithm::Ed25519,
        public_key: public_key_hex.to_owned(),
        valid_from,
        valid_until: None,
        revoked_at: None,
    })
}

pub fn parse_trust_policy(input: &str) -> Result<RegistryTrustPolicy> {
    let policy: RegistryTrustPolicy =
        serde_json::from_str(input).context("política de confiança JSON inválida")?;
    validate_trust_policy(&policy)?;
    Ok(policy)
}

pub fn validate_trust_policy(policy: &RegistryTrustPolicy) -> Result<()> {
    ensure!(
        policy.schema_version == TRUST_SCHEMA_VERSION,
        "schema_version de confiança não suportada"
    );
    ensure!(!policy.registry_id.trim().is_empty(), "registry_id vazio");
    ensure!(!policy.keys.is_empty(), "política sem chaves");
    let mut ids = BTreeSet::new();
    for key in &policy.keys {
        validate_trusted_key(key)?;
        ensure!(ids.insert(&key.key_id), "key_id duplicado na política");
    }
    ensure!(
        policy.download.max_metadata_bytes > 0,
        "limite de metadados deve ser positivo"
    );
    ensure!(
        (1..=300).contains(&policy.download.connect_timeout_seconds),
        "timeout de conexão fora do limite"
    );
    ensure!(
        (1..=600).contains(&policy.download.read_timeout_seconds),
        "timeout de leitura fora do limite"
    );
    ensure!(
        policy.download.max_redirects <= 5,
        "redirects excedem o limite"
    );
    Ok(())
}

fn validate_trusted_key(key: &TrustedKey) -> Result<()> {
    ensure!(
        key.algorithm == SignatureAlgorithm::Ed25519,
        "algoritmo de assinatura não suportado"
    );
    let public_key = decode_hex::<32>(&key.public_key).context("public_key ed25519 inválida")?;
    ensure!(
        key.key_id == key_fingerprint(&public_key),
        "key_id não é o fingerprint SHA-256 da chave pública"
    );
    if let Some(valid_until) = key.valid_until {
        ensure!(
            valid_until > key.valid_from,
            "valid_until deve ser posterior a valid_from"
        );
    }
    Ok(())
}

pub fn key_fingerprint(public_key: &[u8; 32]) -> String {
    hex_encode(Sha256::digest(public_key).as_slice())
}

pub fn verify_registry(
    registry_bytes: &[u8],
    signature_json: &str,
    policy: &RegistryTrustPolicy,
    previous_revision: Option<u64>,
    now: u64,
) -> Result<(SourceRegistry, VerifiedRegistry)> {
    let registry_text =
        std::str::from_utf8(registry_bytes).context("registro não está em UTF-8")?;
    let registry = parse_source_registry(registry_text)?;
    let signature: RegistrySignature =
        serde_json::from_str(signature_json).context("assinatura JSON inválida")?;
    validate_trust_policy(policy)?;
    ensure!(
        signature.schema_version == SIGNATURE_SCHEMA_VERSION,
        "schema_version de assinatura não suportada"
    );
    ensure!(
        signature.registry_id == registry.registry.id,
        "assinatura de outro registro"
    );
    ensure!(
        signature.registry_id == policy.registry_id,
        "política de outro registro"
    );
    ensure!(
        signature.revision == registry.registry.revision,
        "revisão assinada diverge do registro"
    );
    ensure!(
        signature.expires_at == registry.registry.expires_at,
        "expiração assinada diverge do registro"
    );
    ensure!(signature.expires_at > now, "registro expirado");
    ensure!(
        signature.signed_at <= now.saturating_add(CLOCK_SKEW_SECONDS),
        "assinatura datada no futuro"
    );
    if let Some(previous) = previous_revision {
        ensure!(
            signature.revision > previous,
            "regressão de revisão recusada"
        );
    }

    let key = policy
        .keys
        .iter()
        .find(|key| key.key_id == signature.key_id)
        .context("chave assinante não está na política")?;
    validate_key_usable(key, now)?;
    ensure!(
        key.algorithm == signature.algorithm,
        "algoritmo diverge da política"
    );
    let public_key = decode_hex::<32>(&key.public_key)?;
    let verifying_key = VerifyingKey::from_bytes(&public_key).context("chave ed25519 inválida")?;
    let signature_bytes =
        decode_hex::<64>(&signature.signature).context("assinatura ed25519 inválida")?;
    let message = registry_signed_message(
        &signature.registry_id,
        signature.revision,
        signature.signed_at,
        signature.expires_at,
        &signature.key_id,
        registry_bytes,
    );
    verifying_key
        .verify(&message, &Signature::from_bytes(&signature_bytes))
        .context("assinatura do registro inválida")?;

    Ok((
        registry,
        VerifiedRegistry {
            registry_id: signature.registry_id,
            revision: signature.revision,
            key_id: signature.key_id,
            expires_at: signature.expires_at,
        },
    ))
}

pub fn verify_artifact(
    source: &RegisteredSource,
    artifact_bytes: &[u8],
    detached_signature_hex: Option<&str>,
    policy: &RegistryTrustPolicy,
    now: u64,
) -> Result<VerifiedArtifact> {
    validate_trust_policy(policy)?;
    if let Some(metadata_expires_at) = source.verification.metadata_expires_at {
        ensure!(metadata_expires_at > now, "metadados do artefato expirados");
    }
    ensure!(
        artifact_bytes.len() as u64 <= source.limits.max_download_bytes,
        "artefato excede limite de download"
    );

    let digest = match source.artifact.digest.algorithm {
        DigestAlgorithm::Sha256 => hex_encode(Sha256::digest(artifact_bytes).as_slice()),
        DigestAlgorithm::Sha512 => hex_encode(Sha512::digest(artifact_bytes).as_slice()),
    };
    ensure!(
        digest.eq_ignore_ascii_case(&source.artifact.digest.value),
        "digest do artefato diverge"
    );

    let mut signature_key_id = None;
    if let Some(signature) = &source.artifact.signature {
        if source.verification.require_signature || detached_signature_hex.is_some() {
            ensure!(
                signature.kind == "ed25519",
                "tipo de assinatura de artefato não suportado"
            );
            let detached =
                detached_signature_hex.context("assinatura destacada do artefato ausente")?;
            let key = policy
                .keys
                .iter()
                .find(|key| key.key_id == signature.key_id)
                .context("chave do artefato não está na política")?;
            validate_key_usable(key, now)?;
            let public_key = decode_hex::<32>(&key.public_key)?;
            let verifying_key = VerifyingKey::from_bytes(&public_key)?;
            let signature_bytes =
                decode_hex::<64>(detached).context("assinatura do artefato inválida")?;
            verifying_key
                .verify(
                    &artifact_signed_message(&source.artifact, artifact_bytes),
                    &Signature::from_bytes(&signature_bytes),
                )
                .context("assinatura do artefato inválida")?;
            signature_key_id = Some(signature.key_id.clone());
        }
    }
    if source.verification.require_signature {
        ensure!(
            signature_key_id.is_some(),
            "assinatura obrigatória do artefato ausente"
        );
    }

    Ok(VerifiedArtifact {
        artifact_id: source.artifact.id.clone(),
        digest_algorithm: source.artifact.digest.algorithm,
        digest,
        signature_key_id,
    })
}

pub fn artifact_signed_message(artifact: &Artifact, artifact_bytes: &[u8]) -> Vec<u8> {
    let mut message = b"unify-artifact-signature-v1 ".to_vec();
    push_bytes(&mut message, artifact.id.as_bytes());
    push_bytes(&mut message, artifact.url.as_bytes());
    push_bytes(
        &mut message,
        match artifact.digest.algorithm {
            DigestAlgorithm::Sha256 => b"sha256",
            DigestAlgorithm::Sha512 => b"sha512",
        },
    );
    push_bytes(&mut message, artifact.digest.value.as_bytes());
    message.extend_from_slice(Sha256::digest(artifact_bytes).as_slice());
    message
}

pub fn verify_key_rotation(
    input: &str,
    policy: &RegistryTrustPolicy,
    now: u64,
) -> Result<TrustedKey> {
    let rotation: KeyRotation = serde_json::from_str(input).context("rotação JSON inválida")?;
    validate_trust_policy(policy)?;
    validate_trusted_key(&rotation.new_key)?;
    ensure!(
        rotation.schema_version == ROTATION_SCHEMA_VERSION,
        "schema_version de rotação não suportada"
    );
    ensure!(
        rotation.registry_id == policy.registry_id,
        "rotação de outro registro"
    );
    ensure!(rotation.effective_at <= now, "rotação ainda não vigente");
    if let Some(expires_at) = rotation.expires_at {
        ensure!(expires_at > now, "rotação expirada");
    }
    ensure!(
        policy
            .keys
            .iter()
            .all(|key| key.key_id != rotation.new_key.key_id),
        "chave de rotação já presente"
    );
    let signer = policy
        .keys
        .iter()
        .find(|key| key.key_id == rotation.signer_key_id)
        .context("chave de rotação ausente na política")?;
    validate_key_usable(signer, now)?;
    let signer_public = decode_hex::<32>(&signer.public_key)?;
    let verifying_key = VerifyingKey::from_bytes(&signer_public)?;
    let new_public = decode_hex::<32>(&rotation.new_key.public_key)?;
    let signature = decode_hex::<64>(&rotation.signature)?;
    let message = rotation_signed_message(
        &rotation.registry_id,
        rotation.effective_at,
        rotation.expires_at,
        &rotation.signer_key_id,
        &rotation.new_key,
        &new_public,
    );
    verifying_key
        .verify(&message, &Signature::from_bytes(&signature))
        .context("assinatura da rotação inválida")?;
    Ok(rotation.new_key)
}

pub fn cached_registry_allowed(
    policy: &RegistryTrustPolicy,
    verified: &VerifiedRegistry,
    cached_at: u64,
    now: u64,
) -> Result<()> {
    ensure!(
        verified.expires_at > now,
        "cache expirado não pode ser usado offline"
    );
    match policy.offline.mode {
        OfflineMode::Disabled => bail!("uso offline do registro desabilitado"),
        OfflineMode::AllowValidCache => {
            ensure!(cached_at <= now, "cache datado no futuro");
            ensure!(
                now - cached_at <= policy.offline.max_cache_age_seconds,
                "cache offline excede a idade máxima"
            );
        }
    }
    Ok(())
}

fn validate_key_usable(key: &TrustedKey, now: u64) -> Result<()> {
    ensure!(key.valid_from <= now, "chave ainda não vigente");
    if let Some(valid_until) = key.valid_until {
        ensure!(valid_until > now, "chave expirada");
    }
    if let Some(revoked_at) = key.revoked_at {
        ensure!(revoked_at > now, "chave revogada");
    }
    Ok(())
}

pub fn registry_signed_message(
    registry_id: &str,
    revision: u64,
    signed_at: u64,
    expires_at: u64,
    key_id: &str,
    registry_bytes: &[u8],
) -> Vec<u8> {
    let mut message = b"unify-registry-signature-v1\0".to_vec();
    push_bytes(&mut message, registry_id.as_bytes());
    message.extend_from_slice(&revision.to_be_bytes());
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(&expires_at.to_be_bytes());
    push_bytes(&mut message, key_id.as_bytes());
    message.extend_from_slice(Sha256::digest(registry_bytes).as_slice());
    message
}

pub fn rotation_signed_message(
    registry_id: &str,
    effective_at: u64,
    expires_at: Option<u64>,
    signer_key_id: &str,
    new_key: &TrustedKey,
    new_public_key: &[u8; 32],
) -> Vec<u8> {
    let mut message = b"unify-registry-key-rotation-v1\0".to_vec();
    push_bytes(&mut message, registry_id.as_bytes());
    message.extend_from_slice(&effective_at.to_be_bytes());
    message.extend_from_slice(&expires_at.unwrap_or(0).to_be_bytes());
    push_bytes(&mut message, signer_key_id.as_bytes());
    push_bytes(&mut message, new_key.key_id.as_bytes());
    message.extend_from_slice(&new_key.valid_from.to_be_bytes());
    message.extend_from_slice(&new_key.valid_until.unwrap_or(0).to_be_bytes());
    message.extend_from_slice(&new_key.revoked_at.unwrap_or(0).to_be_bytes());
    message.extend_from_slice(new_public_key);
    message
}

fn push_bytes(message: &mut Vec<u8>, bytes: &[u8]) {
    message.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    message.extend_from_slice(bytes);
}

pub fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut output, "{byte:02x}").expect("escrita em String");
    }
    output
}

pub fn decode_hex<const N: usize>(input: &str) -> Result<[u8; N]> {
    ensure!(input.len() == N * 2, "hex com comprimento inválido");
    let mut output = [0_u8; N];
    for index in 0..N {
        output[index] =
            u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).context("hex inválido")?;
    }
    Ok(output)
}
