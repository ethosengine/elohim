//! Attestation coordinator — issuance, revocation, queries.
//!
//! Implements the consolidation defined in
//! `genesis/docs/content/elohim-protocol/architecture/2026-05-11-attestation-consolidation-design.md`.
//!
//! Attestation entries are `Content` entries with `content_type` matching
//! `"attestation:<subtype>"` declared in some pillar manifest. This module
//! provides the coordinator-facing API for callers in elohim DNA and via
//! cross-DNA bridge for imagodei / infrastructure / mishpat callers.

mod issuer;

use std::{collections::HashSet, time::Duration};

use content_store_integrity::{Content, EntryTypes, LinkTypes, StringAnchor, ATTESTATION_KINDS};
use hdk::prelude::*;

use issuer::{
    has_newer_unread, in_turns, is_attestation_about, is_named, issuer_standing, newest_creates,
    newest_of_each, strongest_states, withdrawn_by_author, CreatingAction, IssuerAction,
    IssuerStanding, LinkState, MAX_CREATES_CHECKED, MAX_ENTRY_BYTES, MAX_LINKS_READ,
};

/// Network reads one subject walk will start for entries this conductor cannot
/// prove from its own store.
const MAX_NETWORK_READS: usize = 32;

/// How long one network read may take.
const NETWORK_READ_TIMEOUT_MS: u64 = 2_000;

/// How long a subject walk goes on starting reads. A caller gives up after 60 s
/// by default, and then loses what the walk had already proven.
const WALK_TIME: Duration = Duration::from_secs(10);

/// The random bytes that decide which linking agent a subject walk reads first.
const SALT_BYTES: u32 = 16;

/// The longest reason a revocation may give. With it a revocation stays far below
/// [`MAX_ENTRY_BYTES`].
const MAX_REASON_BYTES: usize = 1024;

#[derive(Serialize, Deserialize, Debug)]
pub struct IssueAttestationInput {
    pub attestation_kind: String, // e.g. "attestation:humanness"
    pub subject_cid: String,
    pub subject_kind: String, // agent | content | device | hub | computation | governance-action
    pub title: String,
    pub description: Option<String>,
    pub reach: String,               // private | community | public | commons
    pub metadata: serde_json::Value, // structured per per-subtype metadata schema
    pub parent_governance_action_cid: Option<String>,
    pub vote_value: Option<String>, // approve | reject | abstain — only for vote attestations
    pub proof_class: String,        // witness (default) | audit | proof | confirmation
    pub proof_evidence: serde_json::Value,
    pub expires_at: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AttestationOutput {
    pub cid: String, // EntryHash of the issued attestation Content
    pub attestation_kind: String,
    pub subject_cid: String,
    pub issuer_cid: String,
}

/// One attestation whose named issuer created it, with the content it signed.
#[derive(Serialize, Deserialize, Debug)]
pub struct ProvenAttestation {
    /// EntryHash of the attestation Content.
    pub cid: String,
    /// `Content.id` of the entry.
    pub content_id: String,
    pub attestation_kind: String,
    pub issuer_cid: String,
    /// `Content.title`. A revocation issued by an older coordinator is told only by
    /// it: `Revocation: ` and the title of what it revokes, and no `revocation`
    /// block in the metadata.
    pub title: String,
    pub metadata_json: String,
    /// Where the issuer's newest create action is on its own chain. It orders
    /// one issuer's attestations; it says nothing between issuers.
    pub issued_seq: u32,
    /// Whether the issuer's own link leads to something later about this subject
    /// that was not read here. It may replace or revoke this attestation. A link by
    /// another agent never sets this.
    pub newer_unread: bool,
}

/// The attestations linked from one subject.
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct ProvenAttestations {
    pub attestations: Vec<ProvenAttestation>,
    /// Linked entries whose claim was not checked here: the entry, or a create
    /// action or link by the issuer it names, is not known to this conductor, the
    /// entry is too large, or the read reached a limit first.
    /// It explains a short count and takes nothing from `attestations`.
    pub unproven: u32,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct RevokeAttestationInput {
    pub attestation_cid: String,
    pub reason: String,
}

pub fn issue_attestation(input: IssueAttestationInput) -> ExternResult<AttestationOutput> {
    issue(input, None)
}

/// Issues an attestation, or with `revocation` the entry that revokes one.
fn issue(
    input: IssueAttestationInput,
    revocation: Option<serde_json::Value>,
) -> ExternResult<AttestationOutput> {
    // Validate kind is in the codegen-emitted catalog (floor 1 in coordinator;
    // the integrity zome also enforces this — defense in depth)
    if !ATTESTATION_KINDS.contains(&input.attestation_kind.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "unknown_attestation_subtype: {}",
            input.attestation_kind
        ))));
    }

    let issuer_cid = agent_info()?.agent_initial_pubkey.to_string();

    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Build the metadata JSON with denormalized fields
    let mut metadata = serde_json::json!({
        "attestation_kind": input.attestation_kind,
        "subject_cid": input.subject_cid,
        "subject_kind": input.subject_kind,
        "validation_method": determine_validation_method(&input),
        "proof_evidence": input.proof_evidence,
    });
    if let Some(ref expires_at) = input.expires_at {
        metadata["expires_at"] = serde_json::json!(expires_at);
    }
    if let Some(ref parent_cid) = input.parent_governance_action_cid {
        metadata["parent_governance_action_cid"] = serde_json::json!(parent_cid);
    }
    if let Some(ref vote_value) = input.vote_value {
        metadata["vote_value"] = serde_json::json!(vote_value);
    }
    if let Some(revocation) = revocation {
        metadata["revocation"] = revocation;
    }
    // Merge subtype-specific metadata fields into evidence_json.summary_metric
    metadata["evidence_json"] = serde_json::json!({
        "summary_metric": input.metadata,
    });

    let metadata_json = serde_json::to_string(&metadata).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "metadata serialization: {e}"
        )))
    })?;

    // Content.id is the deterministic projection lookup key, not the canonical
    // attestation identity (the EntryHash returned below is canonical). It must
    // include the subject: omitting it lets a later attestation by the same
    // issuer and kind displace an unrelated subject in every storage projection.
    let projection_id =
        attestation_content_id(&input.attestation_kind, &issuer_cid, &input.subject_cid);

    // Build the Content entry
    let content = content_store_integrity::Content {
        id: projection_id,
        content_type: input.attestation_kind.clone(),
        title: input.title,
        description: input.description.unwrap_or_default(),
        summary: None,
        content: String::new(),
        content_format: "epr-composite".to_string(),
        tags: vec![input.attestation_kind.clone()],
        source_path: None,
        related_node_ids: vec![input.subject_cid.clone()],
        author_id: Some(issuer_cid.clone()),
        reach: input.reach,
        trust_score: 0.0,
        estimated_minutes: None,
        thumbnail_url: None,
        metadata_json,
        created_at: timestamp.clone(),
        updated_at: timestamp,
        schema_version: 2,
        validation_status: "Valid".to_string(),
        blob_cid: None,
        content_size_bytes: None,
    };

    // Readers skip a larger entry, so its issuer has to learn that here.
    let encoded = SerializedBytes::try_from(content.clone())
        .map_err(|e| wasm_error!(WasmErrorInner::Serialize(e)))?;
    let size = encoded.bytes().len();
    if size > MAX_ENTRY_BYTES {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "attestation_too_large: {size} bytes, at most {MAX_ENTRY_BYTES}"
        ))));
    }

    let action_hash = create_entry(&EntryTypes::Content(content.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::Content(content.clone()))?;

    // `get_content_by_id` is the existing context-bearing read extern. Make
    // attestations independently readable on their authoring peer instead of
    // depending on the generic re-author path to create this link later.
    crate::create_id_to_content_link(&content.id, &action_hash)?;

    // Create AttestationToSubject link
    // Base: StringAnchor keyed on subject_cid (works for any subject type: agent, content, device).
    // Adaptation from plan: plan used ActionHash::try_from which doesn't handle agent pubkey
    // strings. StringAnchor is consistent with existing IdToContent pattern and allows any
    // string CID (agent pubkey, entry hash, or opaque ID) to serve as the lookup key.
    let subject_anchor = StringAnchor::new("attestation_subject", &input.subject_cid);
    let subject_anchor_hash = hash_entry(&EntryTypes::StringAnchor(subject_anchor))?;
    create_link(
        subject_anchor_hash.clone(),
        entry_hash.clone(),
        LinkTypes::AttestationToSubject,
        LinkTag::new(input.subject_kind.as_bytes()),
    )?;

    // If this is an M-of-N child, also create GovernanceActionChild link parent → child.
    // Base: StringAnchor keyed on parent_governance_action_cid (same pattern as above).
    if let Some(ref parent_cid) = input.parent_governance_action_cid {
        let parent_anchor = StringAnchor::new("governance_action", parent_cid.as_str());
        let parent_anchor_hash = hash_entry(&EntryTypes::StringAnchor(parent_anchor))?;
        create_link(
            parent_anchor_hash,
            entry_hash.clone(),
            LinkTypes::GovernanceActionChild,
            LinkTag::new(input.vote_value.as_deref().unwrap_or("approve").as_bytes()),
        )?;
    }

    // Update the content id to the entry hash (content-addressed identity)
    // Note: The entry was committed with placeholder_id; in production the elohim-storage
    // post-commit projection will use action_hash as the dht_anchor_hash and entry_hash as the
    // cid column. We return entry_hash as the canonical CID.
    let _ = action_hash; // stored in source chain; post-commit signal will project to storage

    Ok(AttestationOutput {
        cid: entry_hash.to_string(),
        attestation_kind: input.attestation_kind,
        subject_cid: input.subject_cid,
        issuer_cid,
    })
}

fn attestation_content_id(kind: &str, issuer_cid: &str, subject_cid: &str) -> String {
    format!("attest-{kind}-{issuer_cid}-{subject_cid}")
}

fn determine_validation_method(input: &IssueAttestationInput) -> &'static str {
    if input.parent_governance_action_cid.is_some() {
        "M-of-N-vote"
    } else {
        "peer-confirm" // default for unilateral attestations issued via this coordinator
    }
}

/// Lists the attestations linked from `subject_cid` whose named issuer created
/// them. See [`get_proven_attestations_for_subject`] for what is withheld.
pub fn get_attestations_for_subject(subject_cid: String) -> ExternResult<Vec<AttestationOutput>> {
    let found = get_proven_attestations_for_subject(&subject_cid)?;
    Ok(found
        .attestations
        .into_iter()
        .map(|proven| AttestationOutput {
            cid: proven.cid,
            attestation_kind: proven.attestation_kind,
            subject_cid: subject_cid.clone(),
            issuer_cid: proven.issuer_cid,
        })
        .collect())
}

/// Reads the attestations linked from `subject_cid` whose named issuer created
/// them, with the content each issuer signed.
///
/// An entry is reported when it is an attestation that names this subject and the
/// agent in its `author_id` both created it and linked it. A delete counts only when
/// the author of the deleted link or action made it, so an issuer that deletes its
/// link withdraws the attestation, whoever else links it. Every other linked entry
/// is withheld and logged, and never fails the read. An entry linked twice is
/// reported once.
///
/// An entry that its issuer created, and that only another agent is known to link,
/// is withheld and counted in `unproven`. It puts nothing else in doubt: the issuer
/// may never have reported it, and otherwise anyone could hold back an issuer's
/// attestation by linking such an entry.
///
/// This is what one conductor holds at this moment, not everything that exists. Its
/// own store answers first, so an issuer's later attestation, revocation or delete
/// that has not reached it yet is not seen and is not reported as missing. Two peers
/// can get different answers.
///
/// Limits: one call follows at most [`MAX_LINKS_READ`] links, the newest of each
/// linking agent first and in turns between them, in an order between agents that is
/// drawn again for each call. It skips an entry above [`MAX_ENTRY_BYTES`]. What is
/// not proven here is then asked of the network, at most [`MAX_NETWORK_READS`]
/// times. No read starts after [`WALK_TIME`]. What a limit leaves out is counted in
/// `unproven`, and what was proven is returned. An attestation whose issuer has a
/// later unread link says so in `newer_unread`.
///
/// On one entry it checks the signatures of at most [`MAX_CREATES_CHECKED`] create
/// actions by the named issuer, the newest first. When none of those stands and
/// others were left out, the entry is unproven, even if an older one stands. That
/// bounds what follows the loading of an entry, so the time is checked between
/// entries only.
///
/// The conductor loads all links of a subject, and all actions on one entry, at
/// once. That loading, and one pass over what it returns, is not limited here.
pub fn get_proven_attestations_for_subject(subject_cid: &str) -> ExternResult<ProvenAttestations> {
    // The anchor `issue` links from.
    let subject_anchor = StringAnchor::new("attestation_subject", subject_cid);
    let subject_anchor_hash = hash_entry(&EntryTypes::StringAnchor(subject_anchor))?;

    // The details keep a deleted link, so that the author of the delete is checked.
    let links: Vec<(SignedActionHashed, Vec<SignedActionHashed>)> = get_links_details(
        LinkQuery::try_new(subject_anchor_hash, LinkTypes::AttestationToSubject)?,
        GetStrategy::default(),
    )?
    .into();

    let links = links
        .into_iter()
        .map(|(create, deletes)| {
            let author = create.action().author().to_string();
            (author, create.action().action_seq(), (create, deletes))
        })
        .collect();
    let salt = random_bytes(SALT_BYTES)?;
    let (links, left_out) = in_turns(links, MAX_LINKS_READ, &salt);

    let deadline = sys_time()?.saturating_add(&WALK_TIME);
    let mut found = ProvenAttestations::default();
    let mut unproven = left_out.len();
    // Every link by its author and place, and the entries that were read to an end.
    // The author's deletes of a link that was left out are not checked.
    let mut linked: Vec<(String, u32, EntryHash)> = left_out
        .iter()
        .filter_map(|(create, _)| link_place(create))
        .collect();
    let mut link_states: Vec<_> = linked
        .iter()
        .map(|(author, _, entry_hash)| ((entry_hash.clone(), author.clone()), LinkState::Unread))
        .collect();
    let mut proven: Vec<(EntryHash, ProvenAttestation)> = Vec::new();
    let mut settled = HashSet::with_capacity(links.len());
    let mut seen = HashSet::with_capacity(links.len());
    let mut not_proven_here = Vec::new();

    // This conductor's own store first, for every link, so that what is proven
    // here does not wait for the network.
    for (create, deletes) in links {
        let Some(place) = link_place(&create) else {
            warn!("link on {subject_cid} ignored: its target is not an entry");
            continue;
        };
        let entry_hash = place.2.clone();
        let link = (entry_hash.clone(), place.0.clone());
        if sys_time()? > deadline {
            unproven += 1;
            linked.push(place);
            link_states.push((link, LinkState::Unread));
            continue;
        }
        let author = create.action().author();
        if withdrawn_by_author(&place.0, &signed_by(author, &deletes)) {
            link_states.push((link, LinkState::Withdrawn));
            continue;
        }
        // Not the act of the agent it names, so it says nothing about that agent.
        if !is_signed(&create) {
            unproven += 1;
            continue;
        }
        linked.push(place);
        link_states.push((link, LinkState::Stands));
        if !seen.insert(entry_hash.clone()) {
            continue;
        }
        match read_linked(&entry_hash, subject_cid, GetOptions::local())? {
            LinkedEntry::Proven(attestation) => {
                settled.insert(entry_hash.clone());
                proven.push((entry_hash, attestation));
            }
            withheld if withheld.may_be_proven_later() => not_proven_here.push(entry_hash),
            withheld => {
                warn!("entry {entry_hash} on {subject_cid} withheld: {withheld:?}");
                if matches!(
                    withheld,
                    LinkedEntry::TooLarge | LinkedEntry::Unproven(IssuerStanding::PartlyChecked)
                ) {
                    unproven += 1;
                } else {
                    settled.insert(entry_hash);
                }
            }
        }
    }

    // A partly synced peer may hold an entry through another agent's action and
    // not yet hold the issuer's.
    for (reads, entry_hash) in not_proven_here.into_iter().enumerate() {
        if reads >= MAX_NETWORK_READS || sys_time()? > deadline {
            unproven += 1;
            continue;
        }
        let options = GetOptions::network().with_timeout_ms(NETWORK_READ_TIMEOUT_MS);
        match read_linked(&entry_hash, subject_cid, options) {
            Ok(LinkedEntry::Proven(attestation)) => {
                settled.insert(entry_hash.clone());
                proven.push((entry_hash, attestation));
            }
            // One unreadable entry must not fail the read of every other.
            withheld => {
                warn!("entry {entry_hash} on {subject_cid} withheld: {withheld:?}");
                if matches!(
                    withheld,
                    Ok(LinkedEntry::Unrelated | LinkedEntry::Unproven(IssuerStanding::Withdrawn))
                ) {
                    settled.insert(entry_hash);
                } else {
                    unproven += 1;
                }
            }
        }
    }

    // An issuer reports an entry by linking it. Another agent's link to it says
    // nothing, and may come first, so this is decided after every link.
    let link_states = strongest_states(link_states);
    let mut link_unread = Vec::new();
    for (entry_hash, attestation) in proven {
        let link = (entry_hash, attestation.issuer_cid.clone());
        let state = link_states.get(&link).copied().unwrap_or_default();
        if state == LinkState::Stands {
            found.attestations.push(attestation);
            continue;
        }
        let (entry_hash, issuer) = link;
        warn!("entry {entry_hash} on {subject_cid} withheld: its issuer's link is {state:?}");
        if state == LinkState::Unknown {
            unproven += 1;
        }
        if state.holds_back_earlier() {
            link_unread.push((issuer, attestation.issued_seq));
        }
    }

    let unread = linked
        .into_iter()
        .filter(|(_, _, entry_hash)| !settled.contains(entry_hash))
        .map(|(author, seq, _)| (author, seq))
        .chain(link_unread);
    let unread = newest_of_each(unread);
    for attestation in &mut found.attestations {
        attestation.newer_unread =
            has_newer_unread(&unread, &attestation.issuer_cid, attestation.issued_seq);
    }
    found.unproven = u32::try_from(unproven).unwrap_or(u32::MAX);
    Ok(found)
}

/// Who linked which entry, and where the link is on its author's chain. `None`
/// when the target is not an entry.
fn link_place(create: &SignedActionHashed) -> Option<(String, u32, EntryHash)> {
    let action = create.action();
    let ActionData::CreateLink(link) = &action.data else {
        return None;
    };
    let entry_hash = link.target_address.clone().into_entry_hash()?;
    Some((action.author().to_string(), action.action_seq(), entry_hash))
}

/// What one linked entry turned out to be.
#[derive(Debug)]
enum LinkedEntry {
    Proven(ProvenAttestation),
    /// An attestation about the subject whose named issuer is not proven.
    Unproven(IssuerStanding),
    /// Not an attestation about the subject.
    Unrelated,
    /// Above [`MAX_ENTRY_BYTES`], so its content was not decoded.
    TooLarge,
    NotFound,
}

impl LinkedEntry {
    /// Whether an action or entry not yet held here could still prove it.
    fn may_be_proven_later(&self) -> bool {
        matches!(
            self,
            Self::NotFound | Self::Unproven(IssuerStanding::NotAnAuthor)
        )
    }
}

/// Reads a linked entry and decides whether its named issuer is proven.
fn read_linked(
    entry_hash: &EntryHash,
    subject_cid: &str,
    options: GetOptions,
) -> ExternResult<LinkedEntry> {
    // `get` returns one record. The details list every accepted action that wrote
    // the entry, by any agent.
    let Some(Details::Entry(details)) = get_details(entry_hash.clone(), options)? else {
        return Ok(LinkedEntry::NotFound);
    };
    if let Entry::App(bytes) | Entry::CounterSign(_, bytes) = &details.entry {
        if bytes.bytes().len() > MAX_ENTRY_BYTES {
            return Ok(LinkedEntry::TooLarge);
        }
    }
    let Ok(content) = Content::try_from(&details.entry) else {
        return Ok(LinkedEntry::Unrelated);
    };
    let metadata: serde_json::Value =
        serde_json::from_str(&content.metadata_json).unwrap_or_default();
    if !is_attestation_about(
        &content.content_type,
        metadata["subject_cid"].as_str(),
        subject_cid,
    ) {
        return Ok(LinkedEntry::Unrelated);
    }

    let standing = standing_of(content.author_id.as_deref(), &details);
    let IssuerStanding::Proven { seq } = standing else {
        return Ok(LinkedEntry::Unproven(standing));
    };
    Ok(LinkedEntry::Proven(ProvenAttestation {
        cid: entry_hash.to_string(),
        content_id: content.id,
        attestation_kind: content.content_type,
        issuer_cid: content.author_id.unwrap_or_default(),
        title: content.title,
        metadata_json: content.metadata_json,
        issued_seq: seq,
        // Only the walk over every link can tell.
        newer_unread: false,
    }))
}

/// Whether `named`, the `author_id` of an entry, created that entry.
fn standing_of(named: Option<&str>, details: &EntryDetails) -> IssuerStanding {
    let Some(named) = named.filter(|named| !named.is_empty()) else {
        return IssuerStanding::Unnamed;
    };
    // Only an action by the named issuer can prove or withdraw anything, so only
    // those are picked, and only what is picked has its signature checked.
    let by_issuer =
        |action: &&SignedActionHashed| is_named(Some(named), &action.action().author().to_string());
    let actions = details.actions.iter().filter(by_issuer);
    let actions = actions.map(|action| IssuerAction {
        hash: action.as_hash(),
        seq: action.action().action_seq(),
        is_update: !matches!(action.action().data, ActionData::Create(_)),
        action,
    });
    let deletes = details.deletes.iter().filter(by_issuer);
    let deletes = deletes.filter_map(|delete| match &delete.action().data {
        ActionData::Delete(data) => Some((&data.deletes_address, delete)),
        _ => None,
    });
    let (picked, left_out) = newest_creates(actions, deletes, MAX_CREATES_CHECKED);
    let creators: Vec<CreatingAction> = picked
        .into_iter()
        .filter(|(creator, _)| is_signed(creator))
        .map(|(creator, deletes)| {
            let author = creator.action().author();
            CreatingAction {
                author: author.to_string(),
                seq: creator.action().action_seq(),
                deleted_by: signed_by(author, deletes),
            }
        })
        .collect();
    issuer_standing(Some(named), &creators, left_out)
}

/// `author`, if it signed one of `actions`. The first that it signed settles it.
fn signed_by<'a>(
    author: &AgentPubKey,
    actions: impl IntoIterator<Item = &'a SignedActionHashed>,
) -> Vec<String> {
    actions
        .into_iter()
        .find(|action| action.action().author() == author && is_signed(action))
        .map(|_| author.to_string())
        .into_iter()
        .collect()
}

/// Whether the author an action names signed it. A signature that cannot be
/// checked counts as absent, so it fails that action and not the whole read.
fn is_signed(action: &SignedActionHashed) -> bool {
    verify_signature(
        action.action().author().clone(),
        action.signature().clone(),
        action.action(),
    )
    .unwrap_or_else(|error| {
        warn!("signature on {} not checked: {error}", action.as_hash());
        false
    })
}

pub fn revoke_attestation(input: RevokeAttestationInput) -> ExternResult<AttestationOutput> {
    if input.reason.len() > MAX_REASON_BYTES {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "revocation_reason_too_long: {} bytes, at most {MAX_REASON_BYTES}",
            input.reason.len()
        ))));
    }
    let original_hash = EntryHash::try_from(input.attestation_cid.clone()).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "invalid attestation_cid: {e}"
        )))
    })?;
    // Only the agent that issued the original may revoke it. This conductor holds
    // what this agent issued, so its own store decides. The details still answer
    // after another agent deleted the entry, which `get` does not.
    let Some(Details::Entry(details)) = get_details(original_hash, GetOptions::local())? else {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "attestation not found".into()
        )));
    };
    let original_content = Content::try_from(&details.entry)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(format!("decode: {e:?}"))))?;

    if !original_content.content_type.starts_with("attestation:") {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "target is not an attestation".into()
        )));
    }

    // Same-issuer enforcement (manifest-aware cross-issuer revocation is Task B.8).
    let issuer_cid = agent_info()?.agent_initial_pubkey.to_string();
    let original_issuer = original_content
        .author_id
        .clone()
        .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("original has no author_id".into())))?;
    if issuer_cid != original_issuer {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "only the original issuer may revoke (this build)".into()
        )));
    }

    if !matches!(
        standing_of(Some(&original_issuer), &details),
        IssuerStanding::Proven { .. }
    ) {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "the attestation names this agent, but this agent did not issue it".into()
        )));
    }

    let metadata: serde_json::Value = serde_json::from_str(&original_content.metadata_json)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(format!("decode metadata: {e}"))))?;
    let text = |field: &str| metadata[field].as_str().unwrap_or_default().to_string();

    let revoked_at = format!("{:?}", sys_time()?);
    let revocation = serde_json::json!({
        "reason": input.reason,
        "revoked_at": revoked_at,
        "supersedes_cid": input.attestation_cid,
    });

    // The revocation is a new Content entry of the same kind. Its `revocation` block
    // names what it revokes. It copies neither the title nor the evidence of the
    // original: an original near the size limit must stay revocable, and a reader
    // that misses the block must not take the revocation for another report.
    let revoke_input = IssueAttestationInput {
        attestation_kind: original_content.content_type,
        subject_cid: text("subject_cid"),
        subject_kind: text("subject_kind"),
        title: "Revocation".to_string(),
        description: Some("Revoked by its issuer".to_string()),
        reach: original_content.reach,
        metadata: serde_json::json!({}),
        parent_governance_action_cid: None,
        vote_value: None,
        proof_class: "revocation".to_string(),
        proof_evidence: serde_json::json!({ "class": "witness" }),
        expires_at: None,
    };

    issue(revoke_input, Some(revocation))
}

#[cfg(test)]
mod tests {
    use super::attestation_content_id;

    #[test]
    fn projection_id_distinguishes_subjects_for_one_issuer_and_kind() {
        let first =
            attestation_content_id("attestation:device-health", "uhCAkIssuer", "release-alpha");
        let second =
            attestation_content_id("attestation:device-health", "uhCAkIssuer", "release-beta");

        assert_eq!(
            first,
            "attest-attestation:device-health-uhCAkIssuer-release-alpha"
        );
        assert_ne!(
            first, second,
            "different subjects must not share a projection id"
        );
    }
}
