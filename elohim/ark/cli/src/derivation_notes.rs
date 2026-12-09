//! Derivation records carried in brit derivation notes (station C3, D1/D7).
//!
//! brit signs a `DerivationRecord` body over its exact bytes and stores it at
//! `refs/notes/brit/devices/<did>/derivation`, tree `<key CID>/<note CID>`; it never decodes the
//! body. This reader admits a record only when brit verified the signature, eprfs-core decodes
//! the body under D7 (a top-level field outside `ext` is refused), the record's key is the key
//! looked up (so a substituted method or input never verifies), and the signer is the record's
//! `computedBy` (K == computedBy). The device in the ref name is a locator, never trusted.

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "station C3 lands the reader and its vectors; admission into gate reuse is the next station's, and this expectation fails once it is wired"
    )
)]

use std::path::Path;

use eprfs_core::{BlobCid, DerivationKey, DerivationRecord, EprRef, Witness};
use serde::Deserialize;

/// The CID a derivation key is filed under: the byte-profile CID of its dag-cbor encoding.
pub fn key_cid(key: &DerivationKey) -> Result<String, String> {
    let bytes =
        serde_ipld_dagcbor::to_vec(key).map_err(|error| format!("derivation key: {error}"))?;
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

/// Admit one verified note: decode its body under D7, then bind it to the key looked up and to
/// its signer. The witness is a pointer to the note that carries the signature.
pub fn admit(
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
}

/// `brit-build-ref derivation show` for one note, then [`admit`]. brit refuses (non-zero exit) a
/// note whose signature, canonical form or CID does not hold, and one in an epoch it holds.
pub fn read(
    bin: &Path,
    repo: &Path,
    device: &str,
    expected: &DerivationKey,
    note_cid: &str,
) -> Result<DerivationRecord, String> {
    let key = key_cid(expected)?;
    let dir = tempfile_dir()?;
    let body_path = dir.join("body.bin");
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
            "--body-out",
        ])
        .arg(&body_path)
        .output()
        .map_err(|error| format!("{}: {error}", bin.display()))?;
    let result = (|| {
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        let shown: Shown = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("derivation show output: {error}"))?;
        if shown.cid != note_cid {
            return Err(format!("brit showed {} for {note_cid}", shown.cid));
        }
        let body = std::fs::read(&body_path).map_err(|error| error.to_string())?;
        admit(&body, &shown.signer_key, note_cid, expected)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn tempfile_dir() -> Result<std::path::PathBuf, String> {
    let dir = std::env::temp_dir().join(format!(
        "ark-derivation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eprfs_core::{DerivationBasis, KeyInput};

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

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Extended<'a, X: serde::Serialize> {
        key: &'a DerivationKey,
        output: BlobCid,
        computed_by: &'a str,
        basis: DerivationBasis,
        deterministic: bool,
        #[serde(flatten)]
        extra: X,
    }

    fn extended<X: serde::Serialize>(k: &DerivationKey, extra: X) -> Vec<u8> {
        serde_ipld_dagcbor::to_vec(&Extended {
            key: k,
            output: BlobCid::compute_raw(b"out"),
            computed_by: AGENT,
            basis: DerivationBasis::Computed,
            deterministic: true,
            extra,
        })
        .unwrap()
    }

    #[test]
    fn a_top_level_field_outside_ext_is_refused_and_ext_is_carried() {
        let k = key(b"m", b"i");
        let ext = std::collections::BTreeMap::from([("ext", 1u8)]);
        assert!(admit(&extended(&k, ext), MULTIKEY, "n", &k).is_ok());
        let narrows = std::collections::BTreeMap::from([("narrows", 1u8)]);
        assert!(admit(&extended(&k, narrows), MULTIKEY, "n", &k).is_err());
    }

    #[test]
    fn the_key_cid_is_stable_and_path_safe() {
        let a = key_cid(&key(b"m", b"i")).unwrap();
        assert_eq!(a, key_cid(&key(b"m", b"i")).unwrap());
        assert_ne!(a, key_cid(&key(b"m", b"j")).unwrap());
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric()));
    }

    /// End to end against a brit-build-ref with `derivation`; set `BRIT_BUILD_REF_DERIVATION_BIN`.
    #[test]
    fn a_note_put_by_brit_reads_back_through_brit() {
        let Some(bin) = std::env::var_os("BRIT_BUILD_REF_DERIVATION_BIN") else {
            eprintln!("skipped: BRIT_BUILD_REF_DERIVATION_BIN unset");
            return;
        };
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
    }
}
