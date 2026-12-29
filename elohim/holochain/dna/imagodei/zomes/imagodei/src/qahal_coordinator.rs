//! Qahal coordinator: atomic multi-step orchestration for Collective + Collab flows.
//!
//! Per spec §2 + §5.1. Coordinator-only authority gates (link traversal happens here,
//! integrity-zome validators remain pure-data).

use hdk::prelude::*;
use imagodei_integrity::qahal::{
    CollabAgreement, Collective, MemberKind, Membership, MembershipRole,
};
use imagodei_integrity::{EntryTypes, LinkTypes, StringAnchor, UnitEntryTypes};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CreateCollectiveInput {
    pub charter: String,
    pub display_name: String,
    pub salt: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CreateCollabAgreementInput {
    pub participants: Vec<String>,
    pub scope: String,
    pub share_allocation_json: String,
    pub commons_pool_tribute: f64,
    pub governance_terms_json: String,
    pub initial_tier: String,
    pub display_name_for_qahal: String,
    pub salt: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AttestCollabAgreementInput {
    pub agreement_action_hash: ActionHash,
    pub attesting_collective_cid: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct WithdrawMembershipInput {
    pub membership_action_hash: ActionHash,
    pub collab_qahal_cid: String,
}

// =============================================================================
// Task 4: create_collective — atomic Collective + founder Steward Membership
// =============================================================================

/// Create a new Collective.
///
/// The founder's Steward Membership is created atomically in the same call to
/// resolve the chicken-and-egg of "who attests the first steward?". The founder
/// is bootstrapped via synthetic `sponsor_cid = "founder"` which the integrity
/// validator `validate_membership_pure` explicitly accepts.
///
/// Returns the `ActionHash` of the Collective entry. Callers use this hash for
/// subsequent reads (`get_collective_by_action`, `list_memberships_for_collective`)
/// and as the base for collab-agreement links in Tasks 5–6.
#[hdk_extern]
pub fn create_collective(input: CreateCollectiveInput) -> ExternResult<ActionHash> {
    let block_height = current_block_height()?;
    let founder_agent_pubkey = agent_info()?.agent_initial_pubkey;
    let founder_cid = encode_agent_cid(&founder_agent_pubkey);

    let collective = Collective {
        founder_agent_cid: founder_cid.clone(),
        charter: input.charter,
        display_name: input.display_name,
        created_at_block_height: block_height,
        salt: input.salt,
        anchor_agreement_cid: None,
    };

    let collective_hash = create_entry(&EntryTypes::Collective(collective))?;
    let collective_cid = action_hash_to_cid(&collective_hash);

    // Atomically create founder Steward Membership.
    // `sponsor_cid = Some("founder")` satisfies the integrity gate which
    // requires Steward-role memberships to carry a sponsor. The integrity
    // validator (validate_membership_pure) explicitly documents this bypass.
    let founder_membership = Membership {
        member_cid: founder_cid,
        member_kind: MemberKind::Person,
        collective_cid: collective_cid.clone(),
        role: MembershipRole::Steward,
        sponsor_cid: Some("founder".into()),
        joined_at_block_height: block_height,
        withdrawn_at_block_height: None,
    };
    let membership_hash = create_entry(&EntryTypes::Membership(founder_membership))?;

    // Anchor for discovery: StringAnchor("collective", <collective_cid>) -> Collective
    let charter_anchor = StringAnchor::new("collective", &collective_cid);
    let charter_anchor_hash = hash_entry(&EntryTypes::StringAnchor(charter_anchor))?;
    create_link(
        charter_anchor_hash,
        collective_hash.clone(),
        LinkTypes::CharterAnchor,
        (),
    )?;

    // Bidirectional discovery: Collective -> Membership
    create_link(
        collective_hash.clone(),
        membership_hash,
        LinkTypes::HasMembership,
        (),
    )?;

    Ok(collective_hash)
}

/// Read back a Collective record by its ActionHash.
///
/// Returns `None` if the entry has not yet been committed or is not
/// accessible in this network partition. Sweettests use this for the
/// "Collective record exists" assertion.
#[hdk_extern]
pub fn get_collective_by_action(action_hash: ActionHash) -> ExternResult<Option<Record>> {
    get(action_hash, GetOptions::default())
}

/// List all Membership records linked from a Collective's ActionHash.
///
/// Traverses the `HasMembership` links from the given Collective ActionHash
/// and fetches the linked Membership entries in one batched DHT read. Skipped
/// entries (DHT hole, network partition) are silently omitted — callers should
/// retry if the count is unexpected.
#[hdk_extern]
pub fn list_memberships_for_collective(collective_hash: ActionHash) -> ExternResult<Vec<Record>> {
    let query = LinkQuery::try_new(collective_hash, LinkTypes::HasMembership)?;
    let links = get_links(query, GetStrategy::default())?;
    let membership_hashes = links
        .into_iter()
        .filter_map(|link| link.target.into_action_hash())
        .collect::<Vec<_>>();

    let records = HDK.with(|h| {
        h.borrow().get(
            membership_hashes
                .into_iter()
                .map(|hash| GetInput::new(hash.into(), GetOptions::default()))
                .collect(),
        )
    })?;

    Ok(records.into_iter().flatten().collect())
}

// =============================================================================
// Task 5: create_collab_agreement — pre-validated, pre-declared agreement
// =============================================================================

/// Create a CollabAgreement entry.
///
/// Pre-validates share-allocation JSON structure and tribute > 0 before commit.
/// The integrity validator checks pure-data fields (participant count, tribute
/// range, tier). This coordinator gate adds the structural JSON shape check and
/// verifies shares + tribute sum to 1.0.
///
/// Returns the ActionHash of the CollabAgreement entry. The Collab-Qahal is
/// NOT instantiated yet — instantiation is deferred until all participating
/// Collectives have counter-attested via `attest_collab_agreement`.
#[hdk_extern]
pub fn create_collab_agreement(input: CreateCollabAgreementInput) -> ExternResult<ActionHash> {
    validate_share_allocation_json(&input.share_allocation_json, input.commons_pool_tribute)?;

    let agent_cid = encode_agent_cid(&agent_info()?.agent_initial_pubkey);
    let agreement = CollabAgreement {
        authored_by_agent_cid: agent_cid,
        participants: input.participants.clone(),
        scope: input.scope,
        share_allocation_json: input.share_allocation_json,
        commons_pool_tribute: input.commons_pool_tribute,
        governance_terms_json: input.governance_terms_json,
        anchor_collective_cid: None,
        initial_tier: input.initial_tier,
        created_at_block_height: current_block_height()?,
        salt: input.salt,
    };
    create_entry(&EntryTypes::CollabAgreement(agreement))
}

/// Counter-attest a CollabAgreement on behalf of a participating Collective.
///
/// The caller must be a current Steward of `attesting_collective_cid` (checked
/// via `HasMembership` link traversal — OK in coordinator, not integrity zome).
///
/// Each attestation is recorded as an `AttestationOnAgreement` link from the agreement
/// ActionHash to the attesting Collective's ActionHash, tagged with the Collective
/// CID bytes for cheap iteration.
///
/// When ALL participants have attested, atomically instantiates the Collab-Qahal:
/// creates a recursive Collective + one Collective-typed Steward Membership per
/// participant, bidirectionally linked via `HasMembership` and
/// `MembershipForAgreement`.
#[hdk_extern]
pub fn attest_collab_agreement(input: AttestCollabAgreementInput) -> ExternResult<()> {
    // 1. Verify caller is a current Steward of the attesting Collective.
    let caller_cid = encode_agent_cid(&agent_info()?.agent_initial_pubkey);
    require_caller_is_steward_of(&caller_cid, &input.attesting_collective_cid)?;

    // 2. Fetch and decode the CollabAgreement.
    let agreement_record = get(input.agreement_action_hash.clone(), GetOptions::default())?
        .ok_or_else(|| wasm_error!("CollabAgreement not found"))?;
    let agreement: CollabAgreement = agreement_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!("{}", e))?
        .ok_or_else(|| wasm_error!("CollabAgreement decode failure"))?;

    // 3. Verify the attesting Collective is a declared participant.
    if !agreement
        .participants
        .contains(&input.attesting_collective_cid)
    {
        return Err(wasm_error!(
            "attesting Collective '{}' is not a participant",
            input.attesting_collective_cid
        ));
    }

    // 4. Record the attestation as a tagged AttestationOnAgreement link.
    //    Tag = Collective CID bytes (UTF-8) for cheap set-membership checks below.
    let attesting_collective_hash =
        decode_collective_cid_to_action(&input.attesting_collective_cid)?;
    create_link(
        input.agreement_action_hash.clone(),
        attesting_collective_hash,
        LinkTypes::AttestationOnAgreement,
        LinkTag::new(input.attesting_collective_cid.as_bytes()),
    )?;

    // 5. Check whether ALL participants have now attested.
    let attestation_links = {
        let q = LinkQuery::try_new(
            input.agreement_action_hash.clone(),
            LinkTypes::AttestationOnAgreement,
        )?;
        get_links(q, GetStrategy::default())?
    };
    let attested_cids: std::collections::HashSet<String> = attestation_links
        .iter()
        .filter_map(|l| {
            std::str::from_utf8(l.tag.0.as_slice())
                .ok()
                .map(|s| s.to_string())
        })
        .collect();

    if agreement
        .participants
        .iter()
        .all(|p| attested_cids.contains(p))
    {
        // All participants attested — instantiate the Collab-Qahal atomically.
        instantiate_collab_qahal(&input.agreement_action_hash, &agreement)?;
    }
    Ok(())
}

/// Atomic Collab-Qahal instantiation.
///
/// Creates the recursive Collective entry + one Collective-typed Steward
/// Membership for each participant, then links them bidirectionally.
/// A `CollabInstantiated` link from the agreement hash serves as the
/// fast-path "is it done?" marker for `get_collab_status`.
fn instantiate_collab_qahal(
    agreement_hash: &ActionHash,
    agreement: &CollabAgreement,
) -> ExternResult<()> {
    let block_height = current_block_height()?;

    let collab_qahal = Collective {
        founder_agent_cid: agreement.authored_by_agent_cid.clone(),
        charter: format!(
            "Collab-Qahal anchored on CollabAgreement {}",
            agreement_hash
        ),
        display_name: format!(
            "Collab: {}",
            agreement.scope.chars().take(64).collect::<String>()
        ),
        created_at_block_height: block_height,
        salt: agreement.salt.clone(),
        anchor_agreement_cid: Some(format!("agreement:{}", agreement_hash)),
    };
    let qahal_hash = create_entry(&EntryTypes::Collective(collab_qahal))?;
    let qahal_cid = action_hash_to_cid(&qahal_hash);

    // Instantiation link: agreement -> instantiated Qahal, unit tag.
    create_link(
        agreement_hash.clone(),
        qahal_hash.clone(),
        LinkTypes::CollabInstantiated,
        (),
    )?;

    // Create a Collective-typed Steward Membership for each participating Collective.
    // sponsor_cid = "agreement:<hash>" — the Agreement IS the sponsorship act.
    let sponsor_cid = format!("agreement:{}", agreement_hash);
    for participant_cid in &agreement.participants {
        let membership = Membership {
            member_cid: participant_cid.clone(),
            member_kind: MemberKind::Collective,
            collective_cid: qahal_cid.clone(),
            role: MembershipRole::Steward,
            sponsor_cid: Some(sponsor_cid.clone()),
            joined_at_block_height: block_height,
            withdrawn_at_block_height: None,
        };
        let m_hash = create_entry(&EntryTypes::Membership(membership))?;
        // Collab-Qahal -> Membership (discovery)
        create_link(
            qahal_hash.clone(),
            m_hash.clone(),
            LinkTypes::HasMembership,
            (),
        )?;
        // Agreement -> Membership (provenance)
        create_link(
            agreement_hash.clone(),
            m_hash,
            LinkTypes::MembershipForAgreement,
            (),
        )?;
    }
    Ok(())
}

// =============================================================================
// Task 5: query helpers
// =============================================================================

/// Return "Instantiated" if all participants have attested and the Collab-Qahal
/// exists, or "PendingAttestations" otherwise.
///
/// Queries `CollabInstantiated` links — set atomically by `instantiate_collab_qahal`.
/// No tag inspection needed: presence of the link is the signal.
#[hdk_extern]
pub fn get_collab_status(agreement_hash: ActionHash) -> ExternResult<String> {
    let q = LinkQuery::try_new(agreement_hash, LinkTypes::CollabInstantiated)?;
    let links = get_links(q, GetStrategy::default())?;
    if links.is_empty() {
        Ok("PendingAttestations".into())
    } else {
        Ok("Instantiated".into())
    }
}

/// Return the Collab-Qahal CID ("collective:<hash>") for a fully-attested
/// CollabAgreement.  Errors if not yet instantiated.
#[hdk_extern]
pub fn get_collab_qahal_cid_for_agreement(agreement_hash: ActionHash) -> ExternResult<String> {
    let q = LinkQuery::try_new(agreement_hash, LinkTypes::CollabInstantiated)?;
    let links = get_links(q, GetStrategy::default())?;
    let instantiation = links
        .first()
        .ok_or_else(|| wasm_error!("Collab not yet instantiated"))?;
    let qahal_hash = instantiation
        .target
        .clone()
        .into_action_hash()
        .ok_or_else(|| wasm_error!("CollabInstantiated link target is not an ActionHash"))?;
    Ok(action_hash_to_cid(&qahal_hash))
}

/// List Membership records for a Collective identified by its CID string.
///
/// Convenience wrapper over `list_memberships_for_collective` for callers who
/// hold the CID string (e.g., after `get_collab_qahal_cid_for_agreement`).
#[hdk_extern]
pub fn list_memberships_for_collective_cid(collective_cid: String) -> ExternResult<Vec<Record>> {
    let collective_hash = decode_collective_cid_to_action(&collective_cid)?;
    list_memberships_for_collective(collective_hash)
}

/// Enumerate the household Collective CIDs the CALLING agent is a current
/// (non-withdrawn) `Person` member of, read from the caller's OWN source chain.
///
/// ## Why this exists (DHT-truth discovery, index-free)
///
/// `identity_fill` (elohim-storage) needs the set of households a pod belongs to
/// in order to project `humans.household_id`. Its existing source seeds that set
/// from the LOCAL `collectives` SQL projection — which is EMPTY on a pod whose
/// `CollectiveCommitted` signals landed on a different conductor (the seeder
/// single-targets one doorway). The fill then inherits the very gap it exists to
/// cure and no-ops.
///
/// The households a pod belongs to are nonetheless DHT truth: household-formation
/// authors every member's `Membership` on THAT member's OWN conductor
/// (formation-ceremony realism rung 3), so the caller's source chain carries its
/// own memberships. `query()` returns them with NO anchor/link index — which is
/// the only index-free enumeration available, because there is deliberately no
/// global "all collectives" anchor (`CharterAnchor` is keyed per-cid, so it is a
/// point-lookup base, never an enumerable one).
///
/// ## Household discriminator (byte-identical with the live projection)
///
/// A `create_collective` founder always authors a `Person` Steward membership,
/// but the SAME entry type backs BOTH households and community collectives — the
/// charter distinguishes them (`{"kind":"household"}` ⇒ family), exactly as the
/// storage reconcile controller's `on_collective_projected` derives
/// `governance_layer`. So `member_kind == Person` is necessary but NOT
/// sufficient: each candidate Collective is fetched and its charter checked, so
/// this returns ONLY households — matching what the live `on_membership_projected`
/// path stamps `household_id` for (family only). Best-effort per record: an
/// undecodable membership or an unresolved collective is skipped (next sweep).
///
/// ## Latest-state-wins over withdrawal
///
/// `withdraw_membership_clean` appends an `update_entry` on the ORIGINAL
/// Membership rather than rewriting it, so a withdrawn household still has a
/// live (non-withdrawn) Create record on the chain. Records are walked in
/// ascending chain order and a collective_cid is inserted when its record is
/// not withdrawn and removed when it is, so the last record touching a given
/// collective_cid decides membership — a later re-join re-inserts it.
#[hdk_extern]
pub fn get_my_household_collective_cids(_: ()) -> ExternResult<Vec<String>> {
    // Two-phase read (perf fix — was a single `query(include_entries(true))`).
    //
    // Phase 1: HEADERS ONLY. On our pinned conductor fork, `SourceChain::query`
    // (holochain_state/src/source_chain.rs) loads the WHOLE chain's actions —
    // "no filtering applied here" — and, when `include_entries(true)`,
    // batch-loads EVERY entry on the chain; `ChainQueryFilter` filters in Rust
    // afterward. So `entry_type(..)` alone reduces nothing when paired with
    // `include_entries(true)` — only `include_entries(false)` does, because
    // `filter_actions` needs just action metadata. `identity_fill`
    // (elohim-storage) calls this every 300s on every node, so cutting the
    // whole-chain entry batch-load down to "just the Membership headers"
    // matters at scale.
    let membership_entry_type: EntryType = UnitEntryTypes::Membership.try_into()?;
    let headers = query(
        ChainQueryFilter::new()
            .entry_type(membership_entry_type)
            .include_entries(false),
    )?;

    // Phase 2: materialise ONLY the Membership-typed survivors, locally.
    // `get_details` — NOT `get` — deliberately: `query()` (the original
    // approach) returns tombstoned (deleted) records exactly like live ones,
    // since it is a raw chain scan with no CRUD-liveness filter, while `get()`
    // returns only LIVE records. Swapping in `get()` here would silently drop
    // a deleted Membership and change this function's results relative to the
    // behaviour being replaced. `GetOptions::local()` mirrors phase 1: this
    // agent's own chain, no network hop.
    let mut records: Vec<Record> = Vec::with_capacity(headers.len());
    for header in &headers {
        let Some(details) = get_details(header.action_address().clone(), GetOptions::local())?
        else {
            continue;
        };
        if let Details::Record(record_details) = details {
            records.push(record_details.record);
        }
    }

    // Latest-state-wins, in ascending chain order: `first_seen` records the
    // insertion order of each collective_cid the FIRST time it is ever
    // observed alive; `alive` tracks current (non-withdrawn) membership.
    // A withdrawal removes from `alive` without touching `first_seen`, so a
    // later re-join re-inserts into `alive` and the survivor's reported
    // position is still its first-ever appearance.
    let mut first_seen: Vec<String> = Vec::new();
    let mut alive: std::collections::HashSet<String> = std::collections::HashSet::new();
    for record in &records {
        let Some(m) = record.entry().to_app_option::<Membership>().ok().flatten() else {
            continue;
        };
        if m.member_kind != MemberKind::Person {
            continue;
        }
        if m.withdrawn_at_block_height.is_none() {
            if alive.insert(m.collective_cid.clone()) {
                first_seen.push(m.collective_cid.clone());
            }
        } else {
            alive.remove(&m.collective_cid);
        }
    }

    let mut cids: Vec<String> = Vec::new();
    for collective_cid in first_seen {
        if !alive.contains(&collective_cid) {
            continue;
        }
        if collective_cid_is_household(&collective_cid)? {
            cids.push(collective_cid);
        }
    }
    Ok(cids)
}

/// True when `collective_cid` resolves to a Collective whose charter declares a
/// household. DHT `get` (gossiped even when authored on another conductor); an
/// unresolvable cid or a non-household charter yields `false` (skip this sweep).
fn collective_cid_is_household(collective_cid: &str) -> ExternResult<bool> {
    let Ok(action) = decode_collective_cid_to_action(collective_cid) else {
        return Ok(false);
    };
    let Some(record) = get(action, GetOptions::default())? else {
        return Ok(false);
    };
    let Some(collective) = record.entry().to_app_option::<Collective>().ok().flatten() else {
        return Ok(false);
    };
    Ok(charter_declares_household(&collective.charter))
}

/// Household derivation from a Collective charter. Intentionally mirrors
/// `elohim-storage` `reconcile::controller::on_collective_projected` (the
/// `{"kind":"household"}` ⇒ family contract) so this coordinator and the SQL
/// projection agree on household-ness. Tolerant: a non-JSON charter is not a
/// household. KEEP IN SYNC with `on_collective_projected` if the charter schema
/// evolves.
fn charter_declares_household(charter: &str) -> bool {
    #[derive(serde::Deserialize, Default)]
    struct CharterHints {
        #[serde(default)]
        kind: Option<String>,
    }
    serde_json::from_str::<CharterHints>(charter)
        .map(|h| h.kind.as_deref() == Some("household"))
        .unwrap_or(false)
}

// =============================================================================
// Private helpers
// =============================================================================

/// Encode an AgentPubKey as the canonical `agent:<pubkey>` CID string used
/// throughout the imagodei coordinator (mirrors the `.to_string()` pattern
/// already used in `create_agent` and `commit_key_rotation`).
fn encode_agent_cid(pubkey: &AgentPubKey) -> String {
    format!("agent:{}", pubkey)
}

/// Encode an ActionHash as the canonical `collective:<hash>` CID string used
/// as the collective_cid field in Membership entries.
fn action_hash_to_cid(hash: &ActionHash) -> String {
    format!("collective:{}", hash)
}

/// Return the current time as a microsecond epoch value, used as a proxy for
/// block height until the real block-height primitive is available in HDK.
fn current_block_height() -> ExternResult<u64> {
    Ok(sys_time()?.as_micros() as u64)
}

/// Verify that the given agent CID is an active Steward of the given Collective.
///
/// Traverses `HasMembership` links from the Collective's ActionHash and checks
/// for a CURRENT (see `membership_is_current`) Steward Membership with matching
/// `member_cid`. This is intentionally coordinator-only (link traversal is not
/// permitted in the integrity zome).
fn require_caller_is_steward_of(agent_cid: &str, collective_cid: &str) -> ExternResult<()> {
    let collective_hash = decode_collective_cid_to_action(collective_cid)?;
    let membership_records = list_memberships_for_collective(collective_hash)?;
    for record in membership_records {
        if let Some(m) = record.entry().to_app_option::<Membership>().ok().flatten() {
            if m.member_cid == agent_cid && matches!(m.role, MembershipRole::Steward) {
                if membership_is_current(&record)? {
                    return Ok(());
                }
            }
        }
    }
    Err(wasm_error!(
        "caller is not a current Steward of {}",
        collective_cid
    ))
}

/// True iff `create_record` (a Membership fetched by its ORIGINAL Create
/// ActionHash, e.g. from `list_memberships_for_collective`) is CURRENT:
/// the Create itself is not withdrawn, AND no Update of it **authored by the
/// same agent as the Create** is withdrawn.
///
/// ## Why this exists — the bug this closes
///
/// `get(create_action_hash, ..)` always resolves to the Create's own record;
/// it does NOT follow to the latest Update (unlike an EntryHash-addressed
/// get, or `get_my_household_collective_cids`'s own-chain walk, which is
/// already latest-state-wins by construction). `withdraw_membership_clean`
/// withdraws by appending an `update_entry` on the original — it never
/// rewrites it — so a plain `get()` on the Create hash reports "not
/// withdrawn" forever. Any authority gate that read `.withdrawn_at_block_height`
/// straight off a `list_memberships_for_collective` record (as
/// `require_caller_is_steward_of` used to) was checking stale state: a
/// Steward who had withdrawn kept full authority indefinitely.
///
/// ## Why same-author, not "any Update"
///
/// `imagodei_integrity`'s `validate` callback has an `OpEntry::UpdateEntry`
/// arm that discards `action` (`lib.rs` ~:1154) and has no `Membership` case
/// at all, falling through to `Ok(ValidateCallbackResult::Valid)` — so ANY
/// agent can append a syntactically-valid Update to ANY Membership entry,
/// including one they neither authored nor are the subject of. Honouring a
/// foreign-authored update here would trade "a withdrawn Steward keeps
/// power" for "any agent can revoke (or fabricate) any Steward's standing" —
/// strictly worse. Only an Update authored by the SAME agent as the Create
/// is treated as authoritative; a foreign Update is ignored by this helper
/// (until the imagodei integrity zome gains an update-author-must-match-
/// create-author validation rule — see the backlog row this fix updates).
///
/// ## Network read, on purpose
///
/// This is an AUTHORITY gate: "no withdrawal found" must mean "there truly
/// is none reachable," not "none is cached locally." `get_details` here uses
/// `GetOptions::default()` (Network), matching every other authority read in
/// this file (`get`, `get_collective_by_action`, `list_memberships_for_collective`).
/// Do NOT switch this to `GetOptions::local()`.
///
/// ## Single level only — updates-of-updates
///
/// `withdraw_membership_clean` is the only extern in this zome that calls
/// `update_entry` on a Membership. Its `membership_action_hash` input is not
/// restricted to an original Create hash at the type level, so an
/// update-of-update chain (a second `update_entry` targeting a previously
/// -returned Update's action hash rather than the Create's) is not
/// structurally impossible. But no extern in this zome ever hands a caller
/// an Update's action hash to feed back in, and every current caller
/// (`create_collective`'s founder membership, `instantiate_collab_qahal`'s
/// per-participant memberships, `affirm_membership`'s returned hash) passes
/// only the ORIGINAL Create hash into `withdraw_membership_clean`. So this
/// walk follows only DIRECT updates of the Create (`record_details.updates`),
/// not updates-of-updates — there is no exercised path today that produces a
/// second level to walk. If a future extern starts chaining updates off a
/// previously-returned Update hash, this must become a recursive walk.
fn membership_is_current(create_record: &Record) -> ExternResult<bool> {
    let create_membership: Membership = create_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!("{}", e))?
        .ok_or_else(|| wasm_error!("Membership decode failure"))?;
    if create_membership.withdrawn_at_block_height.is_some() {
        return Ok(false);
    }

    let create_action_hash = create_record.action_address().clone();
    let create_author = create_record.action().author().clone();

    // This is an authority gate, so an unreadable answer is a refusal, never a
    // grant: wrongly refusing a current Steward costs a retry once the DHT
    // settles; wrongly honouring a withdrawn one cannot be undone. Both read
    // holes below fail CLOSED, and say why.
    let Some(details) = get_details(create_action_hash, GetOptions::default())? else {
        return Err(wasm_error!(
            "cannot verify this Membership is current (its update details are not readable yet) — retry"
        ));
    };
    let Details::Record(record_details) = details else {
        return Err(wasm_error!(
            "expected Record details for a Membership Create"
        ));
    };

    for update in &record_details.updates {
        if update.action().author() != &create_author {
            continue;
        }
        // A same-author update EXISTS; withdrawal is the only extern that
        // updates a Membership, so one we cannot read is most likely exactly
        // the withdrawal we are looking for.
        let update_hash = update.action_address().clone();
        let Some(update_record) = get(update_hash, GetOptions::default())? else {
            return Err(wasm_error!(
                "cannot verify this Membership is current (a same-author update is not readable yet) — retry"
            ));
        };
        let Some(updated_membership) = update_record
            .entry()
            .to_app_option::<Membership>()
            .map_err(|e| wasm_error!("{}", e))?
        else {
            return Err(wasm_error!(
                "cannot verify this Membership is current (a same-author update carries no readable Membership)"
            ));
        };
        if updated_membership.withdrawn_at_block_height.is_some() {
            return Ok(false);
        }
    }

    Ok(true)
}

/// Decode a `collective:<ActionHash>` CID string back to its ActionHash.
///
/// The ActionHash was encoded via `action_hash_to_cid` which uses
/// `format!("collective:{}", hash)` where the ActionHash Display impl
/// produces the base64url-encoded holo-hash string (e.g. "uhCkkXXX...").
/// `ActionHash::try_from(&str)` reverses that encoding.
fn decode_collective_cid_to_action(cid: &str) -> ExternResult<ActionHash> {
    let raw = cid
        .strip_prefix("collective:")
        .ok_or_else(|| wasm_error!("collective CID must start with 'collective:'; got: {}", cid))?;
    ActionHash::try_from(raw)
        .map_err(|_| wasm_error!("invalid ActionHash in collective CID: {}", cid))
}

// =============================================================================
// Task 6: withdraw_membership_clean — clean-exit per spec §6.4
// =============================================================================

/// Withdraw a Membership via the clean-exit path (spec §6.4).
///
/// Sets `withdrawn_at_block_height` to the current block height. Future REA
/// flow allocation calculations at blocks >= withdrawn do not accrue to this
/// member (share-routing in Tasks 13/14 honours this boundary).
///
/// Authority rules:
/// - `Person` membership: caller must equal `member_cid`.
/// - `Collective` membership: caller must be a current Steward of the
///   withdrawing Collective.
/// - `ElohimAgent` membership: not supported in M1 (returns an error).
#[hdk_extern]
pub fn withdraw_membership_clean(input: WithdrawMembershipInput) -> ExternResult<()> {
    let existing = get(input.membership_action_hash.clone(), GetOptions::default())?
        .ok_or_else(|| wasm_error!("Membership not found"))?;
    let m: Membership = existing
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!("{}", e))?
        .ok_or_else(|| wasm_error!("Membership decode failure"))?;

    // Authority check: caller must be the member (Person) or a current Steward
    // of the withdrawing Collective (Collective-typed memberships).
    let caller_cid = encode_agent_cid(&agent_info()?.agent_initial_pubkey);
    match m.member_kind {
        MemberKind::Person => {
            if m.member_cid != caller_cid {
                return Err(wasm_error!(
                    "only the member may withdraw their own Person Membership"
                ));
            }
        }
        MemberKind::Collective => {
            require_caller_is_steward_of(&caller_cid, &m.member_cid)?;
        }
        MemberKind::ElohimAgent => {
            // ElohimAgent membership withdrawal is governed differently; deferred.
            return Err(wasm_error!(
                "ElohimAgent Membership withdrawal not supported in M1"
            ));
        }
    }

    let block_height = current_block_height()?;
    let updated = Membership {
        withdrawn_at_block_height: Some(block_height),
        ..m
    };
    update_entry(
        input.membership_action_hash,
        &EntryTypes::Membership(updated),
    )?;
    Ok(())
}

/// Read the **latest** Membership record reachable from a creation ActionHash.
///
/// After `withdraw_membership_clean` runs an `update_entry`, the original
/// action still resolves via `get(originalHash)` to the pre-update entry
/// (HDK semantics: each action hash refers to a specific commit, and
/// `get` is action-addressed). To observe the updated state from the
/// original creation hash, we must traverse `RecordDetails.updates` and
/// resolve the latest Update action.
///
/// Used post-`withdraw_membership_clean` to assert that
/// `withdrawn_at_block_height` is now `Some(_)` — see sweettest
/// `qahal_collab_t0_test::withdraw_membership_clean_exit` (regression
/// repro: DNA #1268 panic at qahal_collab_t0_test.rs:470).
#[hdk_extern]
pub fn get_membership_by_action(action_hash: ActionHash) -> ExternResult<Record> {
    let details = get_details(action_hash.clone(), GetOptions::default())?
        .ok_or_else(|| wasm_error!("Membership not found"))?;
    match details {
        Details::Record(record_details) => {
            // Updates are ordered by the source-chain action sequence; the
            // last entry is the most recent update reachable from this
            // original action. M1 Membership flows produce at most one
            // Update (clean withdrawal), so single-step follow is correct.
            // If multi-step updates become possible (e.g. reactivation),
            // this should iterate to the leaf of the update chain.
            if let Some(latest_update) = record_details.updates.last() {
                let updated_hash = latest_update.action_address().clone();
                get(updated_hash, GetOptions::default())?
                    .ok_or_else(|| wasm_error!("Membership Update record missing"))
            } else {
                Ok(record_details.record)
            }
        }
        Details::Entry(_) => Err(wasm_error!(
            "Expected Record details, got Entry-level details"
        )),
    }
}

/// Pre-validate the share-allocation JSON before committing a CollabAgreement.
///
/// Checks:
/// 1. Parses as valid JSON.
/// 2. `form == "declared"` (M1 only supports this form).
/// 3. `commons_pool_tribute` in JSON matches the `claimed_tribute` field.
/// 4. Tribute > 0 (structural — integrity also gates this on the entry field).
/// 5. `shares[*].share` sum + tribute == 1.0 (within 1e-6 tolerance).
fn validate_share_allocation_json(json: &str, claimed_tribute: f64) -> ExternResult<()> {
    let parsed: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| wasm_error!("share_allocation JSON parse error: {}", e))?;

    let form = parsed
        .get("form")
        .and_then(|v| v.as_str())
        .ok_or_else(|| wasm_error!("share_allocation.form missing or not a string"))?;
    if form != "declared" {
        return Err(wasm_error!(
            "M1 only supports share_allocation.form=\"declared\"; got \"{}\"",
            form
        ));
    }

    let tribute = parsed
        .get("commons_pool_tribute")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| {
            wasm_error!("share_allocation.commons_pool_tribute missing or not a number")
        })?;

    if (tribute - claimed_tribute).abs() > 1e-9 {
        return Err(wasm_error!(
            "share_allocation.commons_pool_tribute ({}) must match the commons_pool_tribute field ({})",
            tribute,
            claimed_tribute
        ));
    }
    if tribute <= 0.0 {
        return Err(wasm_error!("commons_pool_tribute must be > 0"));
    }

    let shares = parsed
        .get("shares")
        .and_then(|v| v.as_array())
        .ok_or_else(|| wasm_error!("share_allocation.shares missing or not an array"))?;

    let share_sum: f64 = shares
        .iter()
        .filter_map(|s| s.get("share").and_then(|v| v.as_f64()))
        .sum();

    if (share_sum + tribute - 1.0).abs() > 1e-6 {
        return Err(wasm_error!(
            "share_allocation shares ({}) + tribute ({}) must sum to 1.0",
            share_sum,
            tribute
        ));
    }
    Ok(())
}

// =============================================================================
// Household formation — recognition-of-the-given membership flow
// Spec: genesis/docs/superpowers/specs/2026-06-04-household-formation-ceremony-design.md §4.1
// The graduated flow (request/attest) is the sibling path; this is affirmation:
// the relationship pre-exists, the substrate witnesses, it does not gate.
// =============================================================================

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct IssueHouseholdInviteInput {
    pub collective_cid: String,
    /// "steward" | "contributor" | "observer"
    pub role: String,
    pub expires_at_micros: i64,
    /// Caller-supplied randomness (32 hex chars by convention, like salt).
    /// The replay guard is keyed on this nonce.
    pub nonce: String,
}

/// The unsigned portion — exactly what the issuer signs and the affirmer verifies.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct HouseholdInvitePayload {
    pub collective_cid: String,
    pub role: String,
    pub sponsor_cid: String,
    pub expires_at_micros: i64,
    pub nonce: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct HouseholdInviteToken {
    pub collective_cid: String,
    pub role: String,
    pub sponsor_cid: String,
    pub expires_at_micros: i64,
    pub nonce: String,
    pub issuer_pubkey: AgentPubKey,
    pub signature: Signature,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AffirmMembershipInput {
    pub token: HouseholdInviteToken,
}

fn parse_role(role: &str) -> ExternResult<MembershipRole> {
    match role {
        "steward" => Ok(MembershipRole::Steward),
        "contributor" => Ok(MembershipRole::Contributor),
        "observer" => Ok(MembershipRole::Observer),
        other => Err(wasm_error!("unknown membership role: {}", other)),
    }
}

fn invite_payload_of(token: &HouseholdInviteToken) -> HouseholdInvitePayload {
    HouseholdInvitePayload {
        collective_cid: token.collective_cid.clone(),
        role: token.role.clone(),
        sponsor_cid: token.sponsor_cid.clone(),
        expires_at_micros: token.expires_at_micros,
        nonce: token.nonce.clone(),
    }
}

/// Issue a single-use, signed, TTL'd household invite. Caller must be a current
/// Steward of the collective. The token travels OUT-OF-BAND (QR / LAN / deep
/// link / seeder memory) — it is deliberately NOT a DHT entity (entity model:
/// Category C; the durable proof of invitation is the resulting Membership's
/// sponsor chain).
///
/// NOTE: a "steward" role token expands governance authority — any current
/// Steward can mint further Stewards with no quorum. Acceptable for the
/// household rubric (founding family); collective rubrics that need M-of-N
/// steward admission must gate issuance at a higher layer.
#[hdk_extern]
pub fn issue_household_invite(
    input: IssueHouseholdInviteInput,
) -> ExternResult<HouseholdInviteToken> {
    if input.nonce.len() < 16 {
        return Err(wasm_error!("invite nonce must be at least 16 chars"));
    }
    let issuer_pubkey = agent_info()?.agent_initial_pubkey;
    let issuer_cid = encode_agent_cid(&issuer_pubkey);
    require_caller_is_steward_of(&issuer_cid, &input.collective_cid)?;

    let payload = HouseholdInvitePayload {
        collective_cid: input.collective_cid,
        role: input.role,
        sponsor_cid: issuer_cid,
        expires_at_micros: input.expires_at_micros,
        nonce: input.nonce,
    };
    let signature = sign(issuer_pubkey.clone(), &payload)?;
    Ok(HouseholdInviteToken {
        collective_cid: payload.collective_cid,
        role: payload.role,
        sponsor_cid: payload.sponsor_cid,
        expires_at_micros: payload.expires_at_micros,
        nonce: payload.nonce,
        issuer_pubkey,
        signature,
    })
}

/// Affirm membership in a household collective — the recognition-of-the-given
/// flow. The CALLER's own agent authors the Membership (their identity is
/// theirs from day one); the token's sponsor chain carries the issuer's side
/// of the mutual witness. Replay-guarded via a consumed-nonce anchor link.
#[hdk_extern]
pub fn affirm_membership(input: AffirmMembershipInput) -> ExternResult<ActionHash> {
    let token = input.token;

    // 1. Expiry.
    // sys_time() is the AFFIRMER's local conductor clock — a hostile affirmer
    // controls their own clock, so expiry is a convenience gate, not a
    // cryptographically enforced boundary. Acceptable here: the affirmer is
    // the invited family member, not an adversary of the invite they hold.
    let now_micros = sys_time()?.as_micros();
    if now_micros > token.expires_at_micros {
        return Err(wasm_error!("invite token expired"));
    }

    // 2. Issuer authority: the signer must be a CURRENT Steward of the collective.
    let issuer_cid = encode_agent_cid(&token.issuer_pubkey);
    if issuer_cid != token.sponsor_cid {
        return Err(wasm_error!("token sponsor_cid does not match issuer key"));
    }
    require_caller_is_steward_of(&issuer_cid, &token.collective_cid)?;

    // 3. Signature over the canonical payload.
    let payload = invite_payload_of(&token);
    let valid = verify_signature(
        token.issuer_pubkey.clone(),
        token.signature.clone(),
        &payload,
    )?;
    if !valid {
        return Err(wasm_error!("invite token signature invalid"));
    }

    // 4. Replay guard: consumed-nonce anchor. Coordinator-side by design —
    //    integrity validators are pure-data here (no link traversal allowed).
    //
    // KNOWN LIMITATION (concurrent-affirm window): the check-then-create below
    // is not atomic across the DHT. Two conductors affirming the SAME token
    // near-simultaneously can both pass the emptiness check and commit two
    // Membership entries for the same (member_cid, collective_cid). This guard
    // is strict against sequential REPLAYS, best-effort against true races.
    // Downstream is safe: the storage projection dedupes — collective_participations
    // carries UNIQUE(h_app_id, collective_id, human_id) and create_participation
    // upserts on that key — so a raced duplicate collapses to one row.
    //
    // Nonce uniqueness is DNA-scoped (anchor keyed on nonce alone); accidental
    // cross-collective collision is negligible at the 32-hex-char convention.
    let consumed_anchor = StringAnchor::new("invite-consumed", &token.nonce);
    let consumed_anchor_hash = hash_entry(&EntryTypes::StringAnchor(consumed_anchor.clone()))?;
    let collective_hash = decode_collective_cid_to_action(&token.collective_cid)?;
    let existing = {
        let q = LinkQuery::try_new(consumed_anchor_hash.clone(), LinkTypes::CharterAnchor)?;
        get_links(q, GetStrategy::default())?
    };
    if !existing.is_empty() {
        return Err(wasm_error!("invite token already consumed"));
    }
    create_entry(&EntryTypes::StringAnchor(consumed_anchor))?;
    create_link(
        consumed_anchor_hash,
        collective_hash.clone(),
        LinkTypes::CharterAnchor,
        (),
    )?;

    // 5. The Membership — authored by the AFFIRMER's agent.
    let block_height = current_block_height()?;
    let member_cid = encode_agent_cid(&agent_info()?.agent_initial_pubkey);
    let membership = Membership {
        member_cid,
        member_kind: MemberKind::Person,
        collective_cid: token.collective_cid,
        role: parse_role(&token.role)?,
        sponsor_cid: Some(token.sponsor_cid),
        joined_at_block_height: block_height,
        withdrawn_at_block_height: None,
    };
    let membership_hash = create_entry(&EntryTypes::Membership(membership))?;
    create_link(
        collective_hash,
        membership_hash.clone(),
        LinkTypes::HasMembership,
        (),
    )?;
    // post_commit's existing to_app_option::<Membership>() arm emits
    // MembershipCommitted — no signal code needed here.
    Ok(membership_hash)
}

/// Check the mandate for an evidence reading at this observer. The first
/// version admits only the original, still serving founder of each collective.
#[hdk_extern]
pub fn meaning_steward(input: (String, String)) -> ExternResult<bool> {
    let (collective, issuer) = input;
    let hash = decode_collective_cid_to_action(&collective)?;
    let Some(record) = get_collective_by_action(hash.clone())? else {
        return Err(wasm_error!("collective unavailable"));
    };
    let agent = format!("agent:{issuer}");
    let Some(group) = record.entry().to_app_option::<Collective>().ok().flatten() else {
        return Ok(false);
    };
    if record.action().author().to_string() != issuer || group.founder_agent_cid != agent {
        return Ok(false);
    }
    for membership in list_memberships_for_collective(hash)? {
        let Some(m) = membership
            .entry()
            .to_app_option::<Membership>()
            .ok()
            .flatten()
        else {
            continue;
        };
        if membership.action().author() == record.action().author()
            && m.collective_cid == collective
            && m.member_cid == agent
            && m.sponsor_cid.as_deref() == Some("founder")
            && matches!(m.role, MembershipRole::Steward)
            && matches!(m.member_kind, MemberKind::Person)
            && membership_is_current(&membership)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}
