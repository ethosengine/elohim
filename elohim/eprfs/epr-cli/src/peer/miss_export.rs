//! This device's own open misses as one signed, expiring record (station
//! push-gate-pays-once/Jenkins-miss-export), and its check by a reader outside the roster.
//!
//! **What a good check means.** This device said these gates are wanted until that time. It is not
//! a grant, a claim or an admission, and it says nothing about who stewards the device. The reader
//! names the device it expects. No gate reads this record or waits for it.
//!
//! The record is JSON: `{type, epoch, device, head: {issuedAtMs, expiresAtMs, count, rows}, misses,
//! sig}`. `sig` is the device key's Ed25519 signature, in lowercase hex, over the repository's
//! transcript v1 ([`signing_transcript`]) under [`DOMAIN`], of `head` as canonical DAG-CBOR.
//! `head.rows` is the CID of `misses` in the same encoding, and `head.count` their number. So with a
//! good signature a reader can say what happened to the rows; a whole-record signature could only
//! say that something did. `type`, `epoch` and `device` are bound by the domain, the epoch and the
//! key in the transcript.
//!
//! A change to `head`, a signature by another key under this device's name, and a signature made for
//! another purpose under this type all read `signature-invalid`: nothing in such a record can be
//! believed, so nothing more exact is claimed.

use std::io::Read as _;
use std::process::ExitCode;

use elohim_epr::signature::{
    signing_transcript, Multikey, SignatureCheck, SignatureEnvelope, SignatureScheme,
};
use eprfs_core::BlobCid;
use eprfs_peer::{HeadTable, PeerError};
use serde::{Deserialize, Serialize};

use super::{
    bounded, peer_dir, printable, require_recorded_flow_log, standing, unix_ms, Options,
    PeerCliError, PeerResult, Standing,
};
use crate::device_key::{hex_decode_lower, DeviceKey};
use crate::flow::misses::{landing_probe, offerable_misses, open_misses, Landing, OpenMiss};

const TYPE: &str = "open-misses";
const EPOCH: u16 = 1;
const DOMAIN: &[u8] = b"elohim:open-misses:v1:";
/// How long a record holds. A reader that wants a later answer asks again.
const LIFE_MS: u64 = 15 * 60 * 1000;
const MEANS: &str = "this device said these gates are wanted until expiresAtMs; \
                     it is not a grant, a claim or an admission";

/// One wanted gate. Nothing else about a miss leaves the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    event: String,
    project: String,
    commit: String,
    #[serde(rename = "ref")]
    git_ref: String,
    closure: String,
}

/// What is signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Head {
    issued_at_ms: u64,
    expires_at_ms: u64,
    count: usize,
    rows: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    epoch: u16,
    device: String,
    head: Head,
    misses: Vec<Row>,
    sig: String,
}

/// A record read for its type and version alone, whatever else a later version carries.
#[derive(Deserialize)]
struct Frame {
    #[serde(rename = "type")]
    kind: String,
    epoch: u64,
}

/// Why a record is refused. The word before the colon is the reason a program reads.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum Refusal {
    #[error("not-a-record: {0}")]
    NotARecord(String),
    #[error("other-purpose: this is a `{0}`, not `{TYPE}`")]
    OtherPurpose(String),
    #[error("unknown-version: epoch {0}; this epr knows {EPOCH}")]
    UnknownVersion(u64),
    #[error("other-device: the record is from {0}")]
    OtherDevice(String),
    #[error("signature-invalid: the expected device did not sign this head as `{TYPE}`")]
    SignatureInvalid,
    #[error("not-yet-valid: issued at {0} ms, after this reader's clock")]
    NotYetValid(u64),
    #[error("expired: at {0} ms")]
    Expired(u64),
    #[error("rows-added-or-removed: the device signed {signed} rows, the record holds {held}")]
    RowsAddedOrRemoved { signed: usize, held: usize },
    #[error("row-changed: the rows are not the ones the device signed")]
    RowChanged,
}

fn encoded<T: Serialize>(value: &T) -> PeerResult<(BlobCid, Vec<u8>)> {
    BlobCid::encode_manifest(value)
        .map_err(|error| PeerCliError::InvalidArguments(format!("not encodable: {error}")))
}

fn signature(key: &DeviceKey, domain: &[u8], head: &Head) -> PeerResult<String> {
    let transcript = signing_transcript(
        domain,
        EPOCH,
        SignatureScheme::Ed25519.code(),
        Multikey::ed25519(&key.public_key_bytes()).as_bytes(),
        &encoded(head)?.1,
    )
    .map_err(|error| PeerCliError::InvalidArguments(error.to_string()))?;
    Ok(eprfs_meta::hex_lower(&key.sign(&transcript)))
}

fn sign(key: &DeviceKey, misses: Vec<Row>, issued: u64, expires: u64) -> PeerResult<Record> {
    let head = Head {
        issued_at_ms: issued,
        expires_at_ms: expires,
        count: misses.len(),
        rows: encoded(&misses)?.0.to_string(),
    };
    Ok(Record {
        kind: TYPE.to_string(),
        epoch: EPOCH,
        device: key.did_key(),
        sig: signature(key, DOMAIN, &head)?,
        head,
        misses,
    })
}

/// The record in `bytes`, when the device whose key is `expected` (named `device`) signed it and it
/// holds at `now`.
fn verify(bytes: &[u8], device: &str, expected: &Multikey, now: u64) -> Result<Record, Refusal> {
    let unreadable = |error: serde_json::Error| Refusal::NotARecord(error.to_string());
    let frame: Frame = serde_json::from_slice(bytes).map_err(unreadable)?;
    if frame.kind != TYPE {
        return Err(Refusal::OtherPurpose(frame.kind));
    }
    if frame.epoch != u64::from(EPOCH) {
        return Err(Refusal::UnknownVersion(frame.epoch));
    }
    let record: Record = serde_json::from_slice(bytes).map_err(unreadable)?;
    if record.device != device {
        return Err(Refusal::OtherDevice(record.device));
    }
    let unencodable = |error: PeerCliError| Refusal::NotARecord(error.to_string());
    let envelope = SignatureEnvelope {
        scheme: SignatureScheme::Ed25519.code(),
        key: expected.as_bytes().to_vec(),
        sig: hex_decode_lower(&record.sig).ok_or(Refusal::SignatureInvalid)?,
    };
    let head = encoded(&record.head).map_err(unencodable)?.1;
    if envelope.check(DOMAIN, EPOCH, &head) != SignatureCheck::Verified {
        return Err(Refusal::SignatureInvalid);
    }
    if now < record.head.issued_at_ms {
        return Err(Refusal::NotYetValid(record.head.issued_at_ms));
    }
    if now >= record.head.expires_at_ms {
        return Err(Refusal::Expired(record.head.expires_at_ms));
    }
    if record.misses.len() != record.head.count {
        return Err(Refusal::RowsAddedOrRemoved {
            signed: record.head.count,
            held: record.misses.len(),
        });
    }
    if encoded(&record.misses).map_err(unencodable)?.0.to_string() != record.head.rows {
        return Err(Refusal::RowChanged);
    }
    Ok(record)
}

/// This device's own misses among `open` that are still offered at `now`, in epr's order, and when
/// the record of them ends: after [`LIFE_MS`], or sooner when the wait of one of them ends sooner,
/// because the device wants no gate past its wait.
fn own_rows(
    open: Vec<OpenMiss>,
    landed: &dyn Fn(&OpenMiss) -> Landing,
    now: u64,
) -> (Vec<Row>, u64) {
    let own = open
        .into_iter()
        .filter(|miss| miss.announcer.is_none())
        .collect();
    let (offered, _) = offerable_misses(own, landed, now / 1000);
    let expires = offered
        .iter()
        .filter_map(|miss| miss.wait_until)
        .map(|until| until.saturating_mul(1000))
        .fold(now.saturating_add(LIFE_MS), u64::min);
    let rows = offered
        .into_iter()
        .map(|miss| Row {
            event: miss.event,
            project: miss.project,
            commit: miss.commit,
            git_ref: miss.git_ref,
            closure: miss.closure,
        })
        .collect();
    (rows, expires)
}

/// `epr peer miss-export`. Every failure leaves stdout empty: only a store that was read is signed for.
pub(super) fn export(options: &Options) -> PeerResult<ExitCode> {
    let refused = |why: String| PeerCliError::InvalidArguments(format!("nothing signed: {why}"));
    let now = unix_ms();
    // The signature speaks for the device, so the store is the one its peer serves, never whatever
    // checkout the command ran in.
    let place = HeadTable::load(&peer_dir()?)?.store.ok_or_else(|| {
        refused("no epr peer serve has recorded this device's flow store".to_string())
    })?;
    let (device, admission) = match standing(&place.root, options.handle.as_deref())? {
        Standing::Device(boxed) => *boxed,
        Standing::NotADevice(why) => return Err(refused(why)),
        Standing::Revoked(did) => return Err(refused(format!("{did} is revoked"))),
    };
    let did = device.key.did_key();
    require_recorded_flow_log(&place.log)?;
    // Opening a store that is not there would create it, and it would read as empty.
    require_recorded_flow_log(&crate::flow::plane::flows_path(&place.root)?)?;
    let snapshot = crate::flow::station_crossing::RequestSnapshot::read(&place.root)
        .map_err(|error| PeerCliError::Peer(PeerError::FlowStore(error)))?;
    // A sibling's record can settle a miss of this device, so the whole store is folded first.
    let open = open_misses(
        &snapshot.records,
        &|writer| admission.admits_device(writer),
        Some(&did),
    );
    let (rows, expires) = own_rows(open, &landing_probe(&place.root), now);
    println!(
        "{}",
        serde_json::to_string(&sign(&device.key, rows, now, expires)?)?
    );
    Ok(ExitCode::SUCCESS)
}

/// `epr peer miss-verify --device DID FILE|-`: reads the record and a clock, and nothing else.
/// A good record is printed with what it means; a refused one exits 1 with its reason on stderr.
pub(super) fn check(args: &[String]) -> PeerResult<ExitCode> {
    let [flag, device, file] = args else {
        return Err(PeerCliError::InvalidArguments(
            "usage: epr peer miss-verify --device DID FILE|-".into(),
        ));
    };
    if flag != "--device" {
        return Err(PeerCliError::InvalidArguments(format!(
            "miss-verify takes --device DID first, got `{flag}`"
        )));
    }
    let expected = did_bridge::codec::did_key_to_core32(device)
        .map(|core| Multikey::ed25519(&core))
        .map_err(|error| PeerCliError::InvalidArguments(format!("--device {device}: {error}")))?;
    let mut bytes = Vec::new();
    if file == "-" {
        std::io::stdin().read_to_end(&mut bytes)?;
    } else {
        bytes = std::fs::read(file)?;
    }
    match verify(&bytes, device, &expected, unix_ms()) {
        Ok(record) => {
            println!(
                "{}",
                serde_json::json!({
                    "device": record.device,
                    "issuedAtMs": record.head.issued_at_ms,
                    "expiresAtMs": record.head.expires_at_ms,
                    "misses": record.misses,
                    "means": MEANS,
                })
            );
            Ok(ExitCode::SUCCESS)
        }
        Err(refusal) => {
            eprintln!(
                "epr peer miss-verify: refused: {}",
                bounded(&printable(&refusal.to_string()))
            );
            Ok(ExitCode::from(1))
        }
    }
}

#[cfg(test)]
mod tests;
