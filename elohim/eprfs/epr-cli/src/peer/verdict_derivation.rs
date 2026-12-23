//! The typed gate `Produce` a sibling device crossed with its verdict (station F1r, consumer half):
//! judged offline, from the record alone, before `epr peer verdicts` prints what it claims.
//!
//! A typed verdict carries five slots beside the legacy `env:` ones: `env:derivationMethod`,
//! `env:derivationInput`, `env:derivationNote` (CIDs), `env:derivationBytes` (standard base64 of
//! the brit derivation note exactly as stored) and `env:resultBytes` (standard base64 of the exact
//! `result.json` bytes). The note is the canonical DAG-CBOR map `{epoch, scheme, key, sig, body}`;
//! its signature is transcript v1 under [`DERIVATION_DOMAIN`] over `body` as stored, never
//! re-encoded. [`judge`] verifies everything the record can prove by itself:
//!
//! - the note's bytes hash to `env:derivationNote`;
//! - its epoch, read first, is [`DERIVATION_EPOCH`], else the note is held whatever its frame
//!   carries (neither forged nor authentic here);
//! - at that epoch the note decodes with nothing unknown (the frame is outside the signature, so a
//!   frame-level `ext` is refused), and its scheme is known, else it is held;
//! - the record's only `env:agentId` names the note's signer (the brit signer is a credential of
//!   its own, so the channel-authenticated record is what claims it for the device), and the
//!   signature holds under that key;
//! - whether the signer is also the folded-from device's own key is reported as `signerBinding`
//!   (`device-key` or `channel-claim`), never refused: its worth is the caller's judgement. Whose
//!   key the roster says it is needs the roster, so `epr peer verdicts` prints that apart, as
//!   `signerRead` ([`signer_did`]);
//! - the body is a [`DerivationRecord`] in the current epoch, its `computedBy` names the signer
//!   (ark's `signed_by` rule), its basis is `computed` and the row names no measurement, and its
//!   key is the method and input the record names;
//! - its `output` is the event's resource and the CID of the one-entry tree holding
//!   `result.json` = `env:resultBytes`, and those bytes are JSON.
//!
//! What the result JSON says about the gate is the caller's to judge; it is carried, uninterpreted.
//! [`judge_under_grant`] reads a carried measurement by the same checks, with its signed grant.
//! Pure over its inputs: no filesystem, network or process.

use base64::Engine;
use elohim_epr::signature::{Multikey, SignatureCheck, SignatureEnvelope, SignatureScheme};
use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
use eprfs_core::{
    encode_tree, BlobCid, DerivationBasis, DerivationRecord, EprRef, KeyInput, TreeEntry,
    TreeEntryKind, TreeLimits, TreeNode, Witness,
};
use eprfs_peer::{slots, VIA_SLOT};
use serde::{Deserialize, Serialize};

use crate::artifact::gate_produce::{carried_key, carried_project, is_measure};
use crate::artifact::gate_use::full_keyed_pass;

/// The signature domain brit signs a derivation note body under.
pub(crate) const DERIVATION_DOMAIN: &[u8] = b"brit:derivation@2:";
/// The only note epoch this reader knows.
pub(crate) const DERIVATION_EPOCH: u16 = 2;

const METHOD_SLOT: &str = "env:derivationMethod=";
const INPUT_SLOT: &str = "env:derivationInput=";
const NOTE_SLOT: &str = "env:derivationNote=";
const BYTES_SLOT: &str = "env:derivationBytes=";
const RESULT_SLOT: &str = "env:resultBytes=";
/// The five slots a typed verdict carries, each exactly once.
const TYPED_SLOTS: [&str; 5] = [METHOD_SLOT, INPUT_SLOT, NOTE_SLOT, BYTES_SLOT, RESULT_SLOT];
/// The one file of the signed output tree.
const RESULT_NAME: &[u8] = b"result.json";
/// The slot naming the agent key that computed the verdict.
const AGENT_SLOT: &str = "env:agentId=";
/// `signerBinding` when the note signer is the folded-from device's own key.
pub(crate) const SIGNER_IS_DEVICE_KEY: &str = "device-key";
/// `signerBinding` when the signer is another key the device's channel record names.
pub(crate) const SIGNER_IS_CHANNEL_CLAIM: &str = "channel-claim";

/// What a verified typed verdict establishes, as `epr peer verdicts --json` prints it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerifiedDerivation {
    /// CID of the Produce record as its device wrote it: the folded record without its `via:`.
    pub produce: String,
    /// Absent on generic readers. Only set after reconstructing the corpus key and links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corpus_verified: Option<u8>,
    /// The signed output: the one-entry tree holding `result.json`.
    pub output: String,
    pub method: String,
    pub input: String,
    /// `projected` or `raw`.
    pub input_form: String,
    /// CID of the brit derivation note.
    pub note: String,
    /// The note signer's canonical multikey, hex (`ed01` + the Ed25519 key).
    pub signer: String,
    /// [`SIGNER_IS_DEVICE_KEY`] when the signer is the key of the device the record was folded
    /// from, else [`SIGNER_IS_CHANNEL_CLAIM`]: that device's channel record names the signer in
    /// `env:agentId`. What each binding is worth is the caller's judgement.
    pub signer_binding: String,
    /// Always `computed` from [`judge`], which refuses any other basis.
    pub basis: String,
    pub deterministic: bool,
    /// `result.json`, parsed and uninterpreted.
    pub result: serde_json::Value,
}

/// A verified note's `signer` as the roster names keys, `did:key:…`; `None` when it is not a
/// multikey in lowercase hex, which neither judge of a signed note ever returns.
pub(super) fn signer_did(signer: &str) -> Option<String> {
    let bytes = crate::device_key::hex_decode_lower(signer)?;
    let key = Multikey::from_bytes(bytes).ok()?;
    Some(format!("did:key:{key}"))
}

/// What a verdict record claims about its derivation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DerivationClaim {
    /// A legacy verdict: no Produce, and none of the five slots.
    None,
    Verified(Box<VerifiedDerivation>),
    /// A typed claim that does not hold, with a short named cause (`<cause>[: detail]`). The detail
    /// may quote the record, so it is cut to a bound.
    Refused(String),
}

/// A carried measurement whose signature holds and whose signed grant is the one its row names.
/// Beside [`VerifiedDerivation`] and never in its place: nothing that reuses a verdict reads it.
/// Whether the grant itself stood is not said here; `epr flow carry admit-verdict` answers that.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnderGrant {
    pub grant: String,
    /// The note signer's canonical multikey, hex, as [`VerifiedDerivation::signer`].
    pub signer: String,
    /// As [`VerifiedDerivation::signer_binding`].
    pub signer_binding: String,
    pub carry: String,
}

/// A CBOR byte string, refusing any other major type.
struct NoteBytes(Vec<u8>);

impl<'de> Deserialize<'de> for NoteBytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = NoteBytes;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a byte string")
            }
            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<NoteBytes, E> {
                Ok(NoteBytes(v.to_vec()))
            }
            fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<NoteBytes, E> {
                Ok(NoteBytes(v))
            }
        }
        deserializer.deserialize_byte_buf(Visitor)
    }
}

/// A note frame read for its epoch alone, whatever else it carries: a newer writer's frame may
/// carry fields this reader does not know, and is held for that epoch, never refused as invalid.
#[derive(Deserialize)]
struct FrameEpoch {
    epoch: u64,
}

/// The stored derivation note at the current epoch. Unknown fields are refused: a field this
/// reader cannot see may narrow what the note means, and the frame is outside the signature, so it
/// has no `ext` namespace (a frame-level `ext` is refused too).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedNote {
    epoch: u16,
    scheme: u16,
    key: NoteBytes,
    sig: NoteBytes,
    body: NoteBytes,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// ark's `signed_by`: `computedBy` names the signer as its multikey hex (`ed01` + key) or as the
/// bare public key hex, case ignored.
fn computed_by_names(computed_by: &str, signer: &Multikey) -> bool {
    let agent = computed_by.to_ascii_lowercase();
    agent == hex(signer.as_bytes()) || agent == hex(signer.key_bytes())
}

/// The CID of the tree whose one entry is `result.json` holding `result`.
fn result_tree(result: &[u8]) -> Result<BlobCid, String> {
    let tree = TreeNode::new(vec![TreeEntry {
        name: RESULT_NAME.to_vec(),
        kind: TreeEntryKind::File {
            blob: BlobCid::compute_raw(result).into(),
            executable: false,
        },
    }])
    .map_err(|error| format!("result-tree: {error}"))?;
    Ok(encode_tree(&tree, &TreeLimits::default())
        .map_err(|error| format!("result-tree: {error}"))?
        .0)
}

fn is_typed(event: &FlowEvent) -> bool {
    event.action == ReaVerb::Produce
        || TYPED_SLOTS
            .iter()
            .any(|prefix| slots(event).any(|slot| slot.starts_with(prefix)))
}

/// Every project the row names, however many.
fn projects(event: &FlowEvent) -> impl Iterator<Item = &str> {
    slots(event).filter_map(|slot| slot.strip_prefix("env:project="))
}

/// Judge the grant a measure's row says it was carried under. `None` for a row of any other
/// project, and for an untyped red, which claims no signed grant.
pub(crate) fn judge_under_grant(
    event: &FlowEvent,
    via: &str,
) -> Option<Result<UnderGrant, String>> {
    let project = super::one_slot(event, "env:project=")?;
    let green = super::one_slot(event, "env:success=") == Some("true");
    if !is_measure(project) || !(green || is_typed(event)) {
        return None;
    }
    let read = || {
        if !green {
            return Err("success-mismatch: a signed pass under a row that is not green".into());
        }
        let stated = |name: &str| {
            super::one_slot(event, &format!("env:{name}="))
                .ok_or_else(|| format!("{name}-missing: the row names no one {name}"))
        };
        let (grant, carry) = (stated("grant")?, stated("carry")?);
        let under = |basis: &DerivationBasis| match basis {
            DerivationBasis::UnderGrant { grant: signed } if signed == grant => Ok(()),
            DerivationBasis::UnderGrant { grant: signed } => Err(format!(
                "grant-mismatch: signed {signed}, the row names {grant}"
            )),
            other => Err(format!("basis-not-under-grant: {other:?}")),
        };
        let verified = verify(event, via, under)?;
        full_keyed_pass(stated("commit")?, &verified.result)?;
        Ok(UnderGrant {
            grant: grant.into(),
            signer: verified.signer,
            signer_binding: verified.signer_binding,
            carry: carry.into(),
        })
    };
    Some(read().map_err(|cause: String| super::bounded(&cause)))
}

/// Judge the derivation a verdict record folded from device `via` claims. See the module doc.
pub(crate) fn judge(event: &FlowEvent, via: &str) -> DerivationClaim {
    if !is_typed(event) {
        return DerivationClaim::None;
    }
    let measure = projects(event).any(is_measure);
    let computed = |basis: &DerivationBasis| match basis {
        DerivationBasis::Computed if measure => {
            Err("measure-not-reusable: a measurement is no gate, whatever its basis".into())
        }
        DerivationBasis::Computed => Ok(()),
        other => Err(format!("basis-not-computed: {other:?}")),
    };
    match verify(event, via, computed) {
        Ok(verified) => DerivationClaim::Verified(Box::new(verified)),
        Err(cause) => DerivationClaim::Refused(super::bounded(&cause)),
    }
}

/// Each typed slot's only value; a missing or repeated slot is named, never "the last one stands".
fn typed_slots(event: &FlowEvent) -> Result<[&str; 5], String> {
    let mut missing = Vec::new();
    let mut duplicated = Vec::new();
    let mut values = [""; 5];
    for (value, prefix) in values.iter_mut().zip(TYPED_SLOTS) {
        let mut found = slots(event).filter_map(|slot| slot.strip_prefix(prefix));
        match (found.next(), found.next()) {
            (Some(one), None) => *value = one,
            (None, _) => missing.push(prefix.trim_end_matches('=')),
            (Some(_), Some(_)) => duplicated.push(prefix.trim_end_matches('=')),
        }
    }
    let mut causes = Vec::new();
    if !missing.is_empty() {
        causes.push(format!("slot-missing: {}", missing.join(", ")));
    }
    if !duplicated.is_empty() {
        causes.push(format!("slot-duplicated: {}", duplicated.join(", ")));
    }
    if causes.is_empty() {
        Ok(values)
    } else {
        Err(causes.join("; "))
    }
}

/// The signer the record itself claims: its only `env:agentId`, a raw Ed25519 key in lowercase hex.
fn claimed_signer(event: &FlowEvent) -> Result<Multikey, String> {
    let mut found = slots(event).filter_map(|slot| slot.strip_prefix(AGENT_SLOT));
    let agent = match (found.next(), found.next()) {
        (None, _) => return Err("agent-id-missing".into()),
        (Some(_), Some(_)) => return Err("agent-id-duplicated".into()),
        (Some(one), None) => one,
    };
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let mut key = [0u8; 32];
    let parsed = agent.len() == 64
        && key.iter_mut().zip(agent.as_bytes().as_chunks::<2>().0).all(
            |(byte, [high, low])| match (nibble(*high), nibble(*low)) {
                (Some(high), Some(low)) => {
                    *byte = (high << 4) | low;
                    true
                }
                _ => false,
            },
        );
    if parsed {
        Ok(Multikey::ed25519(&key))
    } else {
        Err(format!(
            "agent-id-not-signer: agentId {agent} is not a lowercase hex Ed25519 key"
        ))
    }
}

/// The record's CID as its device wrote it: the fold appends exactly one `via:<device>` last.
fn original_cid(event: &FlowEvent, via: &str) -> Result<String, String> {
    let vias = eprfs_peer::slots(event)
        .filter(|slot| slot.starts_with(VIA_SLOT))
        .count();
    let folded = format!("{VIA_SLOT}{via}");
    if vias != 1 || event.classified_as.last() != Some(&folded) {
        return Err("via-not-fold-added: the record's one via slot is not its last".into());
    }
    let mut original = event.clone();
    original.classified_as.pop();
    FlowRecord::Event(original)
        .cid()
        .map(|cid| cid.to_string())
        .map_err(|error| format!("produce-cid: {error}"))
}

/// Everything the record proves by itself; `accept` judges the signed basis.
fn verify(
    event: &FlowEvent,
    via: &str,
    accept: impl Fn(&DerivationBasis) -> Result<(), String>,
) -> Result<VerifiedDerivation, String> {
    let [method, input, note_cid, note_b64, result_b64] = typed_slots(event)?;
    if event.action != ReaVerb::Produce {
        return Err(format!(
            "not-produce: a typed verdict is a Produce, not {:?}",
            event.action
        ));
    }
    let produce = original_cid(event, via)?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let note_bytes = b64
        .decode(note_b64)
        .map_err(|error| format!("note-not-base64: {error}"))?;
    let computed = elohim_epr::cid::compute_cid(&note_bytes).to_string();
    if computed != note_cid {
        return Err(format!(
            "note-cid-mismatch: the note bytes hash to {computed}, the record names {note_cid}"
        ));
    }
    // The epoch first: any other epoch is held whatever keys its frame carries. Only the current
    // epoch is then decoded strictly.
    let epoch = elohim_epr::cbor::decode(&note_bytes)
        .map_err(|error| error.to_string())
        .and_then(|ipld| FrameEpoch::deserialize(ipld).map_err(|error| error.to_string()))
        .map_err(|error| format!("note-undecodable: {error}"))?
        .epoch;
    if epoch != u64::from(DERIVATION_EPOCH) {
        return Err(format!(
            "held: note epoch {epoch} (this reader knows {DERIVATION_EPOCH})"
        ));
    }
    let note = elohim_epr::cbor::decode_strict(&note_bytes)
        .map_err(|error| error.to_string())
        .and_then(|ipld| SignedNote::deserialize(ipld).map_err(|error| error.to_string()))
        .map_err(|error| format!("note-undecodable: {error}"))?;
    if SignatureScheme::from_code(note.scheme).is_none() {
        return Err(format!("held: signature scheme {}", note.scheme));
    }
    let device = via
        .strip_prefix("did:key:")
        .ok_or(())
        .and_then(|text| Multikey::parse(text).map_err(|_| ()))
        .map_err(|()| format!("via-not-did-key: {via}"))?;
    let envelope = SignatureEnvelope {
        scheme: note.scheme,
        key: note.key.0,
        sig: note.sig.0,
    };
    let signer = envelope
        .multikey()
        .map_err(|error| format!("signer-key-invalid: {error}"))?;
    // The signer is established apart from the note: the channel-authenticated record's own
    // `env:agentId` names it (the brit signer is a credential of its own, not the device key).
    let claimed = claimed_signer(event)?;
    if signer != claimed {
        return Err(format!(
            "agent-id-not-signer: the record's agentId is {}, the note is signed by {}",
            hex(claimed.key_bytes()),
            hex(signer.as_bytes())
        ));
    }
    match envelope.check_for(&claimed, DERIVATION_DOMAIN, note.epoch, &note.body.0) {
        SignatureCheck::Verified => {}
        SignatureCheck::Invalid => return Err("signature-invalid".into()),
        SignatureCheck::Held { scheme } => return Err(format!("held: signature scheme {scheme}")),
    }
    let witness = Witness::Attestation {
        epr: EprRef::new(format!("brit-derivation:{note_cid}")),
    };
    let record = DerivationRecord::decode_known_epoch(&note.body.0, witness)
        .map_err(|error| format!("body-undecodable: {error}"))?
        .into_parts()
        .0;
    if !computed_by_names(&record.computed_by, &signer) {
        return Err(format!(
            "computed-by-not-signer: computedBy {} is not did:key:{signer}",
            record.computed_by
        ));
    }
    accept(&record.basis)?;
    let signed_method = record.key.method.to_string();
    if signed_method != method {
        return Err(format!(
            "method-mismatch: signed {signed_method}, the record names {method}"
        ));
    }
    let signed_input = record.key.input.cid().to_string();
    if signed_input != input {
        return Err(format!(
            "input-mismatch: signed {signed_input}, the record names {input}"
        ));
    }
    let result_bytes = b64
        .decode(result_b64)
        .map_err(|error| format!("result-not-base64: {error}"))?;
    if record.output.as_cid() != &event.resource {
        return Err(format!(
            "output-not-resource: signed {}, the event's resource is {}",
            record.output, event.resource
        ));
    }
    let tree = result_tree(&result_bytes)?;
    if tree != record.output {
        return Err(format!(
            "output-not-result: the result bytes make tree {tree}, signed {}",
            record.output
        ));
    }
    let result: serde_json::Value = serde_json::from_slice(&result_bytes)
        .map_err(|error| format!("result-not-json: {error}"))?;
    // Either name binds the row to its project's own checks, so neither can be dropped to escape.
    let carried = result["project"]
        .as_str()
        .into_iter()
        .chain(projects(event))
        .find_map(carried_project);
    if let Some(project) = carried {
        let name = project.name;
        project.check(&result)?;
        if carried_key(project, &result)? != record.key {
            return Err(format!(
                "signed {name} method or projected execution differs"
            ));
        }
        for field in [
            "project",
            "commit",
            "closure",
            "carry",
            "grant",
            "attestationId",
            "observedAt",
        ] {
            let slot = super::one_slot(event, &format!("env:{field}="))
                .ok_or_else(|| format!("absent or ambiguous {name} {field}"))?;
            if result[field].as_str() != Some(slot) {
                return Err(format!("signed {name} {field} differs from verdict"));
            }
        }
    }
    Ok(VerifiedDerivation {
        produce,
        corpus_verified: carried.map(|_| 1),
        output: record.output.to_string(),
        method: signed_method,
        input: signed_input,
        input_form: match record.key.input {
            KeyInput::Projected(_) => "projected",
            KeyInput::Raw(_) => "raw",
        }
        .to_string(),
        note: note_cid.to_string(),
        signer: hex(signer.as_bytes()),
        signer_binding: if signer == device {
            SIGNER_IS_DEVICE_KEY
        } else {
            SIGNER_IS_CHANNEL_CLAIM
        }
        .to_string(),
        basis: match record.basis {
            DerivationBasis::Computed => "computed",
            DerivationBasis::UnderGrant { .. } => "under-grant",
            _ => "unknown",
        }
        .to_string(),
        deterministic: record.deterministic,
        result,
    })
}

#[cfg(test)]
mod tests;
