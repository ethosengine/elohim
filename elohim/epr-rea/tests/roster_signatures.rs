//! The tracked participant roster, verified unedited through this crate's read path, frozen on
//! ed25519-dalek 2.2.0 before the RUSTSEC-2026-0620 upgrade.
//!
//! `tests/fixtures/roster-2026-11-30.jsonl` holds the six real rows (one genesis, two bindings,
//! three peer endpoints, signed by three devices), copied byte for byte from the tracked
//! `.eprfs/status/participants/matthew.jsonl` on 2026-11-30. [`Roster::from_jsonl`] re-derives
//! every CID, and the signatures are checked with the same verifier epr-cli uses
//! (`device_key::verify`: did:key → Ed25519 key → `proof::verify`). The upgrade must leave every
//! answer here unchanged; a tampered copy of each row must keep failing.

use std::collections::BTreeSet;

use elohim_epr::proof;
use elohim_epr::signature::Multikey;
use elohim_epr_rea::participants::{verify_binding, verify_peer_endpoint, ParticipantRow, Roster};

const CHAIN_ROOT: &str = "did:key:z6MkpZRhMwWJpv7HeZyArTUkbnG6DUyukQp18MxUs2fHVMZB";
const DEVICE_M5DE: &str = "did:key:z6Mkm5deEA87WrC3PDDGjkZwnWhUGhwHS43UinXhy5N6bowj";
const DEVICE_GHJU: &str = "did:key:z6MkgHjuD5WZ3JFJFv51NZwN61LYaDowFfm3REjiqSuYxMbu";

/// The row CIDs as the file records them, in file order.
const ROW_CIDS: [&str; 6] = [
    "bafyreicuptv7hehghry52ggculvuv4ciqc7jkygvtj3x3xogl7j6w7xno4",
    "bafyreiel3m5c3zu6ixhnxprjr5zxxonjnpulvjofej5s6ek5dbxahxa4cu",
    "bafyreiapl4vtwp5tzecvzdhuqzsn2f2f5w2a42ieokbqof6drnknp2lbpm",
    "bafyreihqrie5kanyix7ltr4kmggbegycd5ee2pwe5mse5n6uyh52ku7ahq",
    "bafyreic44pxruybvlxltup5tqkksesmkux432uiffs7qk6rcmwmqsnvie4",
    "bafyreig2ygoxjvpncacay7vaferef6zddu25h2avarp34gdv5al6bqndhy",
];

/// The six rows, copied byte for byte from the tracked `.eprfs/status/participants/matthew.jsonl` on
/// 2026-11-30 (dev f82fcb35c) into this crate's fixtures: real records, frozen. The live roster is
/// appended at every enrolment, endpoint or binding, and a test that read it would re-key every gate
/// whose read set reaches this crate (elohim-storage, steward-node among them) on each append.
fn roster_text() -> String {
    include_str!("fixtures/roster-2026-11-30.jsonl").to_string()
}

/// epr-cli's device-key verifier, rebuilt on this crate's dependency: the did:key's Ed25519 key,
/// then `proof::verify`.
fn verifier(did: &str, message: &[u8], signature: &[u8]) -> bool {
    let Some(key) = did
        .strip_prefix("did:key:")
        .and_then(|text| Multikey::parse(text).ok())
        .and_then(|key| key.ed25519_key())
    else {
        return false;
    };
    proof::verify(&key, message, signature)
}

/// Flip the low bit of the first hex digit of a signature string.
fn tamper(hex: &mut String) {
    let first = hex.remove(0);
    let flipped = u8::from_str_radix(&first.to_string(), 16).unwrap() ^ 0x1;
    hex.insert(0, char::from_digit(u32::from(flipped), 16).unwrap());
}

#[test]
fn tracked_roster_verifies_unedited() {
    let roster = Roster::from_jsonl("matthew", &roster_text()).unwrap();
    let cids: Vec<String> = roster.rows().iter().map(|(c, _)| c.to_string()).collect();
    assert_eq!(cids, ROW_CIDS);

    let v = &verifier;
    assert_eq!(roster.chain_root(v).as_deref(), Some(CHAIN_ROOT));
    assert_eq!(
        roster.members(v),
        BTreeSet::from([
            CHAIN_ROOT.to_string(),
            DEVICE_M5DE.to_string(),
            DEVICE_GHJU.to_string()
        ])
    );

    let mut kinds = Vec::new();
    for (_, row) in roster.rows() {
        match row {
            ParticipantRow::Genesis { .. } => kinds.push("genesis"),
            ParticipantRow::Binding { .. } => {
                verify_binding(row, v).unwrap();
                kinds.push("binding");
            }
            ParticipantRow::PeerEndpoint { .. } => {
                verify_peer_endpoint(row, v).unwrap();
                kinds.push("peerEndpoint");
            }
            ParticipantRow::Contest { .. } => kinds.push("contest"),
            ParticipantRow::SignerBinding { .. } => kinds.push("signerBinding"),
        }
    }
    assert_eq!(
        kinds,
        [
            "genesis",
            "binding",
            "peerEndpoint",
            "peerEndpoint",
            "binding",
            "peerEndpoint"
        ]
    );
}

#[test]
fn each_tracked_row_with_a_changed_signature_byte_fails() {
    let roster = Roster::from_jsonl("matthew", &roster_text()).unwrap();
    let v = &verifier;
    for (cid, row) in roster.rows() {
        match row.clone() {
            ParticipantRow::Genesis {
                handle,
                chain_root,
                record_cid,
                signer,
                mut signature,
            } => {
                tamper(&mut signature);
                let mut tampered = Roster::new("matthew").unwrap();
                tampered
                    .append(ParticipantRow::Genesis {
                        handle,
                        chain_root,
                        record_cid,
                        signer,
                        signature,
                    })
                    .unwrap();
                assert_eq!(tampered.chain_root(v), None, "{cid}: tampered genesis");
            }
            ParticipantRow::Binding {
                handle,
                chain_root,
                controller,
                authorized_by,
                sig_a,
                sig_b,
                nonce,
            } => {
                for half in [0, 1] {
                    let (mut a, mut b) = (sig_a.clone(), sig_b.clone());
                    tamper(if half == 0 { &mut a } else { &mut b });
                    let tampered = ParticipantRow::Binding {
                        handle: handle.clone(),
                        chain_root: chain_root.clone(),
                        controller: controller.clone(),
                        authorized_by: authorized_by.clone(),
                        sig_a: a,
                        sig_b: b,
                        nonce: nonce.clone(),
                    };
                    assert!(
                        verify_binding(&tampered, v).is_err(),
                        "{cid}: tampered binding half {half}"
                    );
                }
            }
            mut endpoint @ ParticipantRow::PeerEndpoint { .. } => {
                if let ParticipantRow::PeerEndpoint { signature, .. } = &mut endpoint {
                    tamper(signature);
                }
                assert!(
                    verify_peer_endpoint(&endpoint, v).is_err(),
                    "{cid}: tampered peer endpoint"
                );
            }
            ParticipantRow::Contest { .. } => panic!("{cid}: no contest row is tracked"),
            ParticipantRow::SignerBinding { .. } => panic!("{cid}: no signer row is tracked"),
        }
    }
}
