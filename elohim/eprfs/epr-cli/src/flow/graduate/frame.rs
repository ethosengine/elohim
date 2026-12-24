//! The bundle and the decision: what a proposal writes (the contract's §5 and §6).
//!
//! Both are canonical DAG-CBOR at epoch 1. Every list is in the order of its items' encoded
//! DAG-CBOR bytes, so a shorter text or byte string comes before a longer one, and holds no item
//! twice, so two readers of the same evidence write the same bytes. CIDs and
//! hashes are text, the form the rest of the record uses; signed records are byte strings, kept as
//! received.

use elohim_epr::Reach;
use eprfs_core::{AttestationDraft, BlobCid, DerivationKey, KeyInput};
use serde::{Serialize, Serializer};

use super::evidence::SourceHead;
use super::request::{ActionHash, AgentKey};

/// The epoch of both frames.
pub const EPOCH: u16 = 1;

/// The largest bundle. A larger one is `unmeasured`, never cut.
pub const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;

/// Bytes, written as a byte string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raw(pub Vec<u8>);

impl Serialize for Raw {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

/// What the witnesses sign and the network is shown. The witnesses' signatures lie beside these
/// bytes, never inside them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub epoch: u16,
    /// The entry's author.
    pub author_agent: AgentKey,
    pub method_cid: BlobCid,
    /// `projected` or `raw`.
    pub input_form: &'static str,
    pub input_cid: BlobCid,
    pub output_cid: BlobCid,
    pub bundle_cid: BlobCid,
    pub result_action: ActionHash,
    pub declaration_action: ActionHash,
    pub graduation_policy_action: ActionHash,
    pub witness_policy_action: ActionHash,
    pub space_action: ActionHash,
    pub target_reach: Reach,
    pub required_k: u32,
    /// Whole seconds since 1970, UTC.
    pub read_at: u64,
    /// `read_at` plus the witness policy's age limit.
    pub mint_by: u64,
}

/// The form word of a derivation's input.
pub(super) fn input_form(key: &DerivationKey) -> &'static str {
    match key.input {
        KeyInput::Projected(_) => "projected",
        KeyInput::Raw(_) => "raw",
    }
}

/// The evidence behind a decision, private to the space. Its lists are in canonical order only
/// after [`Bundle::canonical`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bundle {
    pub epoch: u16,
    /// 32 random bytes, so that equal evidence does not show as an equal digest.
    pub salt: Raw,
    /// The result's own signed record.
    pub content_record: Raw,
    /// The input closure's material.
    pub closure: Vec<MaterialEntry>,
    pub checks: Vec<CheckEntry>,
    pub candidate_records: Vec<Raw>,
    pub dependency_records: Vec<Raw>,
    pub contests: Vec<Raw>,
    pub grants: Vec<Raw>,
    pub keys: Vec<KeyEntry>,
    pub identities: Vec<RootEntry>,
    pub sources: Vec<SourceHead>,
    pub observed_k: u32,
    pub counted: Vec<CountedEntry>,
    pub uncounted: Vec<UncountedEntry>,
    /// D5's draft over the first counted record: a cross-check of derivation and output. Its
    /// subject and agent are not the graduation's.
    pub draft: AttestationDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MaterialEntry {
    pub cid: BlobCid,
    pub bytes: Raw,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckEntry {
    pub name: String,
    pub state: &'static str,
}

/// One key that was read, everyone it is tied to, and the signed records that show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyEntry {
    pub key: String,
    pub roots: Vec<ActionHash>,
    pub proofs: Vec<Raw>,
}

/// One identity that was read: its group, its keys, and its members when it is a collective.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RootEntry {
    pub root: ActionHash,
    pub group: ActionHash,
    pub keys: Vec<String>,
    /// The certificate that `keys` is complete.
    pub key_set: Option<Raw>,
    pub same_as: Vec<ActionHash>,
    pub members: Vec<ActionHash>,
    /// The certificate that `members` is complete.
    pub member_set: Option<Raw>,
    /// The membership in the space, where it was read.
    pub membership: Option<Raw>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CountedEntry {
    pub record: BlobCid,
    pub principal: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UncountedEntry {
    pub record: BlobCid,
    pub reason: String,
}

impl Bundle {
    /// This bundle with every list in canonical order.
    pub fn canonical(mut self) -> Result<Self, String> {
        for entry in &mut self.keys {
            entry.roots = sorted(std::mem::take(&mut entry.roots))?;
            entry.proofs = sorted(std::mem::take(&mut entry.proofs))?;
        }
        for entry in &mut self.identities {
            entry.keys = sorted(std::mem::take(&mut entry.keys))?;
            entry.same_as = sorted(std::mem::take(&mut entry.same_as))?;
            entry.members = sorted(std::mem::take(&mut entry.members))?;
        }
        self.closure = sorted(self.closure)?;
        self.checks = sorted(self.checks)?;
        self.candidate_records = sorted(self.candidate_records)?;
        self.dependency_records = sorted(self.dependency_records)?;
        self.contests = sorted(self.contests)?;
        self.grants = sorted(self.grants)?;
        self.keys = sorted(self.keys)?;
        self.identities = sorted(self.identities)?;
        self.sources = sorted(self.sources)?;
        self.counted = sorted(self.counted)?;
        self.uncounted = sorted(self.uncounted)?;
        Ok(self)
    }
}

/// `value` as canonical DAG-CBOR, with the CID of those bytes.
pub fn encode<T: Serialize>(value: &T) -> Result<(BlobCid, Vec<u8>), String> {
    BlobCid::encode_manifest(value).map_err(|error| error.to_string())
}

/// `items` in the order of their encoded bytes, each once.
pub(super) fn sorted<T: Serialize>(items: Vec<T>) -> Result<Vec<T>, String> {
    let mut keyed = items
        .into_iter()
        .map(|item| encode(&item).map(|(_, bytes)| (bytes, item)))
        .collect::<Result<Vec<_>, _>>()?;
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    keyed.dedup_by(|a, b| a.0 == b.0);
    Ok(keyed.into_iter().map(|(_, item)| item).collect())
}
