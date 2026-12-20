//! Derivation records carried in brit derivation notes (station C3, D1/D7).
//!
//! brit signs a `DerivationRecord` body over its exact bytes and stores it at
//! `refs/notes/brit/devices/<did>/derivation`, tree `<key CID>/<note CID>`; it never decodes the
//! body. This reader admits a record only when brit verified the signature, eprfs-core decodes
//! the body under D7 (a top-level field outside `ext` is refused), the record's key is the key
//! looked up (so a substituted method or input never verifies), and the signer is the record's
//! `computedBy` (K == computedBy). The device in the ref name is a locator, never trusted.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use eprfs_core::{BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprRef, Witness};
use serde::Deserialize;

use crate::brit_index::{resolve_build_ref, signer, Signer};

/// Only the existing repository signer may attest a local computation. The
/// ref's DID locates the note, while the signature identifies the producer.
pub fn record_local(
    did: &str,
    agent: &str,
    key: &DerivationKey,
    output: &BlobCid,
) -> Result<DerivationRecord, String> {
    let bin = resolve_build_ref().ok_or("brit-build-ref unavailable")?;
    let repo = std::env::current_dir().map_err(|e| e.to_string())?;
    if !matches!(signer(&bin, &repo)?, Signer::Known(Some(id)) if id == agent) {
        return Err("task device differs from the repository signer".into());
    }
    put_verified(&bin, &repo, did, agent, key, output)
}

fn put_verified(
    bin: &Path,
    repo: &Path,
    did: &str,
    agent: &str,
    key: &DerivationKey,
    output: &BlobCid,
) -> Result<DerivationRecord, String> {
    let record = DerivationRecord {
        key: key.clone(),
        output: output.clone(),
        computed_by: agent.to_owned(),
        basis: DerivationBasis::Computed,
        deterministic: true,
        witness: Witness::Signature { sig: String::new() },
    };
    let body = record.canonical_body().map_err(|e| e.to_string())?;
    let mut child = Command::new(bin)
        .arg("--repo")
        .arg(repo)
        .args([
            "derivation",
            "put",
            "--json",
            "--device",
            did,
            "--key",
            &key_cid(key)?,
            "--body-file",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let written = child
        .stdin
        .take()
        .ok_or("missing brit stdin")?
        .write_all(&body);
    let reply = child.wait_with_output().map_err(|e| e.to_string())?;
    if !reply.status.success() {
        return Err(String::from_utf8_lossy(&reply.stderr).trim().to_string());
    }
    written.map_err(|e| e.to_string())?;
    #[derive(Deserialize)]
    struct Put {
        cid: String,
    }
    let put: Put = serde_json::from_slice(&reply.stdout).map_err(|e| e.to_string())?;
    let verified = read(bin, repo, did, key, &put.cid)?;
    if verified.canonical_body().map_err(|e| e.to_string())? != body {
        return Err("verified derivation differs from the local computation".into());
    }
    Ok(verified)
}

/// The CID a derivation key is filed under: the byte-profile CID of its JSON encoding (a struct of
/// fixed field order holding CIDs, so the bytes are a function of the key).
pub fn key_cid(key: &DerivationKey) -> Result<String, String> {
    let bytes = serde_json::to_vec(key).map_err(|error| format!("derivation key: {error}"))?;
    Ok(BlobCid::compute(&bytes).to_string())
}

/// Whether `computed_by` names the key brit verified the signature with. brit prints the signer
/// as canonical multikey hex (`ed01` + Ed25519 public key); a record names its agent either that
/// way or by the bare public key hex brit build notes use.
fn signed_by(computed_by: &str, signer_key_hex: &str) -> bool {
    let signer = signer_key_hex.to_ascii_lowercase();
    let agent = computed_by.to_ascii_lowercase();
    agent == signer || signer.strip_prefix("ed01").is_some_and(|raw| raw == agent)
}

/// Admit one note brit verified: decode its body under D7, then bind it to the key looked up and
/// to its signer. `body` and `signer_key_hex` must both come from brit's verified answer ([`read`]);
/// this function checks no signature itself. The witness points at the note that carries it.
fn admit(
    body: &[u8],
    signer_key_hex: &str,
    note_cid: &str,
    expected: &DerivationKey,
) -> Result<DerivationRecord, String> {
    let witness = Witness::Attestation {
        epr: EprRef::new(format!("brit-derivation:{note_cid}")),
    };
    let record = DerivationRecord::decode_known_epoch(body, witness)
        .map_err(|error| format!("derivation note {note_cid}: {error}"))?
        .into_parts()
        .0;
    if &record.key != expected {
        return Err(format!(
            "derivation note {note_cid} is keyed for another method or input"
        ));
    }
    if !signed_by(&record.computed_by, signer_key_hex) {
        return Err(format!(
            "derivation note {note_cid} is signed by {signer_key_hex}, not its computedBy {}",
            record.computed_by
        ));
    }
    Ok(record)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    cid: String,
    signer_key: String,
    body_hex: String,
}

/// `brit-build-ref derivation show` for one note, then [`admit`]. brit refuses (non-zero exit) a
/// note whose signature, canonical form or CID does not hold, and one in an epoch it holds. The
/// body comes back in the same answer as the signer brit verified it with, never through a file.
pub fn read(
    bin: &Path,
    repo: &Path,
    device: &str,
    expected: &DerivationKey,
    note_cid: &str,
) -> Result<DerivationRecord, String> {
    let key = key_cid(expected)?;
    let output = std::process::Command::new(bin)
        .arg("--repo")
        .arg(repo)
        .args([
            "derivation",
            "show",
            "--device",
            device,
            "--key",
            &key,
            note_cid,
        ])
        .output()
        .map_err(|error| format!("{}: {error}", bin.display()))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let shown: Shown = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("derivation show output: {error}"))?;
    if shown.cid != note_cid {
        return Err(format!("brit showed {} for {note_cid}", shown.cid));
    }
    // An Ed25519 multikey: `ed01` and a 32-byte key.
    if shown.signer_key.len() != 68
        || !shown.signer_key.starts_with("ed01")
        || !shown.signer_key.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!("brit named no Ed25519 signer for {note_cid}"));
    }
    let body = hex::decode(&shown.body_hex).map_err(|error| format!("derivation body: {error}"))?;
    admit(&body, &shown.signer_key, note_cid, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eprfs_core::KeyInput;

    const AGENT: &str = "6d65aa";
    const MULTIKEY: &str = "ed016d65aa";

    fn key(method: &[u8], input: &[u8]) -> DerivationKey {
        DerivationKey {
            method: BlobCid::compute(method),
            input: KeyInput::Raw(BlobCid::compute_raw(input)),
        }
    }

    fn body(key: &DerivationKey, computed_by: &str) -> Vec<u8> {
        DerivationRecord {
            key: key.clone(),
            output: BlobCid::compute_raw(b"out"),
            computed_by: computed_by.into(),
            basis: DerivationBasis::Computed,
            deterministic: true,
            witness: Witness::Signature { sig: String::new() },
        }
        .canonical_body()
        .unwrap()
        .to_vec()
    }

    #[test]
    fn a_record_signed_by_its_computed_by_is_admitted_with_a_pointer_witness() {
        let k = key(b"m", b"i");
        let record = admit(&body(&k, AGENT), MULTIKEY, "bafyreinote", &k).unwrap();
        assert_eq!(record.computed_by, AGENT);
        assert_eq!(
            record.witness,
            Witness::Attestation {
                epr: EprRef::new("brit-derivation:bafyreinote")
            }
        );
        // The full multikey spelling of computedBy is the same signer.
        assert!(admit(&body(&k, MULTIKEY), MULTIKEY, "n", &k).is_ok());
    }

    #[test]
    fn a_valid_signature_by_another_key_than_computed_by_is_refused() {
        let k = key(b"m", b"i");
        let err = admit(&body(&k, AGENT), "ed01ffff", "n", &k).unwrap_err();
        assert!(err.contains("not its computedBy"), "{err}");
    }

    #[test]
    fn a_substituted_method_or_input_never_verifies() {
        let k = key(b"m", b"i");
        assert!(admit(&body(&key(b"other", b"i"), AGENT), MULTIKEY, "n", &k).is_err());
        assert!(admit(&body(&key(b"m", b"other"), AGENT), MULTIKEY, "n", &k).is_err());
    }

    /// The canonical body with one more top-level entry `name: 1`: a five-entry CBOR map (`0xa5`)
    /// becomes six, and the entry is appended (the decoder does not depend on key order).
    fn extended(k: &DerivationKey, name: &str) -> Vec<u8> {
        let mut bytes = body(k, AGENT);
        assert_eq!(bytes[0], 0xa5, "the canonical body is a five-entry map");
        bytes[0] = 0xa6;
        bytes.push(0x60 | u8::try_from(name.len()).unwrap());
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0x01);
        bytes
    }

    #[test]
    fn a_top_level_field_outside_ext_is_refused_and_ext_is_carried() {
        let k = key(b"m", b"i");
        assert!(admit(&extended(&k, "ext"), MULTIKEY, "n", &k).is_ok());
        assert!(admit(&extended(&k, "narrows"), MULTIKEY, "n", &k).is_err());
    }

    #[test]
    fn the_key_cid_is_stable_and_path_safe() {
        let a = key_cid(&key(b"m", b"i")).unwrap();
        assert_eq!(a, key_cid(&key(b"m", b"i")).unwrap());
        assert_ne!(a, key_cid(&key(b"m", b"j")).unwrap());
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric()));
    }

    /// End to end against a brit-build-ref with `derivation`. It needs that binary, so it is
    /// ignored by default and says so in every test summary, never passing without running: run it
    /// with `BRIT_BUILD_REF_DERIVATION_BIN=<brit-build-ref> cargo test -p elohim-ark -- --ignored
    /// a_note_put_by_brit_reads_back_through_brit`.
    #[test]
    #[ignore = "needs BRIT_BUILD_REF_DERIVATION_BIN (a brit-build-ref with `derivation`)"]
    fn a_note_put_by_brit_reads_back_through_brit() {
        let bin = std::env::var_os("BRIT_BUILD_REF_DERIVATION_BIN")
            .expect("BRIT_BUILD_REF_DERIVATION_BIN names a brit-build-ref with `derivation`");
        let bin = std::path::PathBuf::from(bin);
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        // A fresh repository has no signer yet; the first put creates it and names it.
        let k = key(b"m", b"i");
        let device = "did:key:z6MkArkTest";
        let put = |b: &[u8]| {
            let path = repo.path().join("body.bin");
            std::fs::write(&path, b).unwrap();
            let out = std::process::Command::new(&bin)
                .arg("--repo")
                .arg(repo.path())
                .args([
                    "derivation",
                    "put",
                    "--json",
                    "--device",
                    device,
                    "--key",
                    &key_cid(&k).unwrap(),
                    "--body-file",
                ])
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
        };
        let probe = put(&body(&k, "unknown"));
        let multikey = probe["signerKey"].as_str().unwrap().to_string();
        let agent = multikey.strip_prefix("ed01").unwrap().to_string();
        // Signed by someone other than computedBy: brit verifies, ark refuses.
        assert!(read(
            &bin,
            repo.path(),
            device,
            &k,
            probe["cid"].as_str().unwrap()
        )
        .is_err());
        let good = put(&body(&k, &agent));
        let record = read(&bin, repo.path(), device, &k, good["cid"].as_str().unwrap()).unwrap();
        assert_eq!(record.computed_by, agent);
        let output = BlobCid::compute_raw(b"native result");
        let stored = put_verified(&bin, repo.path(), device, &agent, &k, &output).unwrap();
        assert_eq!(stored.output, output);
        assert_eq!(stored.basis, DerivationBasis::Computed);
    }
}
