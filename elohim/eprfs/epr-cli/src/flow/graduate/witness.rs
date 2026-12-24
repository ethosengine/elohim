//! From a proposed decision to one witness's signature over its bytes, or to why there is none:
//! the contract's §5, and what §4 marks as the witness's to check.
//!
//! The witness trusts nothing the actor concluded. They make the same judgement with their own
//! readers, at the heads the bundle names or later ones, and compare the bytes. A signature confers
//! nothing until it is minted.

use std::collections::BTreeSet;

use elohim_epr::Reach;
use eprfs_core::{AdoptedHead, BlobCid, DerivationKey, MethodDescriptor};
use serde::Serialize;

use super::evidence::{
    Actor, Declaration, Evidence, EvidenceReader, GraduationPolicy, IdentityReader, Membership,
    Reading, ResultRecord, Sought, SourceHead, WitnessPolicy,
};
use super::frame::{encode, Bundle, Decision};
use super::propose::{judge, Judged, Moment};
use super::refusal::{Code, Halt, Judgement, Short};
use super::request::{ActionHash, AgentKey, Request};

/// How far ahead of the witness's own clock a decision's reading may lie.
const CLOCK_TOLERANCE_SECS: u64 = 120;
/// From how many of the space's sources the bundle can be fetched before anyone signs.
const MIN_BUNDLE_SOURCES: usize = 2;

/// What a witness reads besides the evidence.
pub trait WitnessReader: EvidenceReader {
    /// The bytes of the decision at `cid`, as they were proposed.
    fn decision(&self, cid: &BlobCid) -> Reading<Vec<u8>>;
    /// The bytes of the bundle at `cid`, and where they were found.
    fn bundle(&self, cid: &BlobCid) -> Reading<HeldBundle>;
    /// The registered claim behind the agent key `author`.
    fn claim_of(&self, author: &AgentKey) -> Reading<Actor>;
    /// Whether a source read to `later` holds everything it held at `earlier`.
    fn includes(&self, later: &SourceHead, earlier: &SourceHead) -> Reading<bool>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldBundle {
    pub bytes: Vec<u8>,
    /// The sources that handed over exactly these bytes.
    pub sources: BTreeSet<String>,
}

/// The witness's agent key.
pub trait WitnessKey {
    fn agent(&self) -> &AgentKey;
    /// The plain Ed25519 signature over `bytes`: the network's validator checks it with the agent
    /// key and these bytes alone.
    fn sign(&self, bytes: &[u8]) -> Result<[u8; 64], String>;
}

/// One witness's signature over one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub decision: BlobCid,
    pub signer: AgentKey,
    pub signature: [u8; 64],
}

/// Read everything again, and sign the decision at `cid` when it is what this reading leads to.
/// `now` is in whole seconds since 1970, UTC.
pub fn witness(
    cid: &BlobCid,
    evidence: &dyn WitnessReader,
    identities: &dyn IdentityReader,
    key: &dyn WitnessKey,
    now: u64,
) -> Result<Statement, Halt> {
    let mut judged = Judgement::default();
    let bytes = judged.whole(evidence.decision(cid))?;
    let decision = at_address(cid, &bytes, "the decision")
        .and_then(|()| Decision::decode(&bytes).map_err(|why| Short::new("the decision", why)))
        .map_err(Halt::Unmeasured)?;
    judge_time(&decision, now, &mut judged);
    let signer = key.agent();
    if *signer == decision.author_agent {
        let at = format!("{signer} is the decision's own author");
        judged.refuse(Code::WitnessIneligible, at, None);
    }
    judged.settle(None)?;

    let held = judged.whole(evidence.bundle(&decision.bundle_cid))?;
    let theirs = at_address(&decision.bundle_cid, &held.bytes, "the bundle")
        .and_then(|()| Bundle::decode(&held.bytes).map_err(|why| Short::new("the bundle", why)))
        .map_err(Halt::Unmeasured)?;

    let own = OwnReading {
        reader: evidence,
        author: &decision.author_agent,
        heads: &theirs.sources,
    };
    let salt = <[u8; 32]>::try_from(theirs.salt.0.as_slice());
    let salt = salt.map_err(|_| {
        let at = "the bundle's salt is not 32 bytes";
        judged.stop(Code::DecisionMismatch, at, None)
    })?;
    let moment = Moment {
        read_at: decision.read_at,
        salt,
    };
    let request = decision.request().map_err(Halt::fault)?;
    let found = judge(&request, &own, identities, &moment)?;
    compare(&decision, &bytes, &theirs, &held.bytes, &found, &mut judged)?;
    judge_seats(signer, &found, &mut judged);
    judged.settle(None)?;

    let listed = found.proposal.bundle.sources.iter();
    let holding = listed.filter(|head| held.sources.contains(&head.source));
    let holding = holding.count();
    if holding < MIN_BUNDLE_SOURCES {
        return Err(Halt::Unmeasured(Short::new(
            "the bundle",
            format!("{holding} of the space's sources hold it, {MIN_BUNDLE_SOURCES} are asked"),
        )));
    }

    let signature = key.sign(&bytes).map_err(Halt::fault)?;
    if !signer.signed(&bytes, &signature) {
        let why = format!("the signature that was made is not {signer}'s over the decision");
        return Err(Halt::fault(why));
    }
    Ok(Statement {
        decision: cid.clone(),
        signer: signer.clone(),
        signature,
    })
}

fn at_address(cid: &BlobCid, bytes: &[u8], what: &str) -> Result<(), Short> {
    let is_it = cid.verifies(bytes);
    let why = || Short::new(what, format!("the bytes found are not {cid}"));
    is_it.then_some(()).ok_or_else(why)
}

/// Row 20, as far as the witness's own clock shows it.
fn judge_time(decision: &Decision, now: u64, judged: &mut Judgement) {
    let Decision {
        read_at, mint_by, ..
    } = decision;
    let cure = Some("the actor proposes again");
    if *read_at > now.saturating_add(CLOCK_TOLERANCE_SECS) {
        let at = format!("it was read at {read_at} and it is {now} here");
        judged.refuse(Code::DecisionStale, at, cure);
    }
    if *mint_by < now {
        let at = format!("it had to be minted by {mint_by} and it is {now}");
        judged.refuse(Code::DecisionStale, at, cure);
    }
}

/// Row 15, and whether the decision is the one this reading leads to.
fn compare(
    decision: &Decision,
    bytes: &[u8],
    theirs: &Bundle,
    their_bytes: &[u8],
    found: &Judged,
    judged: &mut Judgement,
) -> Result<(), Halt> {
    let own = &found.proposal;
    if own.bundle_bytes != their_bytes {
        let differences = own.bundle.differences(theirs).map_err(Halt::fault)?;
        let omitted: Vec<String> = differences
            .iter()
            .filter(|one| one.only_here > 0)
            .map(|one| format!("{} of its {}", one.only_here, one.list))
            .collect();
        if omitted.is_empty() {
            let at = "the bundle holds what this reading did not find";
            judged.refuse(Code::DecisionMismatch, at, None);
        } else {
            judged.refuse(
                Code::EvidenceOmitted,
                format!(
                    "the bundle lacks what this reading holds: {}",
                    omitted.join(", ")
                ),
                Some("the actor proposes again"),
            );
        }
    } else if own.decision_bytes != bytes {
        let fields = own.decision.differs(decision).map_err(Halt::fault)?;
        let at = format!("this reading leads to another {}", fields.join(", "));
        judged.refuse(Code::DecisionMismatch, at, None);
    }
    Ok(())
}

/// Row 17: this witness holds a seat, and nobody who holds one is on the actor's or builder's side.
fn judge_seats(signer: &AgentKey, found: &Judged, judged: &mut Judgement) {
    if !found.policy.seats.iter().flatten().any(|key| key == signer) {
        let at = format!("{signer} holds no seat");
        judged.refuse(Code::WitnessIneligible, at, None);
    }
    for (group, seat) in &found.seats {
        if found.sides.contains(group) {
            judged.refuse(
                Code::WitnessIneligible,
                format!("seat {seat} is on the actor's or the builder's side"),
                Some("a steward who shares no group with a seat proposes"),
            );
        }
    }
}

/// The witness's reader, answering for the decision's author, and at the heads the bundle names
/// once it is shown that its own heads include those.
struct OwnReading<'a> {
    reader: &'a dyn WitnessReader,
    author: &'a AgentKey,
    heads: &'a [SourceHead],
}

impl OwnReading<'_> {
    fn at_their_heads(&self, mut evidence: Evidence) -> Result<Evidence, Short> {
        for own in &mut evidence.heads {
            // A source the bundle does not name stays, and shows as a difference.
            let Some(theirs) = self.heads.iter().find(|one| one.source == own.source) else {
                continue;
            };
            if !self.reader.includes(own, theirs).whole()? {
                let why = format!(
                    "this reading ends before {}, which the bundle names",
                    theirs.head
                );
                return Err(Short::new(own.source.as_str(), why));
            }
            own.head.clone_from(&theirs.head);
        }
        Ok(evidence)
    }
}

impl EvidenceReader for OwnReading<'_> {
    fn actor(&self) -> Reading<Actor> {
        self.reader.claim_of(self.author)
    }

    fn result(&self, action: &ActionHash) -> Reading<Sought<ResultRecord>> {
        self.reader.result(action)
    }

    fn declaration(&self, action: &ActionHash) -> Reading<Sought<Declaration>> {
        self.reader.declaration(action)
    }

    fn graduation_policy(&self, action: &ActionHash) -> Reading<Sought<GraduationPolicy>> {
        self.reader.graduation_policy(action)
    }

    fn witness_policy(&self, action: &ActionHash) -> Reading<Sought<WitnessPolicy>> {
        self.reader.witness_policy(action)
    }

    fn live_graduations(&self, request: &Request) -> Reading<Vec<Reach>> {
        self.reader.live_graduations(request)
    }

    fn stewards(&self, space: &ActionHash) -> Reading<BTreeSet<ActionHash>> {
        self.reader.stewards(space)
    }

    fn method(&self, method: &BlobCid) -> Reading<Sought<MethodDescriptor>> {
        self.reader.method(method)
    }

    fn evidence(&self, sources: &[String], derivation: &DerivationKey) -> Reading<Evidence> {
        let read = self.reader.evidence(sources, derivation).whole();
        match read.and_then(|evidence| self.at_their_heads(evidence)) {
            Ok(evidence) => Reading::Whole(evidence),
            Err(short) => Reading::Short(short),
        }
    }

    fn membership(&self, space: &ActionHash, member: &ActionHash) -> Reading<Membership> {
        self.reader.membership(space, member)
    }

    fn adopted_head(&self, channel: &str) -> Reading<Option<AdoptedHead>> {
        self.reader.adopted_head(channel)
    }
}

/// One list of two bundles, and how many of its items only the first holds.
pub(super) struct Difference {
    pub(super) list: &'static str,
    pub(super) only_here: usize,
}

impl Bundle {
    /// The lists in which this bundle and `other` differ.
    fn differences(&self, other: &Self) -> Result<Vec<Difference>, String> {
        fn compare<T: Serialize>(
            list: &'static str,
            here: &[T],
            there: &[T],
        ) -> Result<Option<Difference>, String> {
            let bytes = |items: &[T]| -> Result<BTreeSet<Vec<u8>>, String> {
                items.iter().map(|item| Ok(encode(item)?.1)).collect()
            };
            let (here, there) = (bytes(here)?, bytes(there)?);
            let only_here = here.difference(&there).count();
            Ok((here != there).then_some(Difference { list, only_here }))
        }
        // `counted`, `uncounted`, `observed_k` and the draft follow from these.
        let lists = [
            compare("source heads", &self.sources, &other.sources),
            compare("records", &self.candidate_records, &other.candidate_records),
            compare(
                "dependency records",
                &self.dependency_records,
                &other.dependency_records,
            ),
            compare("contests", &self.contests, &other.contests),
            compare("grants", &self.grants, &other.grants),
            compare("closure objects", &self.closure, &other.closure),
            compare("checks", &self.checks, &other.checks),
            compare("keys", &self.keys, &other.keys),
            compare("identities", &self.identities, &other.identities),
        ];
        lists.into_iter().filter_map(Result::transpose).collect()
    }
}
