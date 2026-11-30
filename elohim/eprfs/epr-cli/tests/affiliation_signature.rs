//! The one signed line of `.eprfs/status/affiliations.jsonl`, copied byte for byte on 2026-11-30 into
//! `tests/fixtures/affiliation-signed-2026-11-30.jsonl` and verified unedited through the read path
//! ([`memory::parse_affiliation_line`]), frozen on ed25519-dalek 2.2.0 before the RUSTSEC-2026-0620
//! upgrade. A copy with one signature byte changed, and a copy whose signed CID is changed, must keep
//! failing.

use elohim_epr_cli::flow::memory::{self, LineSignature};

const CID: &str = "bafyreifmfnyxrl6demeg64rlgk2sun7gdjgbzb4efa37646mwg5k4pnlu4";
const SIGNER: &str = "did:key:z6Mkm5deEA87WrC3PDDGjkZwnWhUGhwHS43UinXhy5N6bowj";
const SIGNATURE: &str = "8e7259bdb0dec38de7f14b673182d61560741381cda165e6129581a73b1e7b3d75aef95e96fe1742280f4ca5e34badb62752fefd88524e35d863a952487b6f06";

/// The tracked file's only line that carries a signature object.
fn signed_line() -> String {
    // The tracked `.eprfs/status/affiliations.jsonl`'s only signed line, copied byte for byte on
    // 2026-11-30 (dev f82fcb35c): a real record, frozen. The live file is appended by every
    // affiliation, and reading it would re-key this crate's gates on each append.
    let text = include_str!("fixtures/affiliation-signed-2026-11-30.jsonl");
    let signed: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("\"signer\""))
        .collect();
    assert_eq!(signed.len(), 1, "exactly one frozen line is signed");
    signed[0].to_string()
}

#[test]
fn tracked_signed_affiliation_verifies_unedited() {
    let parsed = memory::parse_affiliation_line(&signed_line()).unwrap();
    assert_eq!(parsed.cid, CID);
    match parsed.signature {
        LineSignature::Signed { signer, signature } => {
            assert_eq!(signer, SIGNER);
            assert_eq!(signature, SIGNATURE);
        }
        LineSignature::Unsigned => panic!("the tracked line is signed"),
    }
}

#[test]
fn tracked_signed_affiliation_with_a_changed_signature_byte_fails() {
    let line = signed_line();
    // The first signature byte 0x8e becomes 0x8f.
    let tampered = line.replace(SIGNATURE, &format!("8f{}", &SIGNATURE[2..]));
    assert_ne!(tampered, line);
    let refusal = memory::parse_affiliation_line(&tampered).unwrap_err();
    assert!(refusal.contains("does not verify"), "{refusal}");
}

#[test]
fn tracked_signed_affiliation_with_a_changed_cid_fails() {
    let line = signed_line();
    // One character of the stated record CID changed: the CID no longer re-derives.
    let tampered = line.replace(CID, &CID.replace("lu4", "lu5"));
    assert_ne!(tampered, line);
    let refusal = memory::parse_affiliation_line(&tampered).unwrap_err();
    assert!(refusal.contains("does not re-derive"), "{refusal}");
}
