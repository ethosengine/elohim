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

use std::collections::HashSet;

use content_store_integrity::{Content, EntryTypes, LinkTypes, StringAnchor, ATTESTATION_KINDS};
use hdk::prelude::*;

use crate::graduation;

use issuer::{
    act_state, in_turns, is_attestation_about, is_named, newest_creates, standing_votes,
    time_left_ms, Act, ActState, EntryRead, IssuerAction, Linked, LinkedVote, SignatureCheck,
    MAX_CREATES_CHECKED, MAX_ENTRY_BYTES, MAX_LINKS_READ,
};

/// Network reads one subject walk will start for entries this conductor cannot
/// prove from its own store.
const MAX_NETWORK_READS: usize = 32;

/// How long one network read of an entry may take.
const NETWORK_READ_TIMEOUT_MS: u32 = 2_000;

/// How long the network read of the subject's links may take. It is part of
/// [`WALK_TIME_MS`] and leaves time to read the entries.
const LINKS_READ_TIMEOUT_MS: u32 = 5_000;

/// How long a whole subject walk goes on reading. A caller gives up after 60 s by
/// default, and then loses what the walk had already proven.
const WALK_TIME_MS: u32 = 10_000;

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

/// One attestation that its named issuer reported, with the content it signed. The
/// issuer reports an entry by creating it and then linking it from the subject.
#[derive(Serialize, Deserialize, Debug)]
pub struct ProvenAttestation {
    /// EntryHash of the attestation Content.
    pub cid: String,
    /// `Content.id` of the entry.
    pub content_id: String,
    pub attestation_kind: String,
    pub issuer_cid: String,
    /// `Content.title`. A revocation issued by an older coordinator has no
    /// `revocation` block in the metadata. Its title is `Revocation: ` and the title of
    /// what it revokes. With its description that is a sign and no proof: an ordinary
    /// attestation can have both.
    pub title: String,
    /// `Content.description`. An older coordinator began that of a revocation with
    /// `Revoked: `.
    pub description: String,
    pub metadata_json: String,
    /// Where the create action of this report is on the issuer's chain. It is the one
    /// that the issuer's newest link follows, so another creation without a link does
    /// not re-date the report. It orders one issuer's attestations; it says nothing
    /// between issuers. A revocation is not about an entry dated after it.
    pub issued_seq: u32,
    /// Whether the issuer deleted that create action or that link. A withdrawn
    /// attestation is still listed, because it may be its issuer's newest: an older
    /// one must not count in its place.
    pub withdrawn: bool,
    /// Whether the issuer's own acts leave open that it reported something later about
    /// this subject, which may replace or revoke this attestation. An act by another
    /// agent never sets this.
    pub newer_unread: bool,
}

/// The attestations linked from one subject.
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct ProvenAttestations {
    /// One for each entry, however often it is linked.
    pub attestations: Vec<ProvenAttestation>,
    /// The other linked entries, each counted once, except those that were read and
    /// are no attestation about the subject. The entry, or a create action or link by
    /// the issuer it names, is not known to this conductor or was not checked, the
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
    graduation::not_issued_here(&input.attestation_kind)?;
    issue(input, None)
}

/// Issues an attestation, or with `revocation` the entry that revokes one.
pub(crate) fn issue(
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

    let timestamp = format!("{:?}", sys_time()?);
    let is_revocation = revocation.is_some();
    let content = content_of(&input, revocation, &issuer_cid, &timestamp)?;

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
        let unvalued = if is_revocation { "revoked" } else { "approve" };
        let link_value = input.vote_value.as_deref().unwrap_or(unvalued);
        let parent_anchor = StringAnchor::new("governance_action", parent_cid.as_str());
        let parent_anchor_hash = hash_entry(&EntryTypes::StringAnchor(parent_anchor))?;
        create_link(
            parent_anchor_hash,
            entry_hash.clone(),
            LinkTypes::GovernanceActionChild,
            LinkTag::new(link_value.as_bytes()),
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

/// The entry that says what `input` says, by `issuer_cid` at `timestamp`.
pub(crate) fn content_of(
    input: &IssueAttestationInput,
    revocation: Option<serde_json::Value>,
    issuer_cid: &str,
    timestamp: &str,
) -> ExternResult<Content> {
    // Build the metadata JSON with denormalized fields
    let mut metadata = serde_json::json!({
        "attestation_kind": input.attestation_kind,
        "subject_cid": input.subject_cid,
        "subject_kind": input.subject_kind,
        "validation_method": determine_validation_method(input),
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
        "summary_metric": &input.metadata,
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
        attestation_content_id(&input.attestation_kind, issuer_cid, &input.subject_cid);

    Ok(Content {
        id: projection_id,
        content_type: input.attestation_kind.clone(),
        title: input.title.clone(),
        description: input.description.clone().unwrap_or_default(),
        summary: None,
        content: String::new(),
        content_format: "epr-composite".to_string(),
        tags: vec![input.attestation_kind.clone()],
        source_path: None,
        related_node_ids: vec![input.subject_cid.clone()],
        author_id: Some(issuer_cid.to_string()),
        reach: input.reach.clone(),
        trust_score: 0.0,
        estimated_minutes: None,
        thumbnail_url: None,
        metadata_json,
        created_at: timestamp.to_string(),
        updated_at: timestamp.to_string(),
        schema_version: 2,
        validation_status: "Valid".to_string(),
        blob_cid: None,
        content_size_bytes: None,
    })
}

fn attestation_content_id(kind: &str, issuer_cid: &str, subject_cid: &str) -> String {
    format!("attest-{kind}-{issuer_cid}-{subject_cid}")
}

fn determine_validation_method(input: &IssueAttestationInput) -> &'static str {
    if input.parent_governance_action_cid.is_some() || input.attestation_kind == graduation::KIND {
        "M-of-N-vote"
    } else {
        "peer-confirm" // default for unilateral attestations issued via this coordinator
    }
}

/// Lists the attestations linked from `subject_cid` that their named issuers reported
/// and did not withdraw. See [`get_proven_attestations_for_subject`] for what is
/// withheld.
pub fn get_attestations_for_subject(subject_cid: String) -> ExternResult<Vec<AttestationOutput>> {
    let found = get_proven_attestations_for_subject(&subject_cid)?;
    Ok(found
        .attestations
        .into_iter()
        .filter(|proven| !proven.withdrawn)
        .map(|proven| AttestationOutput {
            cid: proven.cid,
            attestation_kind: proven.attestation_kind,
            subject_cid: subject_cid.clone(),
            issuer_cid: proven.issuer_cid,
        })
        .collect())
}

/// Reads the attestations linked from `subject_cid` that their named issuers reported,
/// with the content each issuer signed.
///
/// An entry is reported when it is an attestation that names this subject and the
/// agent in its `author_id` created it and then linked it. The newest link by that
/// agent and the creation before it decide, so creating the entry again without a link
/// changes nothing. A delete counts only when the author of the deleted link or action
/// made it. An issuer that deletes its link withdraws the attestation, whoever else
/// links it; it is then listed as `withdrawn`. Every other linked entry is withheld
/// and logged, and never fails the read. An entry linked twice is reported once.
///
/// A signature that is not valid says nothing about the agent it names. When the check
/// itself fails, the action may be genuine: the entry is withheld, and the issuer's
/// earlier attestations say so in `newer_unread`.
///
/// A host function that fails to check a signature may instead end the whole call. Then
/// there is no answer.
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
/// times. No read starts after [`WALK_TIME_MS`], which includes the read of the links,
/// and no network read outlasts it. An entry that a limit leaves out is counted in
/// `unproven`, and what was proven is returned. An attestation whose issuer has a
/// later unread link says so in `newer_unread`.
///
/// The links are looked up first, within [`LINKS_READ_TIMEOUT_MS`]. When that lookup
/// fails or takes longer, this call fails and there is no answer at all. A slow peer can
/// cause that, and so can many links on the subject, which any agent can add.
///
/// Other agents' links use up the same room, so they can push an issuer's attestation
/// out of one answer. It is then in `unproven`; an older one never appears in its place
/// without `newer_unread`. There is no second page to ask for.
///
/// On one entry it checks the signatures of at most [`MAX_CREATES_CHECKED`] create
/// actions by the named issuer, the newest first. An entry whose newest link follows
/// one that was left out is unproven. That bounds what follows the loading of an entry,
/// so the time is checked between entries only.
///
/// The conductor loads all links of a subject, and all actions on one entry, at
/// once. That loading, and one pass over what it returns, is not limited here.
pub fn get_proven_attestations_for_subject(subject_cid: &str) -> ExternResult<ProvenAttestations> {
    read_proven(LinkedFrom::Subject(subject_cid))
}

/// The votes on one governance action that stand, each by the issuer it names.
///
/// Read as [`get_proven_attestations_for_subject`] reads, with the same limits, from
/// the links of the action. An issuer has at most one vote of each attestation kind:
/// its newest. When that one was revoked or withdrawn, no older one takes its place. A
/// vote in doubt is left out and counted in the second value, with the entries that
/// were not proven.
///
/// A revocation written before revocations were linked from the action is not seen.
pub(crate) fn standing_votes_on(action_cid: &str) -> ExternResult<(Vec<AttestationOutput>, u32)> {
    let found = read_proven(LinkedFrom::GovernanceAction(action_cid))?;
    let votes = found.attestations.into_iter().map(|row| {
        let metadata: serde_json::Value =
            serde_json::from_str(&row.metadata_json).unwrap_or_default();
        let revocation = &metadata["revocation"];
        LinkedVote {
            cid: row.cid.clone(),
            caster: (row.issuer_cid.clone(), row.attestation_kind.clone()),
            seq: row.issued_seq,
            withdrawn: row.withdrawn,
            newer_unread: row.newer_unread,
            revokes: (!revocation.is_null())
                .then(|| revocation["supersedes_cid"].as_str().map(str::to_string)),
            vote: AttestationOutput {
                cid: row.cid,
                attestation_kind: row.attestation_kind,
                subject_cid: metadata["subject_cid"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                issuer_cid: row.issuer_cid,
            },
        }
    });
    let (votes, in_doubt) = standing_votes(votes);
    Ok((votes, found.unproven.saturating_add(in_doubt)))
}

/// What a set of attestations is linked from.
#[derive(Debug, Clone, Copy)]
enum LinkedFrom<'a> {
    /// The subject they are about.
    Subject(&'a str),
    /// The governance action they were cast on.
    GovernanceAction(&'a str),
}

impl LinkedFrom<'_> {
    /// The anchor [`issue`] links from, and the type of that link.
    fn anchor(self) -> (StringAnchor, LinkTypes) {
        match self {
            Self::Subject(cid) => (
                StringAnchor::new("attestation_subject", cid),
                LinkTypes::AttestationToSubject,
            ),
            Self::GovernanceAction(cid) => (
                StringAnchor::new("governance_action", cid),
                LinkTypes::GovernanceActionChild,
            ),
        }
    }

    /// Whether an entry is an attestation that itself says it belongs here.
    fn is_named_by(self, content_type: &str, metadata: &serde_json::Value) -> bool {
        let (field, cid) = match self {
            Self::Subject(cid) => ("subject_cid", cid),
            Self::GovernanceAction(cid) => ("parent_governance_action_cid", cid),
        };
        is_attestation_about(content_type, metadata[field].as_str(), cid)
    }
}

impl std::fmt::Display for LinkedFrom<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Subject(cid) | Self::GovernanceAction(cid)) = self;
        f.write_str(cid)
    }
}

/// The read that [`get_proven_attestations_for_subject`] describes, from either base.
fn read_proven(from: LinkedFrom<'_>) -> ExternResult<ProvenAttestations> {
    let started = sys_time()?;
    let time_left = |most_ms: u32| -> ExternResult<Option<u64>> {
        let elapsed_ms = crate::elapsed_ms_since(started, sys_time()?);
        Ok(time_left_ms(elapsed_ms, WALK_TIME_MS, most_ms))
    };

    let mut links = Vec::new();
    for (create, deletes) in links_from(from)? {
        match AttestationLink::new(create, deletes) {
            Some(link) => links.push((link.author(), link.seq(), link)),
            None => warn!("link on {from} ignored: its target is not an entry"),
        }
    }
    let salt = random_bytes(SALT_BYTES)?;
    let (links, left_out) = in_turns(links, MAX_LINKS_READ, &salt);

    let mut linked = Linked::new();
    for link in left_out {
        linked.add_unchecked(link.entry_hash.clone(), link.author(), link.seq());
    }
    let mut to_read = Vec::with_capacity(links.len());
    let mut queued = HashSet::with_capacity(links.len());
    for link in links {
        if time_left(1)?.is_none() {
            linked.add_unchecked(link.entry_hash.clone(), link.author(), link.seq());
            continue;
        }
        let state = link.state();
        linked.add(link.entry_hash.clone(), link.author(), link.seq(), state);
        // One that its author did not sign gives no reason to read the entry.
        if state.is_some() && queued.insert(link.entry_hash.clone()) {
            to_read.push(link.entry_hash);
        }
    }

    // This conductor's own store first, for every entry, so that what is proven here
    // does not wait for the network.
    let mut read = Vec::with_capacity(to_read.len());
    let mut not_known_here = Vec::new();
    for entry_hash in to_read {
        let entry = match time_left(1)? {
            Some(_) => read_linked(&entry_hash, from, GetOptions::local()),
            None => EntryRead::Unread,
        };
        if linked.may_be_known_later(&entry_hash, &entry) {
            not_known_here.push((entry_hash, entry));
        } else {
            read.push((entry_hash, entry));
        }
    }

    // A partly synced peer may hold an entry through another agent's action and
    // not yet hold the issuer's.
    for (reads, (entry_hash, known)) in not_known_here.into_iter().enumerate() {
        let timeout_ms = if reads < MAX_NETWORK_READS {
            time_left(NETWORK_READ_TIMEOUT_MS)?
        } else {
            None
        };
        let entry = match timeout_ms {
            Some(timeout_ms) => {
                let options = GetOptions::network().with_timeout_ms(timeout_ms);
                known.then(read_linked(&entry_hash, from, options))
            }
            None => known,
        };
        read.push((entry_hash, entry));
    }

    let settled = linked.settle(read);
    for (entry_hash, why) in settled.withheld {
        warn!("entry {entry_hash} on {from} withheld: {why}");
    }
    let attestations = settled.reported.into_iter().map(|row| {
        let content = row.content;
        ProvenAttestation {
            cid: row.entry.to_string(),
            content_id: content.id,
            attestation_kind: content.content_type,
            issuer_cid: row.issuer,
            title: content.title,
            description: content.description,
            metadata_json: content.metadata_json,
            issued_seq: row.seq,
            withdrawn: row.withdrawn,
            newer_unread: row.newer_unread,
        }
    });
    Ok(ProvenAttestations {
        attestations: attestations.collect(),
        unproven: u32::try_from(settled.unproven).unwrap_or(u32::MAX),
    })
}

/// The links from one base to its attestations, each with the deletes of it. A
/// deleted link is kept, so that the author of the delete can be checked.
fn links_from(
    from: LinkedFrom<'_>,
) -> ExternResult<Vec<(SignedActionHashed, Vec<SignedActionHashed>)>> {
    let (anchor, link_type) = from.anchor();
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, link_type)?;
    // The host function behind `get_links_details`, which takes no timeout.
    let options = GetOptions::network().with_timeout_ms(u64::from(LINKS_READ_TIMEOUT_MS));
    let input = GetLinksInput::from_query(query, options);
    let found = HDK.with(|hdk| hdk.borrow().get_links_details(vec![input]))?;
    found.into_iter().next().map(Into::into).ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "the links to the attestations were not returned".into()
        ))
    })
}

/// One link from a subject or a governance action to an entry.
struct AttestationLink {
    entry_hash: EntryHash,
    create: SignedActionHashed,
    deletes: Vec<SignedActionHashed>,
}

impl AttestationLink {
    /// `None` when the target is not an entry.
    fn new(create: SignedActionHashed, deletes: Vec<SignedActionHashed>) -> Option<Self> {
        let ActionData::CreateLink(link) = &create.action().data else {
            return None;
        };
        let entry_hash = link.target_address.clone().into_entry_hash()?;
        Some(Self {
            entry_hash,
            create,
            deletes,
        })
    }

    fn author(&self) -> String {
        self.create.action().author().to_string()
    }

    fn seq(&self) -> u32 {
        self.create.action().action_seq()
    }

    /// Its state, from its signature and its author's deletes. `None` when the agent it
    /// names did not sign it.
    fn state(&self) -> Option<ActState> {
        let author = self.create.action().author();
        let deletes = self.deletes.iter();
        let deletes = deletes.filter(|delete| delete.action().author() == author);
        act_state(check_signature(&self.create), deletes.map(check_signature))
    }
}

/// Reads a linked entry and logs a read that fails.
fn read_linked(
    entry_hash: &EntryHash,
    from: LinkedFrom<'_>,
    options: GetOptions,
) -> EntryRead<Content> {
    let answer = try_read_linked(entry_hash, from, options);
    if let Err(error) = &answer {
        warn!("entry {entry_hash} on {from} not read: {error}");
    }
    EntryRead::of(answer)
}

/// Reads a linked entry and the create actions by the issuer it names.
fn try_read_linked(
    entry_hash: &EntryHash,
    from: LinkedFrom<'_>,
    options: GetOptions,
) -> ExternResult<EntryRead<Content>> {
    // `get` returns one record. The details list every accepted action that wrote
    // the entry, by any agent.
    let Some(Details::Entry(details)) = get_details(entry_hash.clone(), options)? else {
        return Ok(EntryRead::NotFound);
    };
    if let Entry::App(bytes) | Entry::CounterSign(_, bytes) = &details.entry {
        if bytes.bytes().len() > MAX_ENTRY_BYTES {
            return Ok(EntryRead::TooLarge);
        }
    }
    let Ok(content) = Content::try_from(&details.entry) else {
        return Ok(EntryRead::Unrelated);
    };
    let metadata: serde_json::Value =
        serde_json::from_str(&content.metadata_json).unwrap_or_default();
    if !from.is_named_by(&content.content_type, &metadata) {
        return Ok(EntryRead::Unrelated);
    }
    let issuer = content.author_id.clone().unwrap_or_default();
    if issuer.is_empty() {
        return Ok(EntryRead::Unrelated);
    }
    Ok(EntryRead::Attestation {
        creates: creates_by(&issuer, &details),
        issuer,
        content,
    })
}

/// The create actions of an entry by `issuer`, the `author_id` it names.
fn creates_by(issuer: &str, details: &EntryDetails) -> Vec<Act> {
    // Only an action by the named issuer can prove or withdraw anything, so only
    // those are picked, and only what is picked has its signature checked.
    let by_issuer = |action: &&SignedActionHashed| {
        is_named(Some(issuer), &action.action().author().to_string())
    };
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
    let checked = picked.into_iter().filter_map(|(create, deletes)| {
        let deletes = deletes.into_iter().map(check_signature);
        let state = act_state(check_signature(create), deletes)?;
        Some(Act {
            seq: create.action().action_seq(),
            state,
        })
    });
    let left_out = left_out.into_iter().map(|seq| Act {
        seq,
        state: ActState::Open,
    });
    checked.chain(left_out).collect()
}

/// The oldest action by `issuer` that created the entry of `details`.
fn first_create<'a>(issuer: &str, details: &'a EntryDetails) -> Option<&'a ActionHash> {
    let creates = details.actions.iter().filter(|action| {
        matches!(action.action().data, ActionData::Create(_))
            && action.action().author().to_string() == issuer
    });
    let first = creates.min_by_key(|action| action.action().action_seq());
    first.map(|action| action.as_hash())
}

/// The author that `content` names, when that agent created the entry of `details` and
/// did not delete it.
pub(crate) fn proven_author(details: &EntryDetails, content: &Content) -> Option<String> {
    let named = content.author_id.as_deref()?;
    created_by(named, details).then(|| named.to_string())
}

/// Whether `issuer`, the `author_id` an entry names, created it and did not delete it.
fn created_by(issuer: &str, details: &EntryDetails) -> bool {
    creates_by(issuer, details)
        .iter()
        .any(|create| create.state == ActState::Stands)
}

/// Whether the author an action names signed it. An `Err` that reaches this function is
/// `Unavailable`. The host may instead end the whole call when its check fails, and then
/// there is no count.
fn check_signature(action: &SignedActionHashed) -> SignatureCheck {
    let checked = verify_signature(
        action.action().author().clone(),
        action.signature().clone(),
        action.action(),
    );
    if let Err(error) = &checked {
        warn!("signature on {} not checked: {error}", action.as_hash());
    }
    SignatureCheck::of(&checked)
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

    if !created_by(&original_issuer, &details) {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "the attestation names this agent, but this agent did not issue it".into()
        )));
    }

    let metadata: serde_json::Value = serde_json::from_str(&original_content.metadata_json)
        .map_err(|e| wasm_error!(WasmErrorInner::Guest(format!("decode metadata: {e}"))))?;
    let text = |field: &str| metadata[field].as_str().unwrap_or_default().to_string();

    let revoked_at = format!("{:?}", sys_time()?);
    let mut revocation = serde_json::json!({
        "reason": input.reason,
        "revoked_at": revoked_at,
        "supersedes_cid": input.attestation_cid,
    });
    if original_content.content_type == graduation::KIND {
        let created = first_create(&issuer_cid, &details);
        let (action, decision) = graduation::revoked(&metadata, created)?;
        revocation["supersedes_action"] = action.into();
        revocation["decision_cid"] = decision.into();
    }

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
        // It is linked from the action too, so that a revoked vote stops standing there.
        parent_governance_action_cid: metadata["parent_governance_action_cid"]
            .as_str()
            .map(str::to_string),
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
