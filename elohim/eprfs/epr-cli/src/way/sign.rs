//! A signed way: `way@1` content in an EPR envelope, signed by this device and kept at `private`.
//!
//! The payload is the author's exact file, so what is signed is what a person reads. A signature
//! says which device spoke. It gives a way no standing: only a steward who did not write it could
//! do that, for the collective they tend, and a device is not a steward.
//!
//! Nothing downstream checks an envelope for us (storage ingest looks only at a signature's shape),
//! so [`verify`] re-derives the address, the signer, the couplings and the declaration itself.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr::signature::Multikey;
use elohim_epr::{Coupling, Epr, EprKind, Reach};
use elohim_epr_rea::way::WAY_SCHEMA_KEY;
use elohim_epr_rea::{atom_cid, WayDocument};
use eprfs_core::BlobCid;

use super::{document, Outcome};
use crate::device_key::DeviceKey;

/// Beside the flow ledger, untracked: signed ways are this device's own until someone shares one.
const SIGNED: &str = ".eprfs/status/ways";
const FILE_SUFFIX: &str = ".epr.json";
/// A way is a page of text. Anything far larger is not one.
pub const MAX_BYTES: usize = 256 * 1024;
/// A kept file writes each payload byte as a number, so it is several times longer.
const MAX_KEPT: usize = 8 * MAX_BYTES;

/// What a verified signature says, and nothing more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    pub cid: Cid,
    /// The signing device, `did:key:…`.
    pub device: String,
    pub at: DateTime<Utc>,
    pub way: WayDocument,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// No manifest EPR declares `way@1` yet, so the schema is named by the address of its own key.
fn schema_ref() -> Outcome<Cid> {
    atom_cid(&WAY_SCHEMA_KEY).map_err(text)
}

/// The signer slot, derived from the public key so that a verifier can derive it again.
fn signer_cid(device: &str) -> Cid {
    *BlobCid::compute_raw(device.as_bytes()).as_cid()
}

/// What the way asks, and the kinds of record it draws on. The third leg, governance, is the
/// collective the way was written in; a verifier elsewhere cannot re-derive that one.
fn legs(way: &WayDocument) -> Outcome<(Cid, Cid)> {
    let declared = way.declaration();
    let sources: std::collections::BTreeSet<&String> = declared
        .questions
        .iter()
        .flat_map(|q| q.from.iter().flatten())
        .collect();
    Ok((
        declared.identity_cid().map_err(text)?,
        atom_cid(&sources).map_err(text)?,
    ))
}

pub fn sign(
    way: &WayDocument,
    collective: Cid,
    key: &DeviceKey,
    at: DateTime<Utc>,
) -> Outcome<Epr> {
    let (knowledge, value) = legs(way)?;
    let draft = Epr::builder()
        .kind(EprKind::Content)
        .schema_ref(schema_ref()?)
        .schema_key(WAY_SCHEMA_KEY)
        .reach(Reach::Private)
        .coupling(Coupling {
            knowledge: Some(knowledge),
            value: Some(value),
            governance: Some(collective),
        })
        .issued_at(at)
        .payload(way.text().as_bytes().to_vec());
    key.sign_epr(draft, signer_cid(&key.did_key()))
        .map_err(text)
}

pub fn verify(epr: &Epr) -> Outcome<Signed> {
    let envelope = &epr.envelope;
    if epr.payload.len() > MAX_BYTES {
        return Err("it is too large to be a way".into());
    }
    if envelope.kind != EprKind::Content
        || envelope.schema_key != WAY_SCHEMA_KEY
        || envelope.schema_ref != schema_ref()?
    {
        return Err("it is not a way@1".into());
    }
    let key = Multikey::from_bytes(envelope.proof.envelope.key.clone())
        .ok()
        .and_then(|key| key.ed25519_key())
        .ok_or("its signing key is not one this reader knows")?;
    epr.verify_with_key(&key).map_err(text)?;
    let device = did_bridge::codec::core32_to_did_key(&key);
    if envelope.proof.signer != signer_cid(&device) {
        return Err("it names a signer other than the key that signed it".into());
    }
    let body = std::str::from_utf8(&epr.payload).map_err(text)?;
    let way = document("the signed way", body)?;
    let (knowledge, value) = legs(&way)?;
    let coupling = &envelope.coupling;
    if coupling.knowledge != Some(knowledge)
        || coupling.value != Some(value)
        || coupling.governance.is_none()
    {
        return Err("its couplings are not those of the way it carries".into());
    }
    Ok(Signed {
        cid: envelope.cid,
        device,
        at: envelope.issued_at,
        way,
    })
}

/// Keep a signed way beside this device's own records. An address names one content, so a file
/// already there is the same one.
pub fn keep(home: &Path, epr: &Epr) -> Outcome<PathBuf> {
    let dir = home.join(SIGNED);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("{}{FILE_SUFFIX}", epr.envelope.cid));
    if path.exists() {
        return Ok(path);
    }
    let bytes = serde_json::to_vec(epr).map_err(text)?;
    // Written whole and then named, so a reader never meets half of one.
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(text)?;
    file.write_all(&bytes).map_err(text)?;
    file.persist(&path).map_err(text)?;
    Ok(path)
}

/// A file's bytes, refused before they are held when there are more than `most`.
pub fn bounded(path: &Path, most: usize) -> Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    if !std::fs::metadata(path).map_err(text)?.is_file() {
        return Err("it is not a file".into());
    }
    std::fs::File::open(path)
        .and_then(|file| file.take(most as u64 + 1).read_to_end(&mut bytes))
        .map_err(text)?;
    if bytes.len() > most {
        return Err("it is too large to be a way".into());
    }
    Ok(bytes)
}

pub fn read(path: &Path) -> Outcome<Signed> {
    let name = path.display();
    let bytes = bounded(path, MAX_KEPT).map_err(|e| format!("{name}: {e}"))?;
    let epr: Epr = serde_json::from_slice(&bytes).map_err(|e| format!("{name}: {e}"))?;
    verify(&epr).map_err(|e| format!("{name}: {e}"))
}

/// The signatures this device keeps over exactly this file, and any kept file that does not verify.
pub fn kept_for(home: &Path, way: &WayDocument) -> (Vec<Signed>, Vec<String>) {
    let (mut signed, mut refused) = (Vec::new(), Vec::new());
    let entries = std::fs::read_dir(home.join(SIGNED)).into_iter().flatten();
    for path in entries.filter_map(|e| Some(e.ok()?.path())) {
        if !path.to_string_lossy().ends_with(FILE_SUFFIX) {
            continue;
        }
        match read(&path) {
            Ok(one) if one.way.text() == way.text() => signed.push(one),
            Ok(_) => {}
            Err(why) => refused.push(why),
        }
    }
    signed.sort_by_key(|s| (s.at, s.cid.to_string()));
    (signed, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAY: &str = "---\nwayVersion: 1\nid: supper\nspeaksFrom: [\"our street\"]\nquestions:\n  - { id: for, ask: \"What is it for?\", from: [purpose] }\n---\nWhy we ask.\n";

    fn signed() -> Epr {
        let dir = tempfile::tempdir().unwrap();
        let key = DeviceKey::load_or_generate(&dir.path().join("seed")).unwrap();
        let way = document("supper", WAY).unwrap();
        let at = "2026-01-02T03:04:05Z".parse().unwrap();
        sign(&way, signer_cid("a collective"), &key, at).unwrap()
    }

    #[test]
    fn a_signed_way_verifies_after_being_kept_and_read_back() {
        let home = tempfile::tempdir().unwrap();
        let epr = signed();
        let path = keep(home.path(), &epr).unwrap();
        assert_eq!(keep(home.path(), &epr).unwrap(), path);
        let back = read(&path).unwrap();
        assert_eq!(back.cid, epr.envelope.cid);
        assert_eq!(back.way.text(), WAY);
        let (kept, refused) = kept_for(home.path(), &back.way);
        assert_eq!(kept, vec![back]);
        assert!(refused.is_empty());
    }

    #[test]
    fn changed_words_are_refused() {
        let mut epr = signed();
        epr.payload = WAY.replace("our street", "every street").into_bytes();
        assert!(verify(&epr).is_err());
    }

    #[test]
    fn a_signer_the_key_does_not_derive_is_refused() {
        let mut epr = signed();
        epr.envelope.proof.signer = signer_cid("did:key:somebody-else");
        assert!(verify(&epr).unwrap_err().contains("signer"));
    }

    #[test]
    fn another_kind_of_content_is_not_a_way() {
        let mut epr = signed();
        epr.envelope.schema_key = "offer@1".into();
        assert_eq!(verify(&epr).unwrap_err(), "it is not a way@1");
    }

    #[test]
    fn a_kept_file_that_does_not_verify_is_named_not_skipped() {
        let home = tempfile::tempdir().unwrap();
        let mut epr = signed();
        epr.payload.push(b'\n');
        keep(home.path(), &epr).unwrap();
        let (kept, refused) = kept_for(home.path(), &document("supper", WAY).unwrap());
        assert!(kept.is_empty());
        assert_eq!(refused.len(), 1);
    }
}
