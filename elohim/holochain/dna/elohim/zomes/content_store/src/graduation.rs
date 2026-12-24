//! `graduate_derivation`: the coordinator's part of a graduation, one `attestation:derivation`
//! entry that widens the reach of one output of one derivation.
//!
//! Contract: `genesis/docs/superpowers/specs/2026-12-23-graduation-verb-and-derivation-kind-contract.md`,
//! §2 (the function), §4 (rows marked C) and §6 (the entry). What a coordinator checks here protects
//! an honest author from writing an entry that nobody accepts. What protects a reader is the same
//! check in the integrity zome, which comes with the kind itself.
//!
//! Nothing can be graduated today. No network's rules protect the records that say whose a key is,
//! this DNA does not know the kind, and how a space's policies are stored is not decided.

use std::collections::HashSet;
use std::fmt::Display;
use std::str::FromStr;

use content_store_integrity::{Content, EntryTypes, ATTESTATION_KINDS};
use hdk::prelude::*;

use crate::attestation::{self, AttestationOutput, IssueAttestationInput, ProvenAttestations};

/// The kind that only [`graduate_derivation`] issues.
pub(crate) const KIND: &str = "attestation:derivation";

/// The contract's one switch (§8). It stays off until the steward turns it on.
const ACTIVATED: bool = false;

/// The reaches, from the narrowest to the widest.
const REACHES: [&str; 8] = [
    "private",
    "self",
    "intimate",
    "trusted",
    "familiar",
    "community",
    "public",
    "commons",
];
/// The place in [`REACHES`] of the narrowest reach a graduation gives.
const NARROWEST_TARGET: usize = 3;

const MAX_DECISION_TEXT: usize = 8192;
const MAX_SIGNATURES: usize = 64;

/// A refusal of the contract's §4: its code, and what is at fault.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) code: &'static str,
    pub(crate) at: String,
}

impl Refusal {
    fn new(code: &'static str, at: impl Into<String>) -> Self {
        Self {
            code,
            at: at.into(),
        }
    }
}

impl From<Refusal> for WasmError {
    fn from(refusal: Refusal) -> Self {
        let Refusal { code, at } = refusal;
        wasm_error!(WasmErrorInner::Guest(format!("{code}: {at}")))
    }
}

/// A decision as its witnesses signed it, with their signatures.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GraduateDerivationInput {
    /// Base64 of the signed bytes.
    pub decision: String,
    pub signatures: Vec<SignerSignature>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignerSignature {
    pub signer: String,
    /// Base64 of 64 bytes.
    pub signature: String,
}

/// The fields of a decision that this zome uses.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Decision {
    pub(crate) author_agent: AgentPubKey,
    pub(crate) output_cid: String,
    pub(crate) result_action: ActionHash,
    pub(crate) space_action: ActionHash,
    pub(crate) witness_policy_action: ActionHash,
    /// Its place in [`REACHES`].
    pub(crate) target_reach: usize,
    read_at: u64,
    mint_by: u64,
}

impl Decision {
    /// Read a decision from its canonical DAG-CBOR bytes: every field of epoch 1, in canonical
    /// order, and nothing else.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut frame = Frame(bytes);
        frame.map(16)?;
        if frame.number("epoch")? != 1 {
            return Err("its epoch is not 1".to_string());
        }
        let mint_by = frame.number("mint_by")?;
        let read_at = frame.number("read_at")?;
        frame.cid("input_cid")?;
        frame.cid("bundle_cid")?;
        let form = frame.text("input_form")?;
        if !["projected", "raw"].contains(&form) {
            return Err("`input_form` is neither projected nor raw".to_string());
        }
        frame.cid("method_cid")?;
        let output_cid = frame.cid("output_cid")?.to_string();
        let required_k = frame.number("required_k")?;
        if required_k == 0 || required_k > u64::from(u32::MAX) {
            return Err("`required_k` is out of its bounds".to_string());
        }
        let author_agent = agent_key(frame.text("author_agent")?).ok_or("`author_agent`")?;
        let space_action = frame.action("space_action")?;
        let target = frame.text("target_reach")?;
        let target_reach = REACHES.iter().position(|reach| *reach == target);
        let result_action = frame.action("result_action")?;
        frame.action("declaration_action")?;
        let witness_policy_action = frame.action("witness_policy_action")?;
        frame.action("graduation_policy_action")?;
        if !frame.0.is_empty() {
            return Err("something follows it".to_string());
        }
        Ok(Self {
            author_agent,
            output_cid,
            result_action,
            space_action,
            witness_policy_action,
            target_reach: target_reach.ok_or("`target_reach` is not a reach")?,
            read_at,
            mint_by,
        })
    }
}

/// What is left to read of a canonical DAG-CBOR map with text keys.
struct Frame<'a>(&'a [u8]);

impl<'a> Frame<'a> {
    /// One head of `major` type: its argument, in the shortest form only.
    fn head(&mut self, major: u8) -> Result<u64, String> {
        let malformed = || "it is not canonical DAG-CBOR".to_string();
        let (first, rest) = self.0.split_first().ok_or_else(malformed)?;
        if first >> 5 != major {
            return Err(malformed());
        }
        let info = first & 0x1f;
        let (size, least) = match info {
            0..=23 => {
                self.0 = rest;
                return Ok(u64::from(info));
            }
            24 => (1, 24),
            25 => (2, 1 << 8),
            26 => (4, 1 << 16),
            27 => (8, 1 << 32),
            _ => return Err(malformed()),
        };
        let argument = rest.get(..size).ok_or_else(malformed)?;
        let argument = argument
            .iter()
            .fold(0u64, |value, byte| (value << 8) | u64::from(*byte));
        self.0 = &rest[size..];
        (argument >= least)
            .then_some(argument)
            .ok_or_else(malformed)
    }

    fn map(&mut self, entries: u64) -> Result<(), String> {
        match self.head(5)? {
            found if found == entries => Ok(()),
            found => Err(format!("it has {found} fields and not {entries}")),
        }
    }

    fn string(&mut self) -> Result<&'a str, String> {
        let size = self.head(3)?;
        let taken = usize::try_from(size)
            .ok()
            .and_then(|size| self.0.split_at_checked(size));
        let (text, rest) = taken.ok_or("it ends early")?;
        self.0 = rest;
        std::str::from_utf8(text).map_err(|error| error.to_string())
    }

    fn key(&mut self, name: &str) -> Result<(), String> {
        match self.string()? {
            found if found == name => Ok(()),
            found => Err(format!("it has `{found}` where `{name}` belongs")),
        }
    }

    fn number(&mut self, name: &str) -> Result<u64, String> {
        self.key(name)?;
        self.head(0)
    }

    fn text(&mut self, name: &str) -> Result<&'a str, String> {
        self.key(name)?;
        self.string()
    }

    /// The one spelling of a CIDv1. Whether it is the right one is the witnesses' answer.
    fn cid(&mut self, name: &str) -> Result<&'a str, String> {
        let text = self.text(name)?;
        is_cid(text)
            .then_some(text)
            .ok_or_else(|| format!("`{name}` is not a CID"))
    }

    fn action(&mut self, name: &str) -> Result<ActionHash, String> {
        let text = self.text(name)?;
        let found = is_printed_hash(text, "uhCkk").then(|| ActionHash::try_from(text).ok());
        found
            .flatten()
            .ok_or_else(|| format!("`{name}` is not an action hash"))
    }
}

/// Whether the CID parser reads `text` and prints it the same. Version 1 prints in base32, which
/// begins with `b`.
fn is_cid(text: &str) -> bool {
    /// The kernel names the CID type only in what it makes, so `_makes` says which one is parsed.
    fn prints_as<C: FromStr + Display>(text: &str, _makes: fn(&[u8]) -> C) -> bool {
        text.parse::<C>().is_ok_and(|cid| cid.to_string() == text)
    }
    text.starts_with('b') && prints_as(text, elohim_address::compute_record_cid)
}

/// The hash parser panics on text that does not begin with a one-byte character.
fn is_printed_hash(text: &str, kind: &str) -> bool {
    text.len() == 53 && text.is_ascii() && text.starts_with(kind)
}

/// An agent key from its one spelling: the parser checks the location at its end.
fn agent_key(text: &str) -> Option<AgentPubKey> {
    let printed = is_printed_hash(text, "uhCAk");
    printed.then(|| AgentPubKey::try_from(text).ok()).flatten()
}

/// The bytes of padded standard base64, from their one spelling.
fn from_base64(text: &str) -> Option<Vec<u8>> {
    let sextet = |byte: u8| match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let digits = text.trim_end_matches('=');
    let padding = text.len() - digits.len();
    if text.len() % 4 != 0 || padding > 2 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    for group in digits.as_bytes().chunks(4) {
        let mut bits = 0u32;
        for byte in group {
            bits = (bits << 6) | u32::from(sextet(*byte)?);
        }
        let whole = group.len() * 6 / 8;
        let spare = group.len() * 6 % 8;
        if bits & ((1 << spare) - 1) != 0 {
            return None;
        }
        bytes.extend_from_slice(&(bits >> spare).to_be_bytes()[4 - whole..]);
    }
    Some(bytes)
}

/// The CID of a decision's bytes, which names the decision in a revocation.
fn decision_cid(bytes: &[u8]) -> String {
    elohim_address::compute_record_cid(bytes).to_string()
}

/// An input that was read: row 1.
#[derive(Debug)]
struct Signed {
    bytes: Vec<u8>,
    decision: Decision,
    signatures: Vec<(AgentPubKey, [u8; 64])>,
}

impl Signed {
    fn read(input: &GraduateDerivationInput) -> Result<Self, Refusal> {
        let malformed = |at: String| Refusal::new("malformed-input", at);
        let GraduateDerivationInput {
            decision,
            signatures,
        } = input;
        let bytes = Some(decision)
            .filter(|text| text.len() <= MAX_DECISION_TEXT)
            .and_then(|text| from_base64(text))
            .ok_or_else(|| malformed("`decision` is not base64 of at most 8192".into()))?;
        let read = Decision::decode(&bytes).map_err(|why| malformed(format!("decision: {why}")))?;
        if !(1..=MAX_SIGNATURES).contains(&signatures.len()) {
            let count = signatures.len();
            return Err(malformed(format!("{count} signatures, 1 to 64 are read")));
        }
        if !signatures.is_sorted_by(|a, b| a.signer < b.signer) {
            let at = "the signatures are not in the order of their signers, each once";
            return Err(malformed(at.into()));
        }
        let signatures = signatures.iter().map(|one| {
            let signature = from_base64(&one.signature).and_then(|raw| raw.try_into().ok());
            agent_key(&one.signer)
                .zip(signature)
                .ok_or_else(|| malformed(format!("the signature of `{}`", one.signer)))
        });
        Ok(Self {
            decision: read,
            signatures: signatures.collect::<Result<_, _>>()?,
            bytes,
        })
    }

    /// The first signer whose signature is not over this decision. A check that fails says nothing
    /// about the signature, so then nobody can say.
    fn not_signed_by(&self, verifies: &Verifies) -> Result<Option<&AgentPubKey>, Refusal> {
        for (signer, raw) in &self.signatures {
            let checked = verifies(signer, raw, &self.bytes);
            let at = format!("the signature of {signer} could not be checked");
            if !checked.map_err(|_| Refusal::new("unmeasured", at))? {
                return Ok(Some(signer));
            }
        }
        Ok(None)
    }
}

/// Whether a signature is by a key and over some bytes. The host answers; an error is no answer.
type Verifies<'a> = dyn Fn(&AgentPubKey, &[u8; 64], &[u8]) -> ExternResult<bool> + 'a;

/// The witness policy that a decision names.
struct WitnessPolicy {
    space: ActionHash,
    /// Each seat's keys.
    seats: Vec<Vec<AgentPubKey>>,
    quorum: u32,
    max_age_secs: u64,
}

/// Rows 4, 5 and 16 to 20, as far as public records and the entry itself show them. `reach` reads
/// what the result has already, as a place in [`REACHES`], and `now` is in seconds since 1970.
fn check(
    signed: &Signed,
    author: &AgentPubKey,
    policy: &WitnessPolicy,
    reach: impl FnOnce() -> Result<usize, Refusal>,
    now: u64,
    verifies: &Verifies,
) -> Result<(), Refusal> {
    let decision = &signed.decision;
    let seats = policy.seats.len();
    let quorum = policy.quorum as usize;
    if policy.space != decision.space_action {
        let at = "the witness policy is another space's";
        return Err(Refusal::new("policy-invalid", at));
    }
    if quorum > MAX_SIGNATURES || quorum > seats {
        let at = format!("the witness policy asks {quorum} of {seats} seats");
        return Err(Refusal::new("policy-invalid", at));
    }
    let target = decision.target_reach;
    if target < NARROWEST_TARGET {
        let at = format!("`{}` is no reach that a graduation gives", REACHES[target]);
        return Err(Refusal::new("no-wider-reach", at));
    }
    let reach = reach()?;
    if target <= reach {
        let at = format!(
            "the result already reaches `{}`, and `{}` is not wider",
            REACHES[reach], REACHES[target]
        );
        return Err(Refusal::new("no-wider-reach", at));
    }
    let mut keys = HashSet::new();
    if quorum * 2 <= seats || !policy.seats.iter().flatten().all(|key| keys.insert(key)) {
        let at =
            format!("{quorum} of {seats} seats is not a majority of seats with their own keys");
        return Err(Refusal::new("witness-policy-weak", at));
    }
    let mut signing = HashSet::new();
    for (signer, _) in &signed.signatures {
        let seat = policy.seats.iter().position(|keys| keys.contains(signer));
        match seat.filter(|_| *signer != decision.author_agent) {
            Some(seat) => signing.insert(seat),
            None => {
                let at = format!("{signer} holds no seat or is the author");
                return Err(Refusal::new("witness-ineligible", at));
            }
        };
    }
    if signing.len() < quorum {
        let at = format!("{} seats signed, {quorum} are asked", signing.len());
        return Err(Refusal::new("witness-quorum-unmet", at));
    }
    let mismatch = |at: String| Refusal::new("decision-mismatch", at);
    if let Some(signer) = signed.not_signed_by(verifies)? {
        return Err(mismatch(format!("{signer} signed something else")));
    }
    if decision.author_agent != *author {
        return Err(mismatch(format!("{author} is not the author it names")));
    }
    if decision.read_at.checked_add(policy.max_age_secs) != Some(decision.mint_by) {
        let at = "its time to mint is not the witness policy's age limit after its reading";
        return Err(mismatch(at.into()));
    }
    if !(decision.read_at..=decision.mint_by).contains(&now) {
        let Decision {
            read_at, mint_by, ..
        } = decision;
        let at = format!("it is {now}, and it can be minted from {read_at} to {mint_by}");
        return Err(Refusal::new("decision-stale", at));
    }
    Ok(())
}

/// The widest reach that live graduations give the result of `asked`, or `private`, among the
/// attestations about its output. A graduation lives until its author revokes its decision. A
/// delete ends nothing (§6), so a withdrawn graduation still counts.
///
/// One that is missing here, or whose end is, could change the answer either way. So the answer is
/// `unmeasured` when an entry about the output was not proven, or when an issuer has a later act
/// that was not read, of whatever kind this conductor holds from them.
fn given_reach(
    about: &ProvenAttestations,
    asked: &Decision,
    verifies: &Verifies,
) -> Result<usize, Refusal> {
    let rows = &about.attestations;
    let unread = rows.iter().filter(|row| row.newer_unread).count();
    if about.unproven > 0 || unread > 0 {
        let at = format!(
            "{} entries about {} are not proven, and {unread} have a later act that was not read",
            about.unproven, asked.output_cid
        );
        return Err(Refusal::new("unmeasured", at));
    }
    let mut given = Vec::new();
    let mut revoked = HashSet::new();
    for row in rows.iter().filter(|row| row.attestation_kind == KIND) {
        let metadata: serde_json::Value =
            serde_json::from_str(&row.metadata_json).unwrap_or_default();
        let revocation = &metadata["revocation"];
        if !revocation.is_null() {
            revoked.extend(ended_by(revocation).map(|decision| (&row.issuer_cid, decision)));
            continue;
        }
        let Some(signed) = signed_in(&metadata) else {
            continue;
        };
        let decision = &signed.decision;
        let is_asked = decision.result_action == asked.result_action
            && decision.output_cid == asked.output_cid
            && decision.author_agent.to_string() == row.issuer_cid;
        if is_asked && signed.not_signed_by(verifies)?.is_none() {
            let named = (&row.issuer_cid, decision_cid(&signed.bytes));
            given.push((named, decision.target_reach));
        }
    }
    let live = given.iter().filter(|(named, _)| !revoked.contains(named));
    Ok(live.map(|(_, reach)| *reach).max().unwrap_or_default())
}

/// The decision that `revocation` ends, if it names all three: an entry, the action that created it
/// and its decision. That they belong together is the integrity zome's check.
fn ended_by(revocation: &serde_json::Value) -> Option<String> {
    let named = |field: &str| revocation[field].as_str();
    let entry = named("supersedes_cid").filter(|text| is_printed_hash(text, "uhCEk"))?;
    let action = named("supersedes_action").filter(|text| is_printed_hash(text, "uhCkk"))?;
    let hashes = EntryHash::try_from(entry).is_ok() && ActionHash::try_from(action).is_ok();
    let decision = named("decision_cid").filter(|text| hashes && is_cid(text));
    decision.map(str::to_string)
}

/// The signed decision that a graduation's metadata carries, read as an input is, and for a reach
/// that a graduation gives. Whether the signatures verify is asked apart.
fn signed_in(metadata: &serde_json::Value) -> Option<Signed> {
    let metric = metadata["evidence_json"]["summary_metric"].clone();
    let input: GraduateDerivationInput = serde_json::from_value(metric).ok()?;
    let signed = Signed::read(&input).ok()?;
    (signed.decision.target_reach >= NARROWEST_TARGET).then_some(signed)
}

/// Row 21, issued: [`graduate_derivation`] is the one door for this kind.
pub(crate) fn not_issued_here(kind: &str) -> Result<(), Refusal> {
    let at = "only graduate_derivation issues attestation:derivation";
    (kind != KIND)
        .then_some(())
        .ok_or_else(|| Refusal::new("wrong-door", at))
}

/// Row 21, updated: neither an entry of this kind nor another entry into it.
fn not_updated(kind: &str, into: Option<&str>) -> Result<(), Refusal> {
    let at = "no entry is updated that is or would be an attestation:derivation";
    (kind != KIND && into != Some(KIND))
        .then_some(())
        .ok_or_else(|| Refusal::new("wrong-door", at))
}

/// The one way a `Content` entry is updated. It is opened when the entry it replaces has been read,
/// and row 21 is asked then, before anything else is said of either version.
pub(crate) struct ContentUpdate(ActionHash);

impl ContentUpdate {
    /// `replaced` holds an entry of `kind`. `into` is the kind of the next version, where the
    /// caller may change it.
    pub(crate) fn of(
        replaced: ActionHash,
        kind: &str,
        into: Option<&str>,
    ) -> Result<Self, Refusal> {
        not_updated(kind, into)?;
        Ok(Self(replaced))
    }

    pub(crate) fn write(self, next: &Content) -> ExternResult<ActionHash> {
        update_entry(self.0, &EntryTypes::Content(next.clone()))
    }
}

/// What a fixture network says of itself in its DNA properties. They are part of the DNA hash, so no
/// other network can say it.
#[derive(Serialize, Deserialize, SerializedBytes, Debug, Default)]
struct FixtureProperties {
    #[serde(default)]
    graduation_fixture: bool,
}

/// Row 22, and whether this DNA knows the kind.
fn may_graduate(activated: bool, properties: &SerializedBytes) -> Result<(), Refusal> {
    let read: Result<Option<FixtureProperties>, _> =
        holochain_serialized_bytes::decode(properties.bytes());
    let fixture = read.ok().flatten().unwrap_or_default();
    if !activated && !fixture.graduation_fixture {
        return Err(Refusal::new(
            "not-activated",
            "no graduation counts on this network: its rules do not protect the records that say \
             whose a key is",
        ));
    }
    if !ATTESTATION_KINDS.contains(&KIND) {
        let at = format!("this network's content DNA does not know the kind {KIND}");
        return Err(Refusal::new("not-activated", at));
    }
    Ok(())
}

/// The witness policy at `action`.
///
/// The contract leaves open how a space's policies are stored and who signs them (§10). Until that
/// is decided no record can be read as one.
fn read_witness_policy(action: &ActionHash) -> Result<WitnessPolicy, Refusal> {
    let at = format!("{action} cannot be read: how a witness policy is stored is not decided");
    Err(Refusal::new("policy-invalid", at))
}

/// The reach that the result's own signed record gives it: `self` when it names none. A record that
/// was not read, or that names a reach this program does not know, is `unmeasured`; whether it is a
/// result at all is the witnesses' question.
///
/// It is read with its details, because a delete ends nothing (§6). The details also show a record
/// that the network's rules rejected, which counts as not read.
fn own_reach(action: &ActionHash) -> Result<usize, Refusal> {
    let details = get_details(action.clone(), GetOptions::network());
    let at = format!("the record of {action} or its reach");
    reach_of(details.ok().flatten()).ok_or_else(|| Refusal::new("unmeasured", at))
}

fn reach_of(details: Option<Details>) -> Option<usize> {
    let Some(Details::Record(details)) = details else {
        return None;
    };
    if details.validation_status != ValidationStatus::Valid {
        return None;
    }
    let content: Content = details.record.entry().to_app_option().ok()??;
    let reach = Some(content.reach.as_str()).filter(|reach| !reach.is_empty());
    let reach = reach.unwrap_or("self");
    REACHES.iter().position(|one| *one == reach)
}

/// Writes one graduation at the decision's target reach.
pub(crate) fn graduate_derivation(
    input: &GraduateDerivationInput,
) -> ExternResult<AttestationOutput> {
    let signed = Signed::read(input)?;
    may_graduate(ACTIVATED, &dna_info()?.modifiers.properties)?;
    let decision = &signed.decision;
    let policy = read_witness_policy(&decision.witness_policy_action)?;
    let verifies = |key: &AgentPubKey, raw: &[u8; 64], bytes: &[u8]| {
        verify_signature_raw(key.clone(), Signature(*raw), bytes.to_vec())
    };
    let reach = || -> Result<usize, Refusal> {
        let about = attestation::get_proven_attestations_for_subject(&decision.output_cid);
        let about = about.map_err(|_| {
            let at = format!("the attestations about {}", decision.output_cid);
            Refusal::new("unmeasured", at)
        })?;
        let given = given_reach(&about, decision, &verifies)?;
        Ok(given.max(own_reach(&decision.result_action)?))
    };
    let author = agent_info()?.agent_initial_pubkey;
    let now = u64::try_from(sys_time()?.as_seconds_and_nanos().0).unwrap_or_default();
    check(&signed, &author, &policy, reach, now, &verifies)?;
    attestation::issue(entry(input, decision)?, None)
}

/// The entry of §6, as the common issuer takes it.
fn entry(
    input: &GraduateDerivationInput,
    decision: &Decision,
) -> ExternResult<IssueAttestationInput> {
    let metadata = serde_json::to_value(input)
        .map_err(|error| wasm_error!(WasmErrorInner::Guest(error.to_string())))?;
    Ok(IssueAttestationInput {
        attestation_kind: KIND.to_string(),
        subject_cid: decision.output_cid.clone(),
        subject_kind: "computation".to_string(),
        title: "Graduation".to_string(),
        description: None,
        reach: REACHES[decision.target_reach].to_string(),
        metadata,
        parent_governance_action_cid: None,
        vote_value: None,
        proof_class: "witness".to_string(),
        proof_evidence: serde_json::json!({ "class": "witness" }),
        expires_at: None,
    })
}

/// What the revocation of a graduation names besides its entry hash: the action that created it, and
/// the decision it carries, so that the same decision in another entry ends too.
pub(crate) fn revoked(
    metadata: &serde_json::Value,
    created: Option<&ActionHash>,
) -> Result<(String, String), Refusal> {
    let no_graduation = || Refusal::new("malformed-input", "it is no graduation, so nothing ends");
    let Signed { bytes, .. } = signed_in(metadata).ok_or_else(no_graduation)?;
    let created = created.ok_or_else(no_graduation)?;
    Ok((created.to_string(), decision_cid(&bytes)))
}

#[cfg(test)]
mod tests;
