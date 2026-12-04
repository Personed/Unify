use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use sha2::{Digest as ShaDigest, Sha256};
use unify_core::registry::parse_source_registry;
use unify_core::registry_trust::*;

const NOW: u64 = 1_700_000_000;

fn key(seed: u8) -> (SigningKey, String, String) {
    let signing = SigningKey::from_bytes(&[seed; 32]);
    let public = signing.verifying_key().to_bytes();
    (signing, hex_encode(&public), key_fingerprint(&public))
}

type TestKeyRow = (String, String, u64, Option<u64>, Option<u64>);

fn policy_json(keys: &[TestKeyRow]) -> String {
    let entries: Vec<_> = keys
        .iter()
        .map(
            |(public_key, key_id, valid_from, valid_until, revoked_at)| {
                json!({
                    "key_id": key_id,
                    "algorithm": "ed25519",
                    "public_key": public_key,
                    "valid_from": valid_from,
                    "valid_until": valid_until,
                    "revoked_at": revoked_at,
                })
            },
        )
        .collect();
    json!({
        "schema_version": 1,
        "registry_id": "org.unify.official",
        "keys": entries,
        "offline": {"mode": "allow_valid_cache", "max_cache_age_seconds": 3600},
        "download": {"max_metadata_bytes": 1048576, "connect_timeout_seconds": 10, "read_timeout_seconds": 30, "max_redirects": 2}
    })
    .to_string()
}

fn registry(revision: u64, expires_at: u64) -> String {
    include_str!("../../../contracts/examples/registry/valid.json")
        .replace("\"revision\": 1", &format!("\"revision\": {revision}"))
        .replace(
            "\"expires_at\": 1893456000",
            &format!("\"expires_at\": {expires_at}"),
        )
}

fn sign_registry(
    signing: &SigningKey,
    public_key: &str,
    registry_bytes: &[u8],
    revision: u64,
    signed_at: u64,
    expires_at: u64,
) -> String {
    let fingerprint = key_fingerprint(&decode_hex::<32>(public_key).unwrap());
    let message = registry_signed_message(
        "org.unify.official",
        revision,
        signed_at,
        expires_at,
        &fingerprint,
        registry_bytes,
    );
    let signature = signing.sign(&message).to_bytes();
    json!({
        "schema_version": 1,
        "registry_id": "org.unify.official",
        "revision": revision,
        "algorithm": "ed25519",
        "key_id": fingerprint,
        "signed_at": signed_at,
        "expires_at": expires_at,
        "signature": hex_encode(&signature),
    })
    .to_string()
}

fn setup() -> (SigningKey, String, String, String, String) {
    let (signing, public, id) = key(7);
    let policy = policy_json(&[(public.clone(), id, 1, None, None)]);
    let document = registry(2, NOW + 3600);
    let signature = sign_registry(&signing, &public, document.as_bytes(), 2, NOW, NOW + 3600);
    (signing, public, policy, document, signature)
}

fn schema(name: &str) -> serde_json::Value {
    let input = match name {
        "unify-registry-trust.schema.json" => {
            include_str!("../../../contracts/json/unify-registry-trust.schema.json")
        }
        "unify-registry-signature.schema.json" => {
            include_str!("../../../contracts/json/unify-registry-signature.schema.json")
        }
        "unify-registry-key-rotation.schema.json" => {
            include_str!("../../../contracts/json/unify-registry-key-rotation.schema.json")
        }
        _ => panic!("schema desconhecido"),
    };
    serde_json::from_str(input).unwrap()
}

fn fixture(name: &str) -> &'static str {
    match name {
        "trust-policy.json" => {
            include_str!("../../../contracts/examples/registry-trust/trust-policy.json")
        }
        "revoked-policy.json" => {
            include_str!("../../../contracts/examples/registry-trust/revoked-policy.json")
        }
        "rotation-policy.json" => {
            include_str!("../../../contracts/examples/registry-trust/rotation-policy.json")
        }
        "registry-revision2.json" => {
            include_str!("../../../contracts/examples/registry-trust/registry-revision2.json")
        }
        "registry-revision2.signature.json" => include_str!(
            "../../../contracts/examples/registry-trust/registry-revision2.signature.json"
        ),
        "attack-metadata.signature.json" => include_str!(
            "../../../contracts/examples/registry-trust/attack-metadata.signature.json"
        ),
        "expired.registry.json" => {
            include_str!("../../../contracts/examples/registry-trust/expired.registry.json")
        }
        "expired.signature.json" => {
            include_str!("../../../contracts/examples/registry-trust/expired.signature.json")
        }
        "tampered-registry.json" => {
            include_str!("../../../contracts/examples/registry-trust/tampered-registry.json")
        }
        "rotation.json" => include_str!("../../../contracts/examples/registry-trust/rotation.json"),
        _ => panic!("fixture desconhecido"),
    }
}

#[test]
fn static_fixtures_validate_schema_and_cryptographic_verification() {
    for (schema_name, fixture_name) in [
        ("unify-registry-trust.schema.json", "trust-policy.json"),
        ("unify-registry-trust.schema.json", "revoked-policy.json"),
        ("unify-registry-trust.schema.json", "rotation-policy.json"),
        (
            "unify-registry-signature.schema.json",
            "registry-revision2.signature.json",
        ),
        (
            "unify-registry-signature.schema.json",
            "expired.signature.json",
        ),
        ("unify-registry-key-rotation.schema.json", "rotation.json"),
    ] {
        let json: serde_json::Value = serde_json::from_str(fixture(fixture_name)).unwrap();
        jsonschema::validate(&schema(schema_name), &json).unwrap();
    }

    let policy = parse_trust_policy(fixture("trust-policy.json")).unwrap();
    let (_registry, verified) = verify_registry(
        fixture("registry-revision2.json").as_bytes(),
        fixture("registry-revision2.signature.json"),
        &policy,
        Some(1),
        NOW,
    )
    .unwrap();
    assert_eq!(verified.revision, 2);
    verify_key_rotation(fixture("rotation.json"), &policy, NOW).unwrap();

    let revoked = parse_trust_policy(fixture("revoked-policy.json")).unwrap();
    assert!(verify_registry(
        fixture("registry-revision2.json").as_bytes(),
        fixture("registry-revision2.signature.json"),
        &revoked,
        Some(1),
        NOW,
    )
    .is_err());
    assert!(verify_registry(
        fixture("expired.registry.json").as_bytes(),
        fixture("expired.signature.json"),
        &policy,
        Some(1),
        NOW,
    )
    .is_err());
    assert!(verify_registry(
        fixture("tampered-registry.json").as_bytes(),
        fixture("registry-revision2.signature.json"),
        &policy,
        Some(1),
        NOW,
    )
    .is_err());
    assert!(verify_registry(
        fixture("registry-revision2.json").as_bytes(),
        fixture("attack-metadata.signature.json"),
        &policy,
        Some(1),
        NOW,
    )
    .is_err());
}

#[test]
fn valid_signed_registry_is_accepted() {
    let (_signing, _public, policy, document, signature) = setup();
    let policy = parse_trust_policy(&policy).unwrap();
    let (registry, verified) =
        verify_registry(document.as_bytes(), &signature, &policy, Some(1), NOW).unwrap();
    assert_eq!(registry.registry.revision, 2);
    assert_eq!(verified.revision, 2);
}

#[test]
fn invalid_signature_expiration_revocation_and_rollback_are_rejected() {
    let (signing, public, policy, document, signature) = setup();
    let policy = parse_trust_policy(&policy).unwrap();

    let mut tampered = document.clone();
    tampered.replace_range(
        tampered.find("Editor").unwrap()..tampered.find("Editor").unwrap() + 6,
        "Evil  ",
    );
    assert!(verify_registry(tampered.as_bytes(), &signature, &policy, Some(1), NOW).is_err());

    let bad: serde_json::Value = serde_json::from_str(&signature).unwrap();
    let mut wrong = bad.clone();
    wrong["revision"] = json!(3);
    assert!(verify_registry(
        document.as_bytes(),
        &wrong.to_string(),
        &policy,
        Some(1),
        NOW
    )
    .is_err());
    let mut attacked_metadata = bad.clone();
    attacked_metadata["signed_at"] = json!(NOW - 1);
    attacked_metadata["expires_at"] = json!(NOW + 7200);
    assert!(verify_registry(
        document.as_bytes(),
        &attacked_metadata.to_string(),
        &policy,
        Some(1),
        NOW
    )
    .is_err());

    assert!(verify_registry(
        document.as_bytes(),
        &signature,
        &policy,
        Some(1),
        NOW + 3600
    )
    .is_err());
    assert!(verify_registry(document.as_bytes(), &signature, &policy, Some(2), NOW).is_err());

    let (_s, public_hex, fingerprint) = (
        signing,
        public.clone(),
        key_fingerprint(&decode_hex::<32>(&public).unwrap()),
    );
    let revoked_policy = policy_json(&[(public_hex.clone(), fingerprint, 1, None, Some(NOW - 1))]);
    let revoked_policy = parse_trust_policy(&revoked_policy).unwrap();
    assert!(verify_registry(
        document.as_bytes(),
        &signature,
        &revoked_policy,
        Some(1),
        NOW
    )
    .is_err());
}

#[test]
fn rotation_is_signed_and_effective_only_once() {
    let (old_signing, old_public, policy, _document, _signature) = setup();
    let old_id = key_fingerprint(&decode_hex::<32>(&old_public).unwrap());
    let (_new_signing, new_public, new_id) = key(9);
    let new_key = TrustedKey {
        key_id: new_id,
        algorithm: SignatureAlgorithm::Ed25519,
        public_key: new_public.clone(),
        valid_from: NOW,
        valid_until: None,
        revoked_at: None,
    };
    let new_public_bytes = decode_hex::<32>(&new_public).unwrap();
    let message = rotation_signed_message(
        "org.unify.official",
        NOW,
        Some(NOW + 3600),
        &old_id,
        &new_key,
        &new_public_bytes,
    );
    let rotation = json!({
        "schema_version": 1,
        "registry_id": "org.unify.official",
        "signer_key_id": old_id,
        "new_key": {
            "key_id": new_key.key_id,
            "algorithm": "ed25519",
            "public_key": new_key.public_key,
            "valid_from": new_key.valid_from,
            "valid_until": null,
            "revoked_at": null
        },
        "effective_at": NOW,
        "expires_at": NOW + 3600,
        "signature": hex_encode(&old_signing.sign(&message).to_bytes()),
    })
    .to_string();
    let parsed = parse_trust_policy(&policy).unwrap();
    let rotated = verify_key_rotation(&rotation, &parsed, NOW).unwrap();
    assert_eq!(rotated.key_id, key_fingerprint(&new_public_bytes));

    let mut tampered: serde_json::Value = serde_json::from_str(&rotation).unwrap();
    tampered["new_key"]["valid_from"] = json!(1);
    assert!(verify_key_rotation(&tampered.to_string(), &parsed, NOW).is_err());

    let mut updated_policy = parse_trust_policy(&policy).unwrap();
    updated_policy.keys.push(rotated);
    assert!(verify_key_rotation(&rotation, &updated_policy, NOW).is_err());
    assert!(verify_key_rotation(&rotation, &parsed, NOW - 1).is_err());
    assert!(verify_key_rotation(&rotation, &parsed, NOW + 3600).is_err());
}

fn artifact_fixture(
    signing: &SigningKey,
    public_key: &str,
    artifact_bytes: &[u8],
    metadata_expires_at: Option<u64>,
    max_download_bytes: u64,
) -> (unify_core::registry::RegisteredSource, String) {
    let key_id = key_fingerprint(&decode_hex::<32>(public_key).unwrap());
    let mut document: serde_json::Value = serde_json::from_str(&registry(2, NOW + 3600)).unwrap();
    let source = &mut document["applications"][0]["sources"][0];
    source["artifact"]["digest"]["value"] =
        json!(hex_encode(Sha256::digest(artifact_bytes).as_slice()));
    source["artifact"]["signature"]["kind"] = json!("ed25519");
    source["artifact"]["signature"]["key_id"] = json!(key_id);
    source["verification"]["metadata_expires_at"] = match metadata_expires_at {
        Some(value) => json!(value),
        None => json!(null),
    };
    source["limits"]["max_download_bytes"] = json!(max_download_bytes);
    let parsed = parse_source_registry(&document.to_string()).unwrap();
    let source = parsed
        .applications
        .into_iter()
        .next()
        .unwrap()
        .sources
        .into_iter()
        .next()
        .unwrap();
    let message = artifact_signed_message(&source.artifact, artifact_bytes);
    let signature = hex_encode(&signing.sign(&message).to_bytes());
    (source, signature)
}

#[test]
fn artifact_digest_signature_expiration_revocation_and_limits_are_enforced() {
    let (signing, public, policy_input, _document, _signature) = setup();
    let artifact_bytes = b"conteudo verificavel do artefato";
    let (source, artifact_signature) =
        artifact_fixture(&signing, &public, artifact_bytes, Some(NOW + 100), 1024);
    let policy = parse_trust_policy(&policy_input).unwrap();
    let verified = verify_artifact(
        &source,
        artifact_bytes,
        Some(&artifact_signature),
        &policy,
        NOW,
    )
    .unwrap();
    assert!(verified.signature_key_id.is_some());

    assert!(verify_artifact(
        &source,
        b"alterado",
        Some(&artifact_signature),
        &policy,
        NOW
    )
    .is_err());
    let mut bad_signature = artifact_signature.clone();
    let last = if bad_signature.ends_with('0') {
        '1'
    } else {
        '0'
    };
    bad_signature.replace_range(bad_signature.len() - 1.., &last.to_string());
    assert!(verify_artifact(&source, artifact_bytes, Some(&bad_signature), &policy, NOW).is_err());
    assert!(verify_artifact(&source, artifact_bytes, None, &policy, NOW).is_err());

    let key_id = key_fingerprint(&decode_hex::<32>(&public).unwrap());
    let revoked_input = policy_json(&[(public.clone(), key_id, 1, None, Some(NOW - 1))]);
    let revoked = parse_trust_policy(&revoked_input).unwrap();
    assert!(verify_artifact(
        &source,
        artifact_bytes,
        Some(&artifact_signature),
        &revoked,
        NOW
    )
    .is_err());

    let (expired_source, expired_signature) =
        artifact_fixture(&signing, &public, artifact_bytes, Some(NOW - 1), 1024);
    assert!(verify_artifact(
        &expired_source,
        artifact_bytes,
        Some(&expired_signature),
        &policy,
        NOW
    )
    .is_err());
    let (small_limit_source, small_limit_signature) =
        artifact_fixture(&signing, &public, artifact_bytes, Some(NOW + 100), 2);
    assert!(verify_artifact(
        &small_limit_source,
        artifact_bytes,
        Some(&small_limit_signature),
        &policy,
        NOW
    )
    .is_err());
}

#[test]
fn offline_cache_policy_is_explicit_and_never_extends_expiration() {
    let (_signing, _public, policy_input, document, signature) = setup();
    let policy = parse_trust_policy(&policy_input).unwrap();
    let (_registry, verified) =
        verify_registry(document.as_bytes(), &signature, &policy, Some(1), NOW).unwrap();
    cached_registry_allowed(&policy, &verified, NOW - 100, NOW).unwrap();
    assert!(cached_registry_allowed(&policy, &verified, NOW - 3601, NOW).is_err());
    assert!(cached_registry_allowed(&policy, &verified, NOW, NOW + 3600).is_err());

    let disabled = policy_input.replace("\"allow_valid_cache\"", "\"disabled\"");
    let disabled = parse_trust_policy(&disabled).unwrap();
    assert!(cached_registry_allowed(&disabled, &verified, NOW, NOW).is_err());
}

#[test]
fn bootstrap_key_binds_public_key_to_fingerprint() {
    let (_signing, public, _policy, _document, _signature) = setup();
    let key = bootstrap_key("org.unify.official", &public, 1).unwrap();
    assert_eq!(
        key.key_id,
        key_fingerprint(&decode_hex::<32>(&public).unwrap())
    );
    assert!(bootstrap_key("org.unify.official", "abcd", 1).is_err());
}

#[test]
fn policy_rejects_bad_key_identity_and_download_limits() {
    let (_signing, public, _policy, _document, _signature) = setup();
    let wrong_id = "00".repeat(32);
    let input = policy_json(&[(public, wrong_id, 1, None, None)]);
    assert!(parse_trust_policy(&input).is_err());

    let (_s, public, _p, _d, _sig) = setup();
    let id = key_fingerprint(&decode_hex::<32>(&public).unwrap());
    let mut input: serde_json::Value =
        serde_json::from_str(&policy_json(&[(public, id, 1, None, None)])).unwrap();
    input["download"]["max_redirects"] = json!(6);
    assert!(parse_trust_policy(&input.to_string()).is_err());
}
