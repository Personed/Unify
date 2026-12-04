use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use std::{env, fs, path::Path};
use unify_core::registry_trust::*;

const NOW: u64 = 1_700_000_000;

fn key(seed: u8) -> (SigningKey, String, String) {
    let signing = SigningKey::from_bytes(&[seed; 32]);
    let public = signing.verifying_key().to_bytes();
    (signing, hex_encode(&public), key_fingerprint(&public))
}

fn trusted_key(public_key: &str, key_id: &str, revoked_at: Option<u64>) -> serde_json::Value {
    json!({
        "key_id": key_id,
        "algorithm": "ed25519",
        "public_key": public_key,
        "valid_from": 1,
        "valid_until": null,
        "revoked_at": revoked_at,
    })
}

fn policy(entries: Vec<serde_json::Value>) -> serde_json::Value {
    json!({
        "schema_version": 1,
        "registry_id": "org.unify.official",
        "keys": entries,
        "offline": {"mode": "allow_valid_cache", "max_cache_age_seconds": 3600},
        "download": {"max_metadata_bytes": 1048576, "connect_timeout_seconds": 10, "read_timeout_seconds": 30, "max_redirects": 2}
    })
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
    key_id: &str,
    document: &[u8],
    revision: u64,
    signed_at: u64,
    expires_at: u64,
) -> serde_json::Value {
    let message = registry_signed_message(
        "org.unify.official",
        revision,
        signed_at,
        expires_at,
        key_id,
        document,
    );
    json!({
        "schema_version": 1,
        "registry_id": "org.unify.official",
        "revision": revision,
        "algorithm": "ed25519",
        "key_id": key_id,
        "signed_at": signed_at,
        "expires_at": expires_at,
        "signature": hex_encode(&signing.sign(&message).to_bytes()),
    })
}

fn write(path: &Path, name: &str, contents: impl AsRef<[u8]>) {
    fs::write(path.join(name), contents).expect("gravar fixture");
}

fn main() {
    let output = env::args()
        .nth(1)
        .unwrap_or_else(|| "contracts/examples/registry-trust".to_owned());
    let output = Path::new(&output);
    fs::create_dir_all(output).expect("criar diretório de fixtures");

    let (old_signing, old_public, old_id) = key(7);
    let (_new_signing, new_public, new_id) = key(9);
    let old_key = trusted_key(&old_public, &old_id, None);
    let new_key = TrustedKey {
        key_id: new_id.clone(),
        algorithm: SignatureAlgorithm::Ed25519,
        public_key: new_public.clone(),
        valid_from: NOW,
        valid_until: None,
        revoked_at: None,
    };

    write(
        output,
        "trust-policy.json",
        serde_json::to_string_pretty(&policy(vec![old_key.clone()])).unwrap(),
    );
    write(
        output,
        "revoked-policy.json",
        serde_json::to_string_pretty(&policy(vec![trusted_key(
            &old_public,
            &old_id,
            Some(NOW - 1),
        )]))
        .unwrap(),
    );

    let valid_registry = registry(2, NOW + 3600);
    write(output, "registry-revision2.json", &valid_registry);
    let valid_signature = sign_registry(
        &old_signing,
        &old_id,
        valid_registry.as_bytes(),
        2,
        NOW,
        NOW + 3600,
    );
    write(
        output,
        "registry-revision2.signature.json",
        serde_json::to_string_pretty(&valid_signature).unwrap(),
    );

    let mut attack_signature = valid_signature.clone();
    attack_signature["signed_at"] = json!(NOW - 1);
    attack_signature["expires_at"] = json!(NOW + 7200);
    write(
        output,
        "attack-metadata.signature.json",
        serde_json::to_string_pretty(&attack_signature).unwrap(),
    );

    let expired_registry = registry(2, NOW - 1);
    write(output, "expired.registry.json", &expired_registry);
    let expired_signature = sign_registry(
        &old_signing,
        &old_id,
        expired_registry.as_bytes(),
        2,
        NOW - 3600,
        NOW - 1,
    );
    write(
        output,
        "expired.signature.json",
        serde_json::to_string_pretty(&expired_signature).unwrap(),
    );

    let mut tampered = valid_registry.clone();
    tampered.replace_range(
        tampered.find("Editor").unwrap()..tampered.find("Editor").unwrap() + 6,
        "Evil  ",
    );
    write(output, "tampered-registry.json", tampered);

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
    });
    write(
        output,
        "rotation.json",
        serde_json::to_string_pretty(&rotation).unwrap(),
    );
    write(
        output,
        "rotation-policy.json",
        serde_json::to_string_pretty(&policy(vec![
            old_key,
            trusted_key(&new_public, &new_id, None),
        ]))
        .unwrap(),
    );
}
