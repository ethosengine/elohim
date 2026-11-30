use elohim_epr::{
    epr::{EPR_SIGNATURE_DOMAIN, EPR_SIGNATURE_EPOCH},
    proof::AgentKeypair,
    signature::SignatureEnvelope,
    Epr,
};
use std::fs;
use std::path::PathBuf;

#[test]
fn all_vectors_verify_under_their_public_key() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/signed_eprs.json");
    let raw = fs::read_to_string(&path)
        .expect("run: cargo run -p elohim-epr --example gen_vectors first");
    let vectors: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();

    for v in &vectors {
        let envelope = serde_json::from_value(v["envelope"].clone()).unwrap();
        let payload_hex = v["payload_hex"].as_str().unwrap();
        let payload = hex::decode(payload_hex).unwrap();
        let pk_hex = v["public_key_hex"].as_str().unwrap();
        let pk_bytes = hex::decode(pk_hex).unwrap();
        let mut pk = [0u8; 32];
        pk.copy_from_slice(&pk_bytes);

        let epr = Epr { envelope, payload };
        epr.verify_with_key(&pk).expect("vector must verify");
    }
}

#[test]
fn all_vectors_resign_to_their_recorded_signature() {
    let vectors_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let keypair_raw = fs::read_to_string(vectors_dir.join("keypairs.json")).unwrap();
    let keypair: serde_json::Value = serde_json::from_str(&keypair_raw).unwrap();
    let seed = hex::decode(keypair["seed_hex"].as_str().unwrap()).unwrap();
    let keypair = AgentKeypair::from_secret(&seed).unwrap();

    let vectors_raw = fs::read_to_string(vectors_dir.join("signed_eprs.json")).unwrap();
    let vectors: Vec<serde_json::Value> = serde_json::from_str(&vectors_raw).unwrap();

    for vector in &vectors {
        let envelope = serde_json::from_value(vector["envelope"].clone()).unwrap();
        let payload = hex::decode(vector["payload_hex"].as_str().unwrap()).unwrap();
        let epr = Epr { envelope, payload };
        let canonical = epr.envelope.canonical_bytes(&epr.payload).unwrap();
        let signature = SignatureEnvelope::sign_ed25519(
            &keypair,
            EPR_SIGNATURE_DOMAIN,
            EPR_SIGNATURE_EPOCH,
            &canonical,
        );

        assert_eq!(
            hex::encode(signature.sig),
            vector["signature_hex"].as_str().unwrap(),
            "{}",
            vector["label"].as_str().unwrap()
        );
    }
}

/// The same tracked fixtures, each with one byte of its signature changed, and each with one
/// byte of its signed payload changed: neither verifies.
#[test]
fn tampered_vectors_do_not_verify() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/signed_eprs.json");
    let vectors: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(vectors.len(), 3);

    for v in &vectors {
        let label = v["label"].as_str().unwrap();
        let envelope: elohim_epr::Envelope = serde_json::from_value(v["envelope"].clone()).unwrap();
        let payload = hex::decode(v["payload_hex"].as_str().unwrap()).unwrap();
        let pk: [u8; 32] = hex::decode(v["public_key_hex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();

        let mut bad_sig = Epr {
            envelope: envelope.clone(),
            payload: payload.clone(),
        };
        bad_sig.envelope.proof.envelope.sig[0] ^= 0x01;
        assert!(
            bad_sig.verify_with_key(&pk).is_err(),
            "{label}: a changed signature byte must not verify"
        );

        let mut bad_payload = payload.clone();
        let last = bad_payload.len() - 1;
        bad_payload[last] ^= 0x01;
        let bad_body = Epr {
            envelope,
            payload: bad_payload,
        };
        assert!(
            bad_body.verify_with_key(&pk).is_err(),
            "{label}: a changed signed byte must not verify"
        );
    }
}
