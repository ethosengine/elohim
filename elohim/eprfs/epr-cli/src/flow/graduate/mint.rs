//! What a decision and its signatures become for the network: the input of the coordinator's
//! `graduate_derivation`, and the subtype metadata of the entry it writes (the contract's §6).
//!
//! The command writes nothing: no graduation counts on any network yet.

use std::collections::BTreeMap;

use base64::Engine;
use serde::Serialize;

use super::refusal::{Code, Refusal};
use super::witness::Statement;

/// The decision as its witnesses signed it, with their signatures beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Graduation {
    /// Base64 of the signed bytes. Nobody encodes a decision again.
    pub decision: String,
    /// In the order of the signers' printed keys, each signer once.
    pub signatures: Vec<SignerSignature>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignerSignature {
    pub signer: String,
    /// Base64 of 64 bytes.
    pub signature: String,
}

impl Graduation {
    pub fn new(decision_bytes: &[u8], statements: &[Statement]) -> Self {
        let base64 = base64::engine::general_purpose::STANDARD;
        let signatures: BTreeMap<_, _> = statements
            .iter()
            .map(|one| (one.signer.as_str(), one.signature))
            .collect();
        Self {
            decision: base64.encode(decision_bytes),
            signatures: signatures
                .into_iter()
                .map(|(signer, signature)| SignerSignature {
                    signer: signer.to_string(),
                    signature: base64.encode(signature),
                })
                .collect(),
        }
    }
}

/// Row 22: `mint` is refused on every real network until the contract's §8 holds.
pub(super) fn not_activated() -> Refusal {
    Refusal {
        code: Code::NotActivated,
        at: "no graduation counts on this network: its own rules do not yet protect the records \
             that say whose a key is (part 1c), and its content DNA does not know the kind \
             `attestation:derivation` (part 1b)"
            .into(),
        cure: None,
    }
}
