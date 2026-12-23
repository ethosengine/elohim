//! A brit build note signed by a key a test holds, as `brit-build-ref build put` stores it: for
//! tests that need a note the reader verifies on a row of their own.
use cid::Cid;
use elohim_epr::signature::{signing_transcript, Multikey};
use elohim_epr_cli::device_key::DeviceKey;
use eprfs_core::BlobCid;
use serde_json::{json, Value};

fn as_bytes<S: serde::Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
    to.serialize_bytes(bytes)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    commit: String,
    manifest_cid: Cid,
    step_name: String,
    inputs_hash: String,
    output_cid: Cid,
    agent_id: String,
    hardware_profile: Value,
    build_duration_ms: u64,
    built_at: String,
    success: bool,
}

#[derive(serde::Serialize)]
struct Note {
    epoch: u16,
    scheme: u16,
    #[serde(serialize_with = "as_bytes")]
    key: Vec<u8>,
    #[serde(serialize_with = "as_bytes")]
    sig: Vec<u8>,
    body: Body,
}

/// A signed note, as a verdict row names it.
pub struct Signed {
    /// The note's CID: the row's `env:attestationId`.
    pub cid: String,
    /// The row's `env:buildNote`.
    pub slot: String,
}

/// The stored note `stored`, whatever its body now says, signed by `key` instead.
pub fn resigned(mut stored: Value, key: &DeviceKey) -> Signed {
    use base64::Engine;
    let multikey = Multikey::ed25519(&key.public_key_bytes());
    let agent: String = multikey
        .key_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let text = |name: &str| stored["body"][name].as_str().unwrap().to_string();
    let link = |name: &str| {
        let bytes: Vec<u8> = serde_json::from_value(stored["body"][name].clone()).unwrap();
        Cid::try_from(bytes.as_slice()).unwrap()
    };
    let body = Body {
        commit: text("commit"),
        manifest_cid: link("manifestCid"),
        step_name: text("stepName"),
        inputs_hash: text("inputsHash"),
        output_cid: link("outputCid"),
        agent_id: agent,
        hardware_profile: stored["body"]["hardwareProfile"].clone(),
        build_duration_ms: stored["body"]["buildDurationMs"].as_u64().unwrap(),
        built_at: text("builtAt"),
        success: stored["body"]["success"].as_bool().unwrap(),
    };
    let (_, signed) = BlobCid::encode_manifest(&body).unwrap();
    let transcript =
        signing_transcript(b"brit:build@3:", 3, 0, multikey.as_bytes(), &signed).unwrap();
    let note = Note {
        epoch: 3,
        scheme: 0,
        key: multikey.as_bytes().to_vec(),
        sig: key.sign(&transcript).to_vec(),
        body,
    };
    stored["body"]["agentId"] = json!(note.body.agent_id);
    stored["key"] = json!(note.key);
    stored["sig"] = json!(note.sig);
    Signed {
        cid: BlobCid::encode_manifest(&note).unwrap().0.to_string(),
        slot: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(stored.to_string()),
    }
}
