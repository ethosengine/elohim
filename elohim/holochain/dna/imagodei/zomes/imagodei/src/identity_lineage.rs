//! Identity key-lineage — chain-root over the `KeyRotation` version DAG.
//!
//! Wave B (gap #1) of `genesis/docs/superpowers/plans/2026-07-17-identity-head-key-lineage-plan.md`.
//!
//! **B0 architecture decision (compose, don't build).** The identity lineage DAG
//! is the ALREADY-WIRED imagodei `KeyRotation` edges (`recovery_v2.rs`), NOT a new
//! `version_parent` field and NOT a second rotation mechanism. Each `KeyRotation`
//! carries `superseded_agent_pubkey → new_agent_pubkey`; read as a version DAG,
//! that superseded→new edge IS the `version_parent` back-pointer (a SET, for the
//! merge/recovery case). This module makes the chain QUERYABLE — deriving a stable
//! **chain-root** (the genesis key, `version_parent = []`) and the current **head** —
//! purely from existing entries + links. It is **coordinator-only → DNA-hash-neutral**:
//! it adds no entry type, no link type, and no integrity change (it reads the
//! `AgentToKeyRotation` and `HumanToCurrentAgent` links `commit_key_rotation`
//! already authors).
//!
//! Chain-root stability is the contract: the root NEVER changes across
//! rotation/recovery (every re-pointing that targets it would silently break
//! otherwise). It is proven by the pure-logic property tests below and generalizes
//! Wave A's degenerate root — for an un-rotated identity the root is the key itself.

use crate::details_own_store_first;
use hdk::prelude::*;
use imagodei_integrity::{
    EntryTypes, KeyRotation, LinkTypes, RecoveryAuthority, StringAnchor, UnitEntryTypes,
};

// =============================================================================
// Pure logic (unit-testable without an HDK runtime) — mirrors the recovery_v2
// pure-logic + HDI-wrapper split. Operates on an in-memory edge model so the
// walk algorithm is proven deterministic and append-stable independent of DHT.
// =============================================================================

/// A single version edge read off a `KeyRotation`: `new_key`'s immediate
/// version-parent is `superseded_key` (the superseded→new relationship, read as
/// a `version_parent` SET member).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionEdge {
    pub new_key: AgentPubKey,
    pub superseded_key: AgentPubKey,
}

/// The immediate version-parents of `key` — the superseded keys of every edge
/// whose `new_key == key`. Empty ⇒ `key` is a genesis node (`version_parent = []`).
pub fn version_parents_of(key: &AgentPubKey, edges: &[VersionEdge]) -> Vec<AgentPubKey> {
    edges
        .iter()
        .filter(|e| &e.new_key == key)
        .map(|e| e.superseded_key.clone())
        .collect()
}

/// Walk the version-parent edges back to the genesis root (`version_parent = []`).
///
/// Deterministic and append-stable:
/// - On a merge (a key with multiple version-parents — the recovery-reconcile
///   case) the walk follows the byte-minimal parent, so it always terminates at
///   ONE stable root.
/// - Adding a CHILD edge (a new rotation off the current head) never changes any
///   ancestor's root — the walk from an existing node is unaffected (chain-root
///   stability is the contract).
/// - A cycle has no root. No honest rotation makes one, so it is an error.
fn chain_root_by(
    start: AgentPubKey,
    mut parents_of: impl FnMut(&AgentPubKey) -> ExternResult<Vec<AgentPubKey>>,
) -> ExternResult<AgentPubKey> {
    let mut current = start;
    let mut visited: Vec<AgentPubKey> = Vec::new();
    loop {
        if visited.contains(&current) {
            return Err(wasm_error!(WasmErrorInner::Guest(
                "identity root undecided: the key rotations form a cycle".into()
            )));
        }
        visited.push(current.clone());
        let mut parents = parents_of(&current)?;
        if parents.is_empty() {
            return Ok(current); // genesis
        }
        // Deterministic min-by-bytes on merge keeps the root stable (PROVISIONAL
        // tiebreak — same class as chain_head_of's; real merge-reconcile is the
        // kinship-lineage follow-on: backlog identity-chain-merge-reconcile-kinship-lineage).
        parents.sort_by(|a, b| a.get_raw_39().cmp(b.get_raw_39()));
        current = parents.remove(0);
    }
}

/// The current head of a chain: the `new_key` that is not itself superseded by
/// any edge (the tip), reachable forward from `root`. Empty edge-set ⇒ `root`
/// itself (an un-rotated identity is its own head). On a fork, byte-minimal tip
/// for determinism — a PROVISIONAL tiebreak. Choosing the head by lineage
/// judgment (not raw-byte order) on a genuine fork/merge is the kinship-lineage
/// merge-reconcile follow-on (dormant until real rotation produces multi-tip
/// DAGs): genesis/data/timeline/backlog/identity-chain-merge-reconcile-kinship-lineage.md
///
/// `missing` holds the authors of links whose rotation is not here yet. The head is
/// refused as incomplete when such a link can be a step of this chain: its author is
/// the head found, or a valid rotation starts from a key this walk does not reach.
/// That catches a missing step written by the head itself and a missing middle. It does
/// not catch a last step written by another key, and a recovery is written by the new
/// key: until its rotation is here, the answer is the old head. A link by another author
/// changes nothing, unless a rotation that names this human does not connect: with one of
/// those, any link to nothing refuses the head. A chain without a tip has no head.
pub fn chain_head_of(
    root: &AgentPubKey,
    edges: &[VersionEdge],
    missing: &[AgentPubKey],
) -> Result<AgentPubKey, &'static str> {
    // An edge that does not connect to the root says nothing about this chain.
    let mut reached = vec![root.clone()];
    let mut next = 0;
    while let Some(key) = reached.get(next).cloned() {
        for edge in edges.iter().filter(|e| e.superseded_key == key) {
            if !reached.contains(&edge.new_key) {
                reached.push(edge.new_key.clone());
            }
        }
        next += 1;
    }
    let gap = edges.iter().any(|e| !reached.contains(&e.superseded_key));
    // Tips = reached keys never appearing as a superseded_key.
    let mut tips: Vec<AgentPubKey> = reached
        .into_iter()
        .filter(|key| !edges.iter().any(|o| &o.superseded_key == key))
        .collect();
    tips.sort_by(|a, b| a.get_raw_39().cmp(b.get_raw_39()));
    tips.dedup();
    if missing.iter().any(|author| gap || tips.contains(author)) {
        return Err("identity head incomplete: a key rotation is not here yet");
    }
    tips.into_iter()
        .next()
        .ok_or("identity head undecided: the key rotations form a cycle")
}

// =============================================================================
// HDK wrappers (resolve DHT links → delegate to the walk). Read-only.
// =============================================================================

/// What links to rotations lead to.
struct LinkedRotations {
    valid: Vec<KeyRotation>,
    /// The authors of links whose rotation is not here yet.
    missing: Vec<AgentPubKey>,
}

/// The rotations that links of `link_type` on `anchor` name. Deletes of the links
/// are ignored like deletes of the rotations: this DNA makes neither.
fn linked_rotations(anchor: StringAnchor, link_type: LinkTypes) -> ExternResult<LinkedRotations> {
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, link_type)?;
    let expected: ScopedEntryDefIndex = UnitEntryTypes::KeyRotation.try_into()?;
    let mut found = LinkedRotations {
        valid: Vec::new(),
        missing: Vec::new(),
    };
    for (create, _) in get_links_details(query, GetStrategy::default())?.into_inner() {
        let ActionData::CreateLink(link) = &create.action().data else {
            continue;
        };
        if let Some(action_hash) = link.target_address.clone().into_action_hash() {
            match details_own_store_first(action_hash)?.map(|d| read_rotation(d, &expected)) {
                Some(ReadRotation::Valid(rotation)) => found.valid.push(rotation),
                Some(ReadRotation::NotOne) => {}
                Some(ReadRotation::NotHereYet) | None => {
                    found.missing.push(create.action().author().clone())
                }
            }
        }
    }
    Ok(found)
}

#[derive(Debug, PartialEq)]
enum ReadRotation {
    Valid(KeyRotation),
    /// The record is here and its entry is not.
    NotHereYet,
    NotOne,
}

/// The rotation a link names. It counts only when its record is reported Valid;
/// a delete aimed at it is ignored, because this DNA never deletes a rotation.
fn read_rotation(details: Details, expected: &ScopedEntryDefIndex) -> ReadRotation {
    match details {
        Details::Record(RecordDetails {
            record,
            validation_status: ValidationStatus::Valid,
            ..
        }) if matches!(&record.action().data, ActionData::Create(CreateData {
            entry_type: EntryType::App(def), ..
        }) if def.zome_index == expected.zome_index && def.entry_index == expected.zome_type) =>
        {
            match record.entry().to_app_option() {
                Ok(Some(rotation)) => ReadRotation::Valid(rotation),
                _ => ReadRotation::NotHereYet,
            }
        }
        _ => ReadRotation::NotOne,
    }
}

/// Resolve one back-step: the version-parents (superseded keys) of `key`.
/// `commit_key_rotation` anchors every rotation on `agent_rotation:{new_key}`
/// via `AgentToKeyRotation`, so a link off that anchor means `key` was the
/// `new_agent_pubkey` of a rotation — its `superseded_agent_pubkey` is the parent.
fn resolve_version_parents(key: &AgentPubKey) -> ExternResult<Vec<AgentPubKey>> {
    let anchor = StringAnchor::new("agent_rotation", &key.to_string());
    let found = linked_rotations(anchor, LinkTypes::AgentToKeyRotation)?;
    parents_in(key, found).map_err(|e| wasm_error!(WasmErrorInner::Guest(e.into())))
}

fn parents_in(key: &AgentPubKey, found: LinkedRotations) -> Result<Vec<AgentPubKey>, &'static str> {
    let parents: Vec<AgentPubKey> = found
        .valid
        .into_iter()
        .filter(|rotation| &rotation.new_agent_pubkey == key)
        .map(|rotation| rotation.superseded_agent_pubkey)
        .collect();
    // The key itself says it replaced another: it is not a genesis key. A rotation that
    // the superseded key wrote is not caught here while its record is missing.
    if parents.is_empty() && found.missing.contains(key) {
        return Err("identity lineage incomplete: a key rotation is not here yet");
    }
    Ok(parents)
}

/// The immediate version-parents (superseded keys) of `agent`. Empty ⇒ genesis, and
/// provisional while a rotation is missing.
#[hdk_extern]
pub fn identity_version_parents(agent: AgentPubKey) -> ExternResult<Vec<AgentPubKey>> {
    resolve_version_parents(&agent)
}

/// The stable chain-root (genesis key) for any key in an identity's lineage.
/// Walks the `KeyRotation` superseded→new DAG backwards to `version_parent = []`.
/// For an un-rotated identity the root is the key itself (Wave A's degenerate
/// root — kept coherent so the storage projection resolves un-rotated == rooted).
/// The answer is provisional while a rotation is missing. A cycle has no root.
#[hdk_extern]
pub fn identity_chain_root(agent: AgentPubKey) -> ExternResult<AgentPubKey> {
    chain_root_by(agent, resolve_version_parents)
}

/// The current head key of the chain anchored on `human_agent_pubkey` (the
/// stable identity anchor — the same value `commit_key_rotation` keys the
/// `current_agent:{human_agent_pubkey}` anchor on). Collects the human's
/// rotations and returns the structural tip (the `new_key` not superseded by any
/// rotation). For an un-rotated identity, the head is `human_agent_pubkey`.
#[hdk_extern]
pub fn identity_head(human_agent_pubkey: AgentPubKey) -> ExternResult<AgentPubKey> {
    let anchor = StringAnchor::new("current_agent", &human_agent_pubkey.to_string());
    let found = linked_rotations(anchor, LinkTypes::HumanToCurrentAgent)?;
    let edges: Vec<VersionEdge> = found
        .valid
        .into_iter()
        .filter(|rotation| rotation.human_agent_pubkey == human_agent_pubkey)
        .map(|rotation| VersionEdge {
            new_key: rotation.new_agent_pubkey,
            superseded_key: rotation.superseded_agent_pubkey,
        })
        .collect();
    chain_head_of(&human_agent_pubkey, &edges, &found.missing)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(e.into())))
}

// =============================================================================
// B3 — rotate_identity_key authorization (controller-policy gate).
//
// The rotation node is a `KeyRotation` (the version-DAG append); WHICH controllers
// may authorize it is the binds-identity `controller_policy` (mishpat declares it;
// the caller passes which declared policy governs — a declared dependency, the
// lens-version-DAG "which head applies is declared" principle). The two policies
// enforceable from LOCAL evidence (no cross-DNA read) are gated here; steward-set
// (which needs the notarized controller set) is Wave C. Ontology guard: the
// recovery quorum is a *controller*, named alongside self — not an override.
// =============================================================================

/// The controller policy governing a rotation, parsed from the binds-identity
/// declaration's `controller_policy.kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControllerPolicy {
    /// The current head key is its own controller — self-authorized rotation.
    SelfKey,
    /// A named steward-set authorizes (resolution is Wave C — reads binds-identity).
    StewardSet,
    /// An M-of-N recovery quorum authorizes (the grandma case). Reuses the wired
    /// `RecoveryAuthority`/`RecoveryRequest` semantics — validated downstream by
    /// the `KeyRotation` integrity validator on `create_entry`.
    RecoveryQuorum,
}

impl ControllerPolicy {
    /// Parse the wire discriminator (matches the mishpat binds-identity
    /// `controller_policy.kind` enum: self | steward-set | recovery-quorum).
    pub fn parse(kind: &str) -> Result<Self, String> {
        match kind {
            "self" => Ok(ControllerPolicy::SelfKey),
            "steward-set" => Ok(ControllerPolicy::StewardSet),
            "recovery-quorum" => Ok(ControllerPolicy::RecoveryQuorum),
            other => Err(format!(
                "controller_policy '{other}' not in enum (self|steward-set|recovery-quorum)"
            )),
        }
    }
}

/// Pure authorization decision for `rotate_identity_key`. `Ok(())` ⇒ authorized.
///
/// - **self**: the caller must BE the current head key (`caller_is_current_head`).
///   A non-head caller is REFUSED before any entry is written.
/// - **recovery-quorum**: the rotation must carry a recovery authority variant
///   (`has_recovery_authority`); the M-of-N quorum itself is validated by the
///   `KeyRotation` integrity validator when the entry is committed (that is the
///   notarized quorum check — not re-implemented here).
/// - **steward-set**: REFUSED this wave — resolving the notarized controller set
///   is Wave C (the did:elohim assembly). No insecure default door.
pub fn authorize_rotation(
    policy: &ControllerPolicy,
    caller_is_current_head: bool,
    has_recovery_authority: bool,
) -> Result<(), String> {
    match policy {
        ControllerPolicy::SelfKey => {
            if caller_is_current_head {
                Ok(())
            } else {
                Err(
                    "rotate_identity_key: self-policy requires the caller to be the current \
                     head key (unauthorized controller)"
                        .to_string(),
                )
            }
        }
        ControllerPolicy::RecoveryQuorum => {
            if has_recovery_authority {
                Ok(())
            } else {
                Err(
                    "rotate_identity_key: recovery-quorum policy requires a recovery authority \
                     (IntimateQuorum or CryptographicQuorum) on the rotation"
                        .to_string(),
                )
            }
        }
        // Declare/authorize asymmetry (INTENTIONAL — not a bug). A steward-set
        // `controller_policy` is ACCEPTED at DECLARE time by mishpat
        // `validate_binds_identity` (commitments.rs, the "steward-set" arm — it
        // records the declared intent, validating only a non-empty controller set)
        // but REFUSED here at AUTHORIZE time, because resolving the notarized
        // controller set is Wave C (the did:elohim assembly). Declaring the policy
        // is safe; authorizing a rotation under it is gated until the set can be
        // resolved — no insecure default door.
        ControllerPolicy::StewardSet => Err(
            "rotate_identity_key: steward-set controller resolution is Wave C (reads the \
             notarized binds-identity controller set)"
                .to_string(),
        ),
    }
}

/// Input for `rotate_identity_key` — appends a version node to an identity's
/// key-lineage DAG, authorized by the declared controller policy.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RotateIdentityKeyInput {
    /// The stable identity anchor (chain-root / genesis key) — the same value
    /// `commit_key_rotation` keys `current_agent:{human_agent_pubkey}` on.
    pub human_agent_pubkey: AgentPubKey,
    /// The new head key this rotation advances the chain to.
    pub new_agent_pubkey: AgentPubKey,
    /// The key being superseded — MUST be the chain's current head (you can only
    /// rotate the current head; a stale-key rotation is refused).
    pub superseded_agent_pubkey: AgentPubKey,
    /// The governing binds-identity `controller_policy.kind` (a DECLARED
    /// dependency): "self" | "steward-set" | "recovery-quorum".
    pub controller_policy: String,
    /// The recovery authority carried on the `KeyRotation` entry. For
    /// recovery-quorum policy this is the M-of-N quorum (validated by the
    /// `KeyRotation` integrity validator on commit). Required by the entry shape.
    pub authority: RecoveryAuthority,
    /// The recovery-request the authority references (a `KeyRotation` field;
    /// cross-referenced by the coordinator recovery flow, not by this gate).
    pub recovery_request_hash: ActionHash,
}

/// Append a version node to an identity's key-lineage DAG, authorized by the
/// current controllers per the active binds-identity `controller_policy`
/// (Wave B, gap #3). Coordinator-only → DNA-hash-neutral.
///
/// Authorization (the NEW controller-policy gate) runs BEFORE any entry is
/// written; on pass the shared `append_key_rotation_entry` helper commits the
/// SAME version-DAG node `commit_key_rotation` does (one rotation mechanism).
/// The chain-root (genesis) is unchanged by any rotation — only the head advances.
#[hdk_extern]
pub fn rotate_identity_key(
    input: RotateIdentityKeyInput,
) -> ExternResult<crate::KeyRotationOutput> {
    let policy = ControllerPolicy::parse(&input.controller_policy)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(e)))?;

    // Resolve the chain's current head from the lineage DAG.
    let current_head = identity_head(input.human_agent_pubkey.clone())?;

    // Invariant: a rotation supersedes the CURRENT head — never a stale key
    // (that would fork the chain off an abandoned node).
    if input.superseded_agent_pubkey != current_head {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "rotate_identity_key: superseded key {} is not the chain's current head {} \
             (only the current head may be rotated)",
            input.superseded_agent_pubkey, current_head,
        ))));
    }

    // Controller-policy authorization (the new gate).
    let caller = agent_info()?.agent_initial_pubkey;
    let caller_is_current_head = caller == current_head;
    // Only the IMPLEMENTED recovery variants count as present authority at the
    // coordinator layer; the stub variants are refused early with a clear message
    // (the integrity validator would reject them downstream regardless).
    let has_recovery_authority = matches!(
        input.authority,
        RecoveryAuthority::IntimateQuorum { .. } | RecoveryAuthority::CryptographicQuorum { .. }
    );
    authorize_rotation(&policy, caller_is_current_head, has_recovery_authority)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(e)))?;

    // Append the version node. The KeyRotation integrity validator enforces the
    // recovery authority (the notarized M-of-N quorum) at commit time.
    let rotation = KeyRotation {
        human_agent_pubkey: input.human_agent_pubkey,
        new_agent_pubkey: input.new_agent_pubkey,
        superseded_agent_pubkey: input.superseded_agent_pubkey,
        recovery_request_hash: input.recovery_request_hash,
        authority: input.authority,
        rotated_at: sys_time()?,
    };
    let action_hash = crate::append_key_rotation_entry(rotation.clone())?;

    Ok(crate::KeyRotationOutput {
        action_hash,
        rotation,
    })
}

// =============================================================================
// Pure-logic unit tests — the chain-walk correctness + stability proof.
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> AgentPubKey {
        AgentPubKey::from_raw_36(vec![seed; 36])
    }

    /// The root over an in-memory edge set, by the walk that the extern uses.
    fn chain_root_of(start: &AgentPubKey, edges: &[VersionEdge]) -> AgentPubKey {
        root_over(start, edges).unwrap()
    }

    fn root_over(start: &AgentPubKey, edges: &[VersionEdge]) -> ExternResult<AgentPubKey> {
        chain_root_by(start.clone(), |key| Ok(version_parents_of(key, edges)))
    }

    fn edge(new: u8, superseded: u8) -> VersionEdge {
        VersionEdge {
            new_key: key(new),
            superseded_key: key(superseded),
        }
    }

    /// A rotation of the identity 1.
    fn rotation(new: u8, superseded: u8) -> KeyRotation {
        KeyRotation {
            human_agent_pubkey: key(1),
            new_agent_pubkey: key(new),
            superseded_agent_pubkey: key(superseded),
            recovery_request_hash: ActionHash::from_raw_36(vec![3; 36]),
            authority: RecoveryAuthority::IntimateQuorum {
                witness_hashes: vec![],
            },
            rotated_at: Timestamp::from_micros(1),
        }
    }

    #[test]
    fn a_rotation_counts_only_when_valid_and_a_delete_does_not_remove_it() {
        let rotation = rotation(2, 1);
        let signed = |data| {
            SignedActionHashed::with_presigned(
                ActionHashed::with_pre_hashed(
                    Action {
                        header: ActionHeader {
                            author: key(1),
                            timestamp: Timestamp::from_micros(1),
                            action_seq: 4,
                            prev_action: Some(ActionHash::from_raw_36(vec![4; 36])),
                        },
                        data,
                    },
                    ActionHash::from_raw_36(vec![5; 36]),
                ),
                Signature([0; 64]),
            )
        };
        let entry_hash = EntryHash::from_raw_36(vec![6; 36]);
        let record = Record::new(
            signed(ActionData::Create(CreateData {
                entry_type: EntryType::App(AppEntryDef::new(
                    EntryDefIndex(0),
                    ZomeIndex(0),
                    EntryVisibility::Public,
                )),
                entry_hash: entry_hash.clone(),
            })),
            RecordEntry::Present(Entry::app(rotation.clone().try_into().unwrap()).unwrap()),
        );
        let delete = signed(ActionData::Delete(DeleteData {
            deletes_address: ActionHash::from_raw_36(vec![5; 36]),
            deletes_entry_address: entry_hash,
        }));
        let of_type = |index| ScopedEntryDefIndex {
            zome_index: ZomeIndex(0),
            zome_type: EntryDefIndex(index),
        };
        let read_as = |validation_status, deletes, expected| {
            read_rotation(
                Details::Record(RecordDetails {
                    record: record.clone(),
                    validation_status,
                    deletes,
                    updates: vec![],
                }),
                &expected,
            )
        };
        let read = |status, deletes| read_as(status, deletes, of_type(0));
        let counted = ReadRotation::Valid(rotation);
        assert_eq!(read(ValidationStatus::Valid, vec![]), counted);
        assert_eq!(read(ValidationStatus::Valid, vec![delete]), counted);
        assert_eq!(
            read(ValidationStatus::Rejected, vec![]),
            ReadRotation::NotOne
        );
        assert_eq!(
            read(ValidationStatus::Abandoned, vec![]),
            ReadRotation::NotOne
        );
        // An entry of another type that also decodes is not a rotation.
        assert_eq!(
            read_as(ValidationStatus::Valid, vec![], of_type(1)),
            ReadRotation::NotOne
        );
        // The record without its entry says that a rotation exists, not which.
        let without_entry = Details::Record(RecordDetails {
            record: Record::new(record.signed_action().clone(), RecordEntry::NotStored),
            validation_status: ValidationStatus::Valid,
            deletes: vec![],
            updates: vec![],
        });
        assert_eq!(
            read_rotation(without_entry, &of_type(0)),
            ReadRotation::NotHereYet
        );
    }

    #[test]
    fn a_rotation_not_here_yet_leaves_the_head_undecided_only_when_it_can_be_a_step() {
        let head = |edges: &[VersionEdge], missing: &[u8]| {
            let missing: Vec<_> = missing.iter().map(|author| key(*author)).collect();
            chain_head_of(&key(1), edges, &missing)
        };
        let incomplete = Err("identity head incomplete: a key rotation is not here yet");
        // 1 -> 2 -> 3 with the first step missing: 2 -> 3 shows the gap.
        assert_eq!(head(&[edge(3, 2)], &[1]), incomplete);
        // Known: beside a rotation that does not connect, a stranger's link does it too.
        assert_eq!(head(&[edge(3, 2)], &[7]), incomplete);
        // The head says that it replaced itself.
        assert_eq!(head(&[], &[1]), incomplete);
        assert_eq!(head(&[edge(2, 1)], &[2]), incomplete);
        // Otherwise a stranger's link to nothing, or a former key's, stops nobody.
        assert_eq!(head(&[], &[7]), Ok(key(1)));
        assert_eq!(head(&[edge(2, 1)], &[7, 1]), Ok(key(2)));
    }

    #[test]
    fn known_limit_a_recovery_not_here_yet_leaves_the_old_head() {
        // The new key 2 wrote the link and its rotation is missing. From here that looks
        // like a stranger's link to nothing. Only a rule on the link itself can tell.
        assert_eq!(chain_head_of(&key(1), &[], &[key(2)]), Ok(key(1)));
    }

    #[test]
    fn a_key_that_says_it_replaced_another_is_no_genesis_key_while_that_is_missing() {
        let parents = |valid: Vec<KeyRotation>, author: u8| {
            let missing = vec![key(author)];
            parents_in(&key(2), LinkedRotations { valid, missing })
        };
        assert_eq!(
            parents(vec![], 2),
            Err("identity lineage incomplete: a key rotation is not here yet")
        );
        assert_eq!(parents(vec![rotation(2, 1)], 2), Ok(vec![key(1)]));
        // Known limit: in a self rotation the superseded key 1 is the author.
        assert_eq!(parents(vec![], 1), Ok(vec![]));
    }

    #[test]
    fn a_chain_without_a_tip_has_no_head_and_a_fork_has_one() {
        assert_eq!(
            chain_head_of(&key(1), &[edge(2, 1), edge(1, 2)], &[]),
            Err("identity head undecided: the key rotations form a cycle")
        );
        let fork = [edge(3, 1), edge(2, 1)];
        assert_eq!(chain_head_of(&key(1), &fork, &[]), Ok(key(2)));
    }

    #[test]
    fn un_rotated_root_is_the_key_itself() {
        // Degenerate single-node chain (Wave A generalization): no edges ⇒ the
        // key IS its own root and head.
        let g = key(1);
        assert_eq!(chain_root_of(&g, &[]), g);
        assert_eq!(chain_head_of(&g, &[], &[]), Ok(g.clone()));
        assert!(version_parents_of(&g, &[]).is_empty());
    }

    #[test]
    fn linear_chain_root_is_genesis_from_every_node() {
        // G(1) → K1(2) → K2(3): root is G from every node.
        let edges = vec![edge(2, 1), edge(3, 2)];
        assert_eq!(chain_root_of(&key(1), &edges), key(1));
        assert_eq!(chain_root_of(&key(2), &edges), key(1));
        assert_eq!(chain_root_of(&key(3), &edges), key(1));
    }

    #[test]
    fn head_is_the_tip_of_the_chain() {
        let edges = vec![edge(2, 1), edge(3, 2)];
        // From the stable anchor (genesis), head is the tip K2(3).
        assert_eq!(chain_head_of(&key(1), &edges, &[]), Ok(key(3)));
    }

    #[test]
    fn an_edge_that_does_not_connect_to_the_root_moves_no_head() {
        assert_eq!(chain_head_of(&key(9), &[edge(2, 1)], &[]), Ok(key(9)));
        // Byte order would choose 2; it is no part of the chain 8 → 9.
        assert_eq!(
            chain_head_of(&key(8), &[edge(9, 8), edge(2, 1)], &[]),
            Ok(key(9))
        );
    }

    #[test]
    fn root_stable_across_append() {
        // Chain-root stability contract: appending a child edge off the head
        // NEVER changes any ancestor's root.
        let before = vec![edge(2, 1)]; // G → K1
        let after = vec![edge(2, 1), edge(3, 2)]; // G → K1 → K2 (appended)
        assert_eq!(chain_root_of(&key(2), &before), key(1));
        assert_eq!(
            chain_root_of(&key(2), &after),
            key(1),
            "root must be stable across append"
        );
        assert_eq!(chain_root_of(&key(3), &after), key(1));
        // And the head advances while the root holds.
        assert_eq!(chain_head_of(&key(1), &before, &[]), Ok(key(2)));
        assert_eq!(
            chain_head_of(&key(1), &after, &[]),
            Ok(key(3)),
            "head advances"
        );
    }

    #[test]
    fn merge_walk_is_deterministic_and_terminates() {
        // K3(4) has two version-parents (a recovery reconcile / merge): roots
        // {1} via 2 and {5} via 6. Deterministic min-bytes walk yields a single
        // stable root and terminates.
        let edges = vec![edge(2, 1), edge(4, 2), edge(6, 5), edge(4, 6)];
        let root = chain_root_of(&key(4), &edges);
        // min-bytes parent of K3(4) is 2 (2 < 6) → root walks to 1.
        assert_eq!(root, key(1));
        // stable on repeat.
        assert_eq!(chain_root_of(&key(4), &edges), key(1));
    }

    #[test]
    fn cycle_is_guarded() {
        // Malformed cycle 1↔2: the walk ends, and it names no root.
        let edges = vec![edge(2, 1), edge(1, 2)];
        let error = root_over(&key(1), &edges).unwrap_err();
        assert!(format!("{error:?}").contains("identity root undecided"));
    }

    #[test]
    fn version_parents_returns_the_superseded_set() {
        let edges = vec![edge(2, 1), edge(2, 9)]; // K1(2) merges 1 and 9
        let parents = version_parents_of(&key(2), &edges);
        assert_eq!(parents.len(), 2);
        assert!(parents.contains(&key(1)));
        assert!(parents.contains(&key(9)));
    }

    // ---- B3: authorize_rotation ----

    #[test]
    fn policy_parse_enum() {
        assert_eq!(
            ControllerPolicy::parse("self").unwrap(),
            ControllerPolicy::SelfKey
        );
        assert_eq!(
            ControllerPolicy::parse("steward-set").unwrap(),
            ControllerPolicy::StewardSet
        );
        assert_eq!(
            ControllerPolicy::parse("recovery-quorum").unwrap(),
            ControllerPolicy::RecoveryQuorum
        );
        assert!(ControllerPolicy::parse("dictator").is_err());
    }

    #[test]
    fn self_policy_authorized_only_when_caller_is_head() {
        // controller-authorized: caller IS the current head → allowed.
        assert!(authorize_rotation(&ControllerPolicy::SelfKey, true, false).is_ok());
        // unauthorized: caller is NOT the head → refused (before any entry write).
        let err = authorize_rotation(&ControllerPolicy::SelfKey, false, false).unwrap_err();
        assert!(err.contains("unauthorized controller"), "{err}");
    }

    #[test]
    fn recovery_quorum_requires_a_recovery_authority() {
        // grandma case: a valid recovery authority present → gate passes (the
        // M-of-N itself is validated by the KeyRotation integrity validator).
        assert!(authorize_rotation(&ControllerPolicy::RecoveryQuorum, false, true).is_ok());
        // no authority → refused.
        assert!(authorize_rotation(&ControllerPolicy::RecoveryQuorum, false, false).is_err());
    }

    #[test]
    fn steward_set_deferred_to_wave_c() {
        // No insecure default door — steward-set is refused this wave.
        let err = authorize_rotation(&ControllerPolicy::StewardSet, true, true).unwrap_err();
        assert!(err.contains("Wave C"), "{err}");
    }
}
