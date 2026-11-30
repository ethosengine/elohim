//! Known-answer vectors for consent-grant's three Ed25519 uses, frozen on ed25519-dalek 2.2.0
//! before the RUSTSEC-2026-0620 upgrade. Every expected value is a literal written from today's
//! output (2026-11-30); an upgrade must pass this file unedited, and if any answer moves it stops.
//!
//! - carrier statement v2: the envelope path (`elohim_epr` transcript v1, `verify_strict`);
//! - device consent: the raw path (`elohim:device-consent:v1:` ‖ CID, plain `proof::verify`),
//!   checked the way `verify.rs` checks a consent signature;
//! - DPoP EdDSA: this crate's own direct use of `VerifyingKey::verify_strict` (`dpop.rs`).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use consent_grant::carrier::statement_transcript;
use consent_grant::hash_shape::agent_public_key;
use consent_grant::{
    body_hash, check_proof, consent_message, proof_check, read_proof, verifier, CarrierKind,
    CarrierProof, ProofCheck, ProofFacts, ProofRefusal, ReplaySet, CONSENT_SIGNING_DOMAIN,
};
use ed25519_dalek::Signer;
use elohim_epr::proof::{self, AgentKeypair};
use elohim_epr::signature::SignatureEnvelope;

const SEED: [u8; 32] = [7u8; 32];
/// The agent key text of [`SEED`]'s public key, zero location bytes.
const AGENT: &str = "uhCAk6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iwAAAAA";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn keypair() -> AgentKeypair {
    AgentKeypair::from_secret(&SEED).unwrap()
}

fn agent_key_of(public_key: &[u8; 32]) -> String {
    let mut raw = vec![0x84, 0x20, 0x24];
    raw.extend_from_slice(public_key);
    raw.extend_from_slice(&[0; 4]);
    format!("u{}", URL_SAFE_NO_PAD.encode(raw))
}

// ---------------------------------------------------------------------------------------------
// Carrier statement v2 (carrier.rs CARRIER_DOMAIN `elohim:device-carrier:v2:`, CARRIER_EPOCH 0).
// ---------------------------------------------------------------------------------------------

const STATE: &str = "state-1";
const TRANSPORT: &str = "peer-a";
/// RFC 7636 appendix B's example S256 challenge.
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const CARRIER_TRANSCRIPT: &str = "0019656c6f68696d3a6465766963652d636172726965723a76323a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c636f64650a73746174652d310a706565722d610a45394d656c686f61324f77764672454d544a67754348616f654b3174385552576275474a537374772d634d";
const CARRIER_SIG: &str = "0fdd32ab9d8a88d757bb7e798c3bf966bcf236c0fe194080a673a88ceb4dbb9bae3773e69e0ae7d000cfc9028a89f8440033e6686d32150c2a8bc66e96dd9e0c";

#[test]
fn carrier_statement_v2_vector() {
    let kp = keypair();
    let pk = kp.public_key_bytes();
    assert_eq!(agent_key_of(&pk), AGENT);

    let transcript =
        statement_transcript(&pk, CarrierKind::Code, STATE, TRANSPORT, CHALLENGE).unwrap();
    assert_eq!(hex(&transcript), CARRIER_TRANSCRIPT);

    let proof = CarrierProof::sign(
        &kp,
        AGENT.to_string(),
        CarrierKind::Code,
        STATE,
        TRANSPORT,
        CHALLENGE,
    )
    .unwrap();
    assert_eq!(hex(&proof.envelope.sig), CARRIER_SIG);
    // The envelope signature is the plain signature over the transcript bytes.
    assert_eq!(hex(&proof::sign(&kp, &transcript)), CARRIER_SIG);
    assert_eq!(
        proof_check(
            &proof,
            AGENT,
            CarrierKind::Code,
            STATE,
            TRANSPORT,
            CHALLENGE
        ),
        ProofCheck::Verified
    );

    // A flipped signature bit, and a changed statement, are refused.
    let mut sig: [u8; 64] = proof.envelope.sig.clone().try_into().unwrap();
    sig[0] ^= 0x01;
    let flipped = CarrierProof {
        signer: AGENT.to_string(),
        envelope: SignatureEnvelope::ed25519(&pk, sig),
    };
    assert_eq!(
        proof_check(
            &flipped,
            AGENT,
            CarrierKind::Code,
            STATE,
            TRANSPORT,
            CHALLENGE
        ),
        ProofCheck::Invalid
    );
    assert_eq!(
        proof_check(
            &proof,
            AGENT,
            CarrierKind::Code,
            "state-2",
            TRANSPORT,
            CHALLENGE
        ),
        ProofCheck::Invalid
    );
    assert_eq!(
        proof_check(&proof, AGENT, CarrierKind::Ask, STATE, TRANSPORT, CHALLENGE),
        ProofCheck::Invalid
    );
}

// ---------------------------------------------------------------------------------------------
// Device consent (consent.rs CONSENT_SIGNING_DOMAIN; verified in verify.rs).
// ---------------------------------------------------------------------------------------------

const CONSENT_CID: &str = "bafyreietixh7hduwgh5pg7eubyqvr4kn7hopqwipswdz7necdf3fes6scm";
const CONSENT_MESSAGE: &str = "656c6f68696d3a6465766963652d636f6e73656e743a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d";
/// Equal to elohim-epr's raw `device consent` vector (same seed, same message).
const CONSENT_SIG: &str = "9e8efac2c3d4ba64531aa6669eaa567539db3a62ad9b40cab73108d4a791cbc10ea8259a5f51b2b26abf285f2867396e61857d2a1f6f818a62124d37cb9f3d07";
/// The signature as a consent record carries it: base64url, no padding.
const CONSENT_SIG_B64: &str =
    "no76wsPUumRTGqZmnqpWdTnbOmKtm0DKtzEI1KeRy8EOqCWaX1Gysmq_KF8oZzluYYV9Kh9vgYpiEk03y589Bw";

/// `verify.rs`'s `verifies`, composed from the same public parts: the agent key's ed25519 key,
/// the base64url signature, `elohim_epr::proof::verify`.
fn consent_verifies(signer: &str, message: &[u8], signature: &str) -> bool {
    let (Some(key), Ok(raw)) = (agent_public_key(signer), URL_SAFE_NO_PAD.decode(signature)) else {
        return false;
    };
    proof::verify(&key, message, &raw)
}

#[test]
fn device_consent_message_vector() {
    assert_eq!(CONSENT_SIGNING_DOMAIN, "elohim:device-consent:v1:");
    let message = consent_message(CONSENT_CID);
    assert_eq!(hex(&message), CONSENT_MESSAGE);

    let sig = proof::sign(&keypair(), &message);
    assert_eq!(hex(&sig), CONSENT_SIG);
    assert_eq!(URL_SAFE_NO_PAD.encode(&sig), CONSENT_SIG_B64);
    assert!(consent_verifies(AGENT, &message, CONSENT_SIG_B64));

    let mut flipped = sig.clone();
    flipped[40] ^= 0x01;
    assert!(!consent_verifies(
        AGENT,
        &message,
        &URL_SAFE_NO_PAD.encode(flipped)
    ));
    let other = consent_message("bafyreietixh7hduwgh5pg7eubyqvr4kn7hopqwipswdz7necdf3fes6scn");
    assert!(!consent_verifies(AGENT, &other, CONSENT_SIG_B64));
}

// ---------------------------------------------------------------------------------------------
// DPoP EdDSA (dpop.rs: the JWS signing input `header.claims`, `verify_strict`).
// ---------------------------------------------------------------------------------------------

const DPOP_X: &str = "6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw";
const DPOP_HEADER: &str = r#"{"typ":"dpop+jwt","alg":"EdDSA","jwk":{"kty":"OKP","crv":"Ed25519","x":"6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw"}}"#;
const DPOP_CLAIMS: &str = r#"{"jti":"vector-1","htm":"POST","htu":"/auth/consent/agree","iat":1700000000,"bsh":"47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"}"#;
const DPOP_INPUT: &str = "eyJ0eXAiOiJkcG9wK2p3dCIsImFsZyI6IkVkRFNBIiwiandrIjp7Imt0eSI6Ik9LUCIsImNydiI6IkVkMjU1MTkiLCJ4IjoiNmtwc1ktS2NVZ3EtOVZCN0V5N0YtWlZIZHE2LXZudVNRaDdxYVJSRzBpdyJ9fQ.eyJqdGkiOiJ2ZWN0b3ItMSIsImh0bSI6IlBPU1QiLCJodHUiOiIvYXV0aC9jb25zZW50L2FncmVlIiwiaWF0IjoxNzAwMDAwMDAwLCJic2giOiI0N0RFUXBqOEhCU2EtX1RJbVctNUpDZXVRZVJrbTVOTXBKV1pHM2hTdUZVIn0";
const DPOP_SIG: &str = "5059bbb610e090eda58d6d7bd55bc0bc7c63d1accd57d10da48b11cf915d0d11e125f765af1210cdfe42d56dbc3d6fb7385d15bf7662f14a64b91bccd364d304";
const DPOP_THUMBPRINT: &str = "--6IM5l0OosLj9yWskISYhUA3n_3CURQkmrYMSha_ck";

#[test]
fn dpop_eddsa_vector() {
    let sk = ed25519_dalek::SigningKey::from_bytes(&SEED);
    assert_eq!(
        URL_SAFE_NO_PAD.encode(sk.verifying_key().to_bytes()),
        DPOP_X
    );
    assert_eq!(
        body_hash(b""),
        "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"
    );

    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(DPOP_HEADER),
        URL_SAFE_NO_PAD.encode(DPOP_CLAIMS)
    );
    assert_eq!(input, DPOP_INPUT);
    let sig = sk.sign(input.as_bytes()).to_bytes();
    assert_eq!(hex(&sig), DPOP_SIG);

    // The algorithm verifier directly (verify_strict over the signing input) …
    let header: serde_json::Value = serde_json::from_str(DPOP_HEADER).unwrap();
    let jwk = header["jwk"].as_object().unwrap();
    let eddsa = verifier("EdDSA").unwrap();
    eddsa.verify(jwk, input.as_bytes(), &sig).unwrap();

    // … and the whole read path a request goes through.
    let compact = format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig));
    let read = read_proof(&compact).unwrap();
    assert_eq!(read.key.thumbprint, DPOP_THUMBPRINT);
    let facts = ProofFacts {
        method: "POST",
        path: "/auth/consent/agree",
        body: b"",
        now_secs: 1_700_000_000,
    };
    let key = check_proof(Some(&compact), None, &facts, &ReplaySet::new()).unwrap();
    assert_eq!(key.thumbprint, DPOP_THUMBPRINT);

    // A flipped signature bit, and a changed signing input, are refused.
    let mut flipped = sig;
    flipped[0] ^= 0x01;
    assert!(eddsa.verify(jwk, input.as_bytes(), &flipped).is_err());
    assert_eq!(
        read_proof(&format!("{input}.{}", URL_SAFE_NO_PAD.encode(flipped))),
        Err(ProofRefusal::Invalid {
            why: "bad signature"
        })
    );
    let changed_claims = DPOP_CLAIMS.replace("vector-1", "vector-2");
    let changed = format!(
        "{}.{}.{}",
        URL_SAFE_NO_PAD.encode(DPOP_HEADER),
        URL_SAFE_NO_PAD.encode(changed_claims),
        URL_SAFE_NO_PAD.encode(sig)
    );
    assert_eq!(
        read_proof(&changed),
        Err(ProofRefusal::Invalid {
            why: "bad signature"
        })
    );
}
