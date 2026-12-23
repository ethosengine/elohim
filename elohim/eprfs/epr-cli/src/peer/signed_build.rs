//! The signed brit build note a gate verdict row carries beside its plain slots (station
//! F1r-long-gates), judged offline, from the record alone, before `epr peer verdicts` prints it.
//!
//! Every recorded gate run signs a `brit.build@3` note for its verdict on its own device. The
//! writer (`emitGateVerdict`, gate-evidence.mjs) puts that note in one slot, `env:buildNote`: the
//! unpadded base64url of the note's stored JSON, `{epoch, scheme, key, sig, body}`. [`judge`]
//! re-encodes the body as brit signed it (canonical DAG-CBOR; the two CID fields are byte arrays
//! in JSON and tag-42 links in CBOR) and checks:
//!
//! - the epoch, read first, is [`BUILD_EPOCH`], and the scheme is one this build knows; else the
//!   note is held (`held: …`), neither forged nor authentic here;
//! - nothing in the note is unknown to this reader, and no field of its frame or body repeats. The one
//!   exception is a repeated key inside `hardwareProfile`, which is free JSON: its last value counts,
//!   and must be the one that was signed;
//! - the envelope's key is the key the body names in `agentId`, and the signature holds under it;
//! - the body's step is `gate:<project>` and its `inputsHash` the row's closure;
//! - the body's `success`, `commit`, note CID (`env:attestationId`) and build time (to the whole
//!   second, `env:observedAt`) are the row's, and the row's `env:agentId`, when it has one, names
//!   the signer. A row carries none today: `build put` prints a bare CID.
//!
//! **What the signature establishes.** This key recorded this success or failure for this step,
//! closure and commit, at this time and with this duration. It is not a derivation: it claims no
//! method, no projected input and no determinism, so nothing here is ever called `computed`.
//!
//! **What it does not cover.** The row's `carry`, `grant`, `hostClass` and `seconds` slots are not
//! in the signed body; whatever folded the row could have changed or dropped them. `observedAt` is
//! not signed either, but the note is refused on a row whose `observedAt` is not the signed
//! `builtAt`'s second.
//! [`SignedBuild`] therefore reports the signed time and duration, never the row's `seconds`.
//!
//! **What it does not prove: who the signer is.** The signer is read from the note itself, and a
//! row names none, so the check shows only that *some self-named key* signed these values. Any
//! process that can write or relay the row can sign its own verdict with a fresh key and pass, and
//! one that strips the note or changes its epoch leaves an unsigned or held row. This detects
//! accidental alteration, a stale note, and an edit that kept the original note; it is no defence
//! against forgery. So the binding is `device-key` or `self-named`, never a derivation's
//! `channel-claim`, which says that the device's channel record names the signer. Whose key a
//! self-named signer is, only the roster can say: `epr peer verdicts` adds that reading, the one a
//! derivation's signer gets, as [`SignedBuild::signer_read`]. A key it binds to no device, or to
//! another device than the row's own, ties the note to nothing here.
//!
//! A carried red whose store kept an earlier green has no note: its run signed none, and the stored
//! green's note is never attached to it.
//!
//! Reported only. No reuse, admission or draw decision reads these fields; the fence shadow does,
//! and it decides nothing. [`judge`] is pure over its inputs.

use base64::Engine;
use chrono::DateTime;
use cid::Cid;
use elohim_epr::signature::{Multikey, SignatureCheck, SignatureEnvelope, SignatureScheme};
use elohim_epr_rea::{participants::SignerReading, FlowEvent};
use eprfs_core::BlobCid;
use eprfs_peer::slots;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

use super::verdict_derivation::{hex, SIGNER_IS_DEVICE_KEY};
use super::{bounded, printable};

/// The signature domain brit signs an epoch-3 build note body under.
pub(crate) const BUILD_DOMAIN: &[u8] = b"brit:build@3:";
/// The one build-note epoch this reader judges: the first whose signed body names its commit.
pub(crate) const BUILD_EPOCH: u16 = 3;
/// How the cause begins when the signature holds and the signed verdict is red under a green row.
/// It has its own name because it speaks against the row and is no defect of the note. It is no
/// proof: whoever relays a green row can attach a red signed with a fresh key, so the cause names
/// the key that signed.
pub(crate) const SIGNED_RED: &str = "signed-red";

/// `signerBinding` when the signer is not the folded-from device's own key: only the note names it.
const SIGNER_IS_SELF_NAMED: &str = "self-named";
/// The longest time this reader takes; RFC 3339 to the nanosecond with an offset is 35 bytes.
const TIME_LIMIT: usize = 64;
const NOTE_SLOT: &str = "env:buildNote=";

/// What a verified build note establishes, as `epr peer verdicts --json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SignedBuild {
    /// CID of the signed note.
    pub note: String,
    /// The signer's canonical multikey, hex (`ed01` + the Ed25519 key), from the note body.
    pub signer: String,
    /// [`SIGNER_IS_DEVICE_KEY`] when the signer is the key of the device the record was folded
    /// from, else [`SIGNER_IS_SELF_NAMED`]. What each binding is worth is the caller's judgement.
    pub signer_binding: String,
    /// The signed time of the run.
    pub built_at: String,
    /// The signed duration. The row's own `seconds` is unsigned.
    pub duration_ms: u64,
    /// Whose key [`Self::signer`] is, by the reading device's roster alone. The record cannot say,
    /// so [`judge`] leaves it `None` and the caller that holds the roster fills it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signer_read: Option<SignerReading>,
}

/// What a verdict record claims about its build note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SignedBuildClaim {
    /// The record carries no build note.
    None,
    Verified(Box<SignedBuild>),
    /// A note that does not hold for this row, with a short named cause (`<cause>[: detail]`). The
    /// detail may quote the note, which anyone can write, so it is always [`printable`] and [`bounded`].
    Refused(String),
}

/// A note read for its epoch alone. A note without one is brit's frozen first format.
#[derive(Deserialize)]
struct NoteEpoch {
    #[serde(default)]
    epoch: Option<u64>,
}

/// The stored note at [`BUILD_EPOCH`]: brit's `EnvelopeNote`. Unknown and repeated fields are
/// refused.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildNote {
    epoch: u16,
    scheme: u16,
    #[serde(serialize_with = "as_bytes")]
    key: Vec<u8>,
    #[serde(serialize_with = "as_bytes")]
    sig: Vec<u8>,
    body: BuildBody,
}

/// The signed body: brit's `BuildBodyV3`, field for field.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BuildBody {
    commit: String,
    #[serde(deserialize_with = "whole_cid")]
    manifest_cid: Cid,
    step_name: String,
    inputs_hash: String,
    #[serde(deserialize_with = "whole_cid")]
    output_cid: Cid,
    agent_id: String,
    hardware_profile: serde_json::Value,
    build_duration_ms: u64,
    built_at: String,
    success: bool,
}

/// `key` and `sig` are byte strings in the note's DAG-CBOR and arrays in its JSON.
fn as_bytes<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_bytes(bytes)
}

/// A CID from its JSON byte array. The bytes must be exactly the CID's own: the CID parser alone
/// would drop any that follow it, and the re-encoding would hide them.
fn whole_cid<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Cid, D::Error> {
    let bytes = Vec::<u8>::deserialize(deserializer)?;
    let cid = Cid::try_from(bytes.as_slice()).map_err(D::Error::custom)?;
    if cid.to_bytes() == bytes {
        Ok(cid)
    } else {
        Err(D::Error::custom("bytes that are not the CID's own"))
    }
}

/// The one value of a slot. A repeated slot is named, never "the last one stands".
fn only<'a>(event: &'a FlowEvent, name: &str) -> Result<Option<&'a str>, String> {
    let prefix = format!("env:{name}=");
    let mut found = slots(event).filter_map(|slot| slot.strip_prefix(prefix.as_str()));
    match (found.next(), found.next()) {
        (_, Some(_)) => Err(format!("slot-duplicated: env:{name}")),
        (one, None) => Ok(one),
    }
}

/// The value of a slot the row must state for its note to be bound to it.
fn stated<'a>(event: &'a FlowEvent, name: &str) -> Result<&'a str, String> {
    only(event, name)?.ok_or_else(|| format!("slot-missing: env:{name}"))
}

/// Judge the build note a verdict record folded from device `via` carries. See the module doc.
pub(crate) fn judge(event: &FlowEvent, via: &str) -> SignedBuildClaim {
    if !slots(event).any(|slot| slot.starts_with(NOTE_SLOT)) {
        return SignedBuildClaim::None;
    }
    match verify(event, via) {
        Ok(verified) => SignedBuildClaim::Verified(Box::new(verified)),
        Err(cause) => SignedBuildClaim::Refused(bounded(&printable(&cause))),
    }
}

fn verify(event: &FlowEvent, via: &str) -> Result<SignedBuild, String> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(stated(event, "buildNote")?)
        .map_err(|error| format!("note-not-base64url: {error}"))?;
    let (note, signer, cid) = authentic(&bytes)?;
    bound(event, &note.body, &cid)?;
    let device = via
        .strip_prefix("did:key:")
        .and_then(|text| Multikey::parse(text).ok())
        .ok_or_else(|| format!("via-not-did-key: {via}"))?;
    Ok(SignedBuild {
        note: cid,
        signer: hex(signer.as_bytes()),
        signer_binding: if signer == device {
            SIGNER_IS_DEVICE_KEY
        } else {
            SIGNER_IS_SELF_NAMED
        }
        .to_string(),
        built_at: note.body.built_at,
        duration_ms: note.body.build_duration_ms,
        signer_read: None,
    })
}

/// The note, its signer and its CID, when the key its own body names signed it.
fn authentic(bytes: &[u8]) -> Result<(BuildNote, Multikey, String), String> {
    let undecodable = |error: serde_json::Error| format!("note-undecodable: {error}");
    // The epoch first: a note of any other epoch is held, whatever its frame carries.
    let epoch = serde_json::from_slice::<NoteEpoch>(bytes)
        .map_err(undecodable)?
        .epoch
        .unwrap_or(1);
    if epoch != u64::from(BUILD_EPOCH) {
        return Err(format!(
            "held: note epoch {epoch} (this reader knows {BUILD_EPOCH})"
        ));
    }
    let note = serde_json::from_slice::<BuildNote>(bytes).map_err(undecodable)?;
    if SignatureScheme::from_code(note.scheme).is_none() {
        return Err(format!("held: signature scheme {}", note.scheme));
    }
    let envelope = SignatureEnvelope {
        scheme: note.scheme,
        key: note.key.clone(),
        sig: note.sig.clone(),
    };
    let signer = envelope
        .multikey()
        .map_err(|error| format!("signer-key-invalid: {error}"))?;
    // Nothing is authenticated yet, so a name that is not a key is not quoted.
    let named = note.body.agent_id.as_bytes();
    if named.len() != 64 || !named.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("agent-id-not-signer: the note's body names no Ed25519 key".into());
    }
    if hex(signer.as_bytes()) != format!("ed01{}", note.body.agent_id) {
        return Err(format!(
            "agent-id-not-signer: the note's body names {}, its key is {}",
            note.body.agent_id,
            hex(signer.as_bytes())
        ));
    }
    let encoded = |error: String| format!("note-not-encodable: {error}");
    let (_, body) =
        BlobCid::encode_manifest(&note.body).map_err(|error| encoded(error.to_string()))?;
    match envelope.check_for(&signer, BUILD_DOMAIN, note.epoch, &body) {
        SignatureCheck::Verified => {}
        SignatureCheck::Invalid => return Err("signature-invalid".into()),
        SignatureCheck::Held { scheme } => return Err(format!("held: signature scheme {scheme}")),
    }
    let (cid, _) = BlobCid::encode_manifest(&note).map_err(|error| encoded(error.to_string()))?;
    Ok((note, signer, cid.to_string()))
}

/// Whether the signed body speaks for this row. The step and closure come first and the verdict
/// next, so a signed red under a green row is never named as some lesser mismatch.
fn bound(event: &FlowEvent, body: &BuildBody, cid: &str) -> Result<(), String> {
    let same = |cause: &str, signed: &str, row: &str| {
        if signed == row {
            Ok(())
        } else {
            Err(format!("{cause}: signed {signed}, the row says {row}"))
        }
    };
    same(
        "step-mismatch",
        &body.step_name,
        &format!("gate:{}", stated(event, "project")?),
    )?;
    same(
        "closure-mismatch",
        &body.inputs_hash,
        stated(event, "closure")?,
    )?;
    let row = stated(event, "success")?;
    if !body.success && row == "true" {
        return Err(format!(
            "{SIGNED_RED}: a note signed by ed01{} says this gate FAILED for this closure at {}, \
             under a row that says it passed",
            body.agent_id, body.commit
        ));
    }
    same("success-mismatch", &body.success.to_string(), row)?;
    same("commit-mismatch", &body.commit, stated(event, "commit")?)?;
    same("note-cid-mismatch", cid, stated(event, "attestationId")?)?;
    let observed = stated(event, "observedAt")?;
    let second = |raw: &str| {
        // The parser takes any number of digits in a fraction, and a verified time is printed.
        if raw.len() > TIME_LIMIT {
            return Err(format!("time-unreadable: {} bytes long", raw.len()));
        }
        DateTime::parse_from_rfc3339(raw)
            .map(|time| time.timestamp())
            .map_err(|error| format!("time-unreadable: {raw}: {error}"))
    };
    if second(&body.built_at)? != second(observed)? {
        same("observed-at-mismatch", &body.built_at, observed)?;
    }
    if let Some(agent) = only(event, "agentId")? {
        same("agent-id-mismatch", &body.agent_id, agent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
