//! From a request to a proposal, or to why there is none: rows 1 to 14 and 16 of the contract's §4
//! as the native verb checks them.
//!
//! Pure over its two readers, the time and the salt it is given. It writes nothing; keeping a
//! proposal is the caller's.

use std::collections::{BTreeMap, BTreeSet};

use elohim_epr::Reach;
use elohim_epr_rea::standing::{
    count, CountRefusal, Principal, Resolution, Signer, StandingResolver, Uncounted,
};
use eprfs_core::{AdoptedHead, BlobCid, DerivationBasis, MethodDescriptor};

use super::account::Account;
use super::evidence::{
    is_given, Actor, CheckState, ClosureCheck, Evidence, EvidenceReader, GraduationPolicy, Grant,
    IdentityReader, MemberStanding, Membership, ResultRecord, Sought, WitnessPolicy,
};
use super::frame::{
    encode, sorted, Bundle, CheckEntry, CountedEntry, Decision, InputForm, MaterialEntry, Raw,
    UncountedEntry, EPOCH, MAX_BUNDLE_BYTES,
};
use super::people::People;
use super::records::{admit, supports, Admitted, Aside, Made, SetAside};
use super::refusal::{Code, Halt, Judgement, Short};
use super::request::{ActionHash, AgentKey, Request};
use super::shown::Shown;

/// The most seats a quorum may ask (§5): the most signatures one entry carries.
pub const MAX_QUORUM: u32 = 64;

/// When the reading began, and the bundle's random salt.
#[derive(Debug, Clone)]
pub struct Moment {
    /// Whole seconds since 1970, UTC, taken before the first read.
    pub read_at: u64,
    pub salt: [u8; 32],
}

/// The two frames of one proposal, with their exact bytes and addresses.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub decision: Decision,
    pub decision_cid: BlobCid,
    pub decision_bytes: Vec<u8>,
    pub bundle: Bundle,
    pub bundle_cid: BlobCid,
    pub bundle_bytes: Vec<u8>,
    /// For the people whose records did not count.
    pub account: Account,
}

/// Judge `request` and, when nothing refuses it, build the bundle and the decision.
pub fn propose(
    request: &Request,
    evidence: &dyn EvidenceReader,
    identities: &dyn IdentityReader,
    moment: &Moment,
) -> Result<Proposal, Halt> {
    judge(request, evidence, identities, moment).map(|judged| judged.proposal)
}

/// A proposal, and what a witness asks beyond it.
pub(super) struct Judged {
    pub(super) proposal: Proposal,
    pub(super) policy: WitnessPolicy,
    /// The group of each seat's holder, with the seat's number.
    pub(super) seats: BTreeMap<ActionHash, usize>,
    /// Every group on the builder's side, and the actor's own.
    pub(super) sides: BTreeSet<ActionHash>,
}

/// The judgement the actor and each witness make, each with their own readers.
pub(super) fn judge(
    request: &Request,
    evidence: &dyn EvidenceReader,
    identities: &dyn IdentityReader,
    moment: &Moment,
) -> Result<Judged, Halt> {
    let mut judged = Judgement::default();
    let terms = Terms::read(request, evidence, moment, &mut judged)?;
    let actor = judge_request(request, evidence, &terms, &mut judged)?;
    let found = Found::read(request, evidence, &terms, &mut judged)?;
    let people = read_people(identities, &terms, &actor, &found, &judged)?;
    let mut builder = judge_people(&terms, &actor, &people, &found.evidence, &mut judged);
    let memberships = read_memberships(evidence, &terms, &actor, &people, &found, &judged)?;
    let read = Read {
        found,
        people,
        memberships,
    };
    let tally = judge_count(request, &terms, &builder, &read, &mut judged)?;
    let account = Account::of(&tally.aside, &read.people);
    judged.settle(Some(&account))?;
    builder.side.extend(builder.actor);
    Ok(Judged {
        proposal: write(request, &terms, &actor, read, tally, account, moment)?,
        policy: terms.witness,
        seats: builder.seats,
        sides: builder.side,
    })
}

/// The result and the policies its own record leads to.
struct Terms {
    result: ResultRecord,
    declaration: ActionHash,
    space: ActionHash,
    graduation_action: ActionHash,
    graduation: GraduationPolicy,
    witness_action: ActionHash,
    witness: WitnessPolicy,
    mint_by: u64,
}

impl Terms {
    /// Rows 2 to 4. Each needs the one before it, so each stops the judgement.
    fn read(
        request: &Request,
        evidence: &dyn EvidenceReader,
        moment: &Moment,
        judged: &mut Judgement,
    ) -> Result<Self, Halt> {
        if request.target_reach.openness() < Reach::Trusted.openness() {
            judged.refuse(
                Code::NoWiderReach,
                format!(
                    "`{}` is not a reach a graduation gives",
                    named(request.target_reach)
                ),
                Some("name trusted, familiar, community, public or commons"),
            );
        }

        let action = &request.result_action;
        let result = match judged.whole(evidence.result(action))? {
            Sought::Found(result) => result,
            Sought::Absent => {
                return Err(judged.stop(Code::ResultUnnamed, format!("{action} is absent"), None))
            }
            Sought::Unauthentic(why) => {
                return Err(judged.stop(Code::ResultUnnamed, format!("{action}: {why}"), None))
            }
        };
        if !is_given(&result.signed) {
            let why = "the bytes of its record were not read";
            return Err(judged.short(Short::new(action.as_str(), why)));
        }
        judge_result(request, &result, judged);
        let Some(declaration) = result.declaration.clone() else {
            return Err(judged.stop(
                Code::NoDeclaration,
                format!("{action} names no declaration"),
                Some("sign a result that names one"),
            ));
        };
        let named_there = result.artifacts.iter().any(|artifact| {
            artifact.output == request.output
                && artifact.derivation.as_ref() == Some(&request.derivation)
        });
        if !named_there {
            return Err(judged.stop(
                Code::ResultUnnamed,
                format!(
                    "no artifact of {action} has this derivation and output {}",
                    request.output
                ),
                Some("name the result that contains this output"),
            ));
        }

        let declared = match judged.whole(evidence.declaration(&declaration))? {
            Sought::Found(declared) if declared.authorized => declared,
            Sought::Found(declared) => {
                let at = format!("{declaration} is not authorized by {}", declared.space);
                return Err(judged.stop(Code::NoDeclaration, at, None));
            }
            Sought::Absent => {
                let at = format!("{declaration} is absent");
                return Err(judged.stop(Code::NoDeclaration, at, None));
            }
            Sought::Unauthentic(why) => {
                let at = format!("{declaration}: {why}");
                return Err(judged.stop(Code::NoDeclaration, at, None));
            }
        };
        let covering: Vec<_> = declared
            .covers
            .iter()
            .filter(|cover| {
                cover.artifact_class == result.artifact_class && cover.reach == request.target_reach
            })
            .collect();
        let [cover] = covering.as_slice() else {
            let at = format!(
                "{declaration} covers `{}` at `{}` {} times",
                result.artifact_class,
                named(request.target_reach),
                covering.len()
            );
            return Err(judged.stop(Code::NoDeclaration, at, None));
        };

        let space = declared.space.clone();
        let graduation_action = cover.graduation_policy.clone();
        let witness_action = cover.witness_policy.clone();
        let graduation = judged.whole(evidence.graduation_policy(&graduation_action))?;
        let graduation = held(graduation, &space, |policy| {
            (&policy.space, policy.authorized)
        })
        .and_then(|policy| {
            let sources = policy.sources.iter().collect::<BTreeSet<_>>().len();
            if policy.required_k == 0 {
                Err("it asks for no reproduction".to_string())
            } else if sources < 2 {
                Err(format!("it lists {sources} different evidence sources"))
            } else {
                Ok(policy)
            }
        })
        .map_err(|why| {
            let at = format!("graduation policy {graduation_action}: {why}");
            judged.refuse(Code::PolicyInvalid, at, None);
        });

        let witness = judged.whole(evidence.witness_policy(&witness_action))?;
        let witness = held(witness, &space, |policy| (&policy.space, policy.authorized))
            .and_then(|policy| {
                let seats = policy.seats.len();
                if policy.quorum > MAX_QUORUM {
                    Err(format!(
                        "its quorum {} is above {MAX_QUORUM}",
                        policy.quorum
                    ))
                } else if policy.quorum as usize > seats {
                    Err(format!("it asks {} of {seats} seats", policy.quorum))
                } else {
                    moment
                        .read_at
                        .checked_add(policy.max_age_secs)
                        .map(|mint_by| (policy, mint_by))
                        .ok_or_else(|| "its age limit is past the end of time".to_string())
                }
            })
            .map_err(|why| {
                let at = format!("witness policy {witness_action}: {why}");
                judged.refuse(Code::PolicyInvalid, at, None);
            });
        let (Ok(graduation), Ok((witness, mint_by))) = (graduation, witness) else {
            return Err(judged.stopped());
        };

        let seats = witness.seats.len();
        if witness.quorum as usize * 2 <= seats {
            let quorum = witness.quorum;
            let at = format!("{witness_action}: {quorum} of {seats} seats is not a majority");
            judged.refuse(Code::WitnessPolicyWeak, at, None);
        }
        Ok(Self {
            result,
            declaration,
            space,
            graduation_action,
            graduation,
            witness_action,
            witness,
            mint_by,
        })
    }
}

/// A policy that is there, is authentic, and is `space`'s own.
fn held<T>(
    found: Sought<T>,
    space: &ActionHash,
    of: impl Fn(&T) -> (&ActionHash, bool),
) -> Result<T, String> {
    let policy = match found {
        Sought::Found(policy) => policy,
        Sought::Absent => return Err("it is absent".to_string()),
        Sought::Unauthentic(why) => return Err(why),
    };
    let (own, authorized) = of(&policy);
    if own != space {
        Err(format!("it is for {own}, not for {space}"))
    } else if !authorized {
        Err(format!("{space} did not authorize it"))
    } else {
        Ok(policy)
    }
}

/// Rows 5 and 7, as far as the result's own record settles them.
fn judge_result(request: &Request, result: &ResultRecord, judged: &mut Judgement) {
    // Only an agent key can conflict. A legacy `user@host` is a label.
    let label = AgentKey::parse(&result.builder_label);
    if let Some(label) = label.filter(|label| *label != result.signer) {
        let signer = &result.signer;
        judged.refuse(
            Code::BuilderConflict,
            format!("the record names {label} and {signer} signed it"),
            None,
        );
    }
    judge_widening(request, own_reach(result), judged);
}

/// The reach the result's record gives it.
fn own_reach(result: &ResultRecord) -> Reach {
    result.reach.unwrap_or(Reach::SelfScope)
}

/// Row 5: the target is wider than `current`, or it is refused.
fn judge_widening(request: &Request, current: Reach, judged: &mut Judgement) {
    if request.target_reach.openness() <= current.openness() {
        judged.refuse(
            Code::NoWiderReach,
            format!(
                "the result already reaches `{}`; `{}` is not wider",
                named(current),
                named(request.target_reach)
            ),
            None,
        );
    }
}

/// Rows 5 and 6, as far as they need nobody's identity.
fn judge_request(
    request: &Request,
    evidence: &dyn EvidenceReader,
    terms: &Terms,
    judged: &mut Judgement,
) -> Result<Actor, Halt> {
    // Graduations only widen, so a record whose own reach settled row 5 needs no more reading.
    let own = own_reach(&terms.result);
    if request.target_reach.openness() > own.openness() {
        let live = judged.whole(evidence.live_graduations(request))?;
        let widest = live.into_iter().max_by_key(|reach| reach.openness());
        judge_widening(request, widest.unwrap_or(own), judged);
    }

    let actor = judged.whole(evidence.actor())?;
    if actor.steward.is_none() {
        judged.refuse(
            Code::NotASteward,
            format!("no steward is behind {}", actor.agent),
            Some("act from a session whose claim names a steward of the space"),
        );
    }
    let stewards = judged.whole(evidence.stewards(&terms.space))?;
    if let Some(steward) = actor.steward.as_ref().filter(|one| !stewards.contains(one)) {
        judged.refuse(
            Code::NotASteward,
            format!("{steward} is not a current steward of {}", terms.space),
            None,
        );
    }
    Ok(actor)
}

/// The evidence, read whole, and the records in it.
struct Found {
    evidence: Evidence,
    /// The candidate records, sorted and each once.
    candidates: Vec<Raw>,
    admitted: Vec<Admitted>,
    aside: Vec<Aside>,
    head: AdoptedHead,
}

/// Everything read for the count.
struct Read {
    found: Found,
    people: People,
    memberships: BTreeMap<ActionHash, Membership>,
}

impl Found {
    /// Read the evidence, and judge rows 11 to 13 on it: they need nobody's identity.
    fn read(
        request: &Request,
        reader: &dyn EvidenceReader,
        terms: &Terms,
        judged: &mut Judgement,
    ) -> Result<Self, Halt> {
        let sources = &terms.graduation.sources;
        let evidence = judged.whole(reader.evidence(sources, &request.derivation))?;
        let bytes = terms.result.signed.len() + weight(&evidence);
        if bytes > MAX_BUNDLE_BYTES {
            let why = format!("it is {bytes} bytes, above the limit of {MAX_BUNDLE_BYTES}");
            return Err(judged.short(Short::new("the evidence", why)));
        }
        read_whole(request, sources, &evidence).map_err(|short| judged.short(short))?;
        judge_dependencies(&evidence, judged);

        let method = match judged.whole(reader.method(&request.derivation.method))? {
            Sought::Found(method) if describes(&method, &request.derivation.method) => Some(method),
            Sought::Found(_) | Sought::Absent | Sought::Unauthentic(_) => None,
        };
        let candidates = evidence.records.iter().cloned().map(Raw).collect();
        let candidates = sorted(candidates).map_err(Halt::fault)?;
        let (admitted, aside) = admit(&candidates, &request.derivation, method.as_ref());
        judge_answers(request, &admitted, judged);

        let channel = &terms.result.channel;
        let head = judged.whole(reader.adopted_head(channel))?.ok_or_else(|| {
            judged.short(Short::new(
                format!("the adopted head of {channel}"),
                "no head is adopted",
            ))
        })?;
        Ok(Self {
            evidence,
            candidates,
            admitted,
            aside,
            head,
        })
    }
}

/// The bytes the bundle would carry of `evidence`, equal ones once, before any is opened.
fn weight(evidence: &Evidence) -> usize {
    let Evidence {
        heads,
        records,
        closure,
        checks,
        dependency_records,
        contests,
        grants,
    } = evidence;
    let once = |held: Vec<&Vec<u8>>| -> usize {
        let held: BTreeSet<&Vec<u8>> = held.into_iter().collect();
        held.into_iter().map(Vec::len).sum()
    };
    let bytes = [
        once(records.iter().collect()),
        once(dependency_records.iter().collect()),
        once(closure.iter().map(|one| &one.bytes).collect()),
        once(contests.iter().map(|one| &one.signed).collect()),
        once(grants.iter().map(|one| &one.signed).collect()),
    ];
    let heads = heads.iter().map(|one| one.source.len() + one.head.len());
    let checks = checks.iter().map(|one| one.name.len());
    bytes.into_iter().chain(heads).chain(checks).sum()
}

/// Every key the judgement asks about: the builder's, the actor's, the seats', every verified
/// signer's and every standing grantee's.
fn touched(terms: &Terms, actor: &Actor, found: &Found) -> BTreeSet<Signer> {
    let agents = terms.witness.seats.iter().flatten();
    agents
        .chain([&terms.result.signer, &actor.agent])
        .map(agent_signer)
        .chain(found.admitted.iter().map(|one| one.signer.clone()))
        .chain(found.aside.iter().filter_map(|one| one.signer.clone()))
        .chain(standing(&found.evidence).map(|grant| grant.grantee.clone()))
        .collect()
}

fn agent_signer(agent: &AgentKey) -> Signer {
    Signer::HolochainAgent(agent.as_str().to_string())
}

fn standing(evidence: &Evidence) -> impl Iterator<Item = &Grant> {
    evidence.grants.iter().filter(|grant| grant.standing)
}

fn read_people(
    reader: &dyn IdentityReader,
    terms: &Terms,
    actor: &Actor,
    found: &Found,
    judged: &Judgement,
) -> Result<People, Halt> {
    let roots = standing(&found.evidence)
        .map(|grant| grant.principal.clone())
        .chain(actor.steward.clone())
        .collect();
    People::read(reader, touched(terms, actor, found), roots).map_err(|short| judged.short(short))
}

/// The membership of everyone the judgement turns on: also of the person who holds a seat today
/// under a key that was tied to someone else before.
fn read_memberships(
    reader: &dyn EvidenceReader,
    terms: &Terms,
    actor: &Actor,
    people: &People,
    found: &Found,
    judged: &Judgement,
) -> Result<BTreeMap<ActionHash, Membership>, Halt> {
    let seats = terms.witness.seats.iter().flatten().map(agent_signer);
    let shown: BTreeSet<ActionHash> = touched(terms, actor, found)
        .iter()
        .filter_map(|key| people.person(key).ok())
        .chain(people.builder(&agent_signer(&terms.result.signer)).ok())
        .chain(actor.steward.clone())
        .chain(seats.filter_map(|key| people.current_person(&key).ok()))
        .collect();
    let mut memberships = BTreeMap::new();
    for root in shown {
        let membership = judged.whole(reader.membership(&terms.space, &root))?;
        let shown = membership.signed.as_ref().map(|signed| is_given(signed));
        if !shown.unwrap_or(membership.standing == MemberStanding::NotAMember) {
            return Err(judged.short(Short::new(
                format!("the membership of {root}"),
                "the record that shows it was not read",
            )));
        }
        memberships.insert(root, membership);
    }
    Ok(memberships)
}

/// Whether the evidence names one head for every listed source, carries the requested input among
/// material that is what its address says, and has the record of everything it says: also of a
/// grant or a contest that does not stand, and of a check that is settled. Anything else was not
/// read whole.
fn read_whole(request: &Request, sources: &[String], evidence: &Evidence) -> Result<(), Short> {
    let listed: BTreeSet<&String> = sources.iter().collect();
    let mut read = BTreeSet::new();
    for head in &evidence.heads {
        if !read.insert(&head.source) {
            return Err(Short::new(head.source.as_str(), "it was read at two heads"));
        }
    }
    if let Some(source) = listed.symmetric_difference(&read).next() {
        let why = if listed.contains(source) {
            "no head was recorded for it"
        } else {
            "the policy does not list it"
        };
        return Err(Short::new(source.as_str(), why));
    }
    let closure = "the input closure";
    for object in &evidence.closure {
        if !object.cid.verifies(&object.bytes) {
            let why = format!("its bytes for {} are not that object", object.cid);
            return Err(Short::new(closure, why));
        }
    }
    let input = request.derivation.input.cid();
    if !evidence.closure.iter().any(|object| object.cid == *input) {
        let why = format!("it does not hold the requested input {input}");
        return Err(Short::new(closure, why));
    }
    let settled: BTreeSet<BlobCid> = evidence
        .dependency_records
        .iter()
        .map(|signed| BlobCid::compute(signed))
        .collect();
    let shown = |check: &ClosureCheck| match &check.settled_by {
        Some(record) => settled.contains(record),
        None => check.state == CheckState::Claimed,
    };
    let unshown = evidence.checks.iter().find(|check| !shown(check));
    if let Some(check) = unshown {
        let source = format!("the check `{}`", check.name);
        return Err(Short::new(
            source,
            "the record that settled it was not read",
        ));
    }
    let grants = evidence.grants.iter().map(|held| ("a grant", &held.signed));
    let contests = evidence
        .contests
        .iter()
        .map(|held| ("a contest", &held.signed));
    let records = evidence.records.iter().map(|held| ("a record", held));
    let dependencies = evidence
        .dependency_records
        .iter()
        .map(|held| ("a dependency's record", held));
    let mut named = grants.chain(contests).chain(records).chain(dependencies);
    match named.find(|(_, signed)| !is_given(signed)) {
        Some((what, _)) => Err(Short::new(what, "it is named and its bytes were not read")),
        None => Ok(()),
    }
}

fn describes(method: &MethodDescriptor, cid: &BlobCid) -> bool {
    method.cid().is_ok_and(|own| own == *cid)
}

/// What the count found, for the bundle.
#[derive(Default)]
struct Tally {
    observed_k: u32,
    counted: Vec<(BlobCid, String)>,
    aside: Vec<Aside>,
}

/// The builder as the count needs them, and who stands beside them.
struct Builder {
    signer: Signer,
    root: Result<ActionHash, Uncounted>,
    side: BTreeSet<ActionHash>,
    /// The groups whose certificates were already asked for.
    certified: BTreeSet<ActionHash>,
    /// The actor's own groups.
    actor: BTreeSet<ActionHash>,
    /// The group of each seat's holder, with the seat's number.
    seats: BTreeMap<ActionHash, usize>,
}

/// What the identities alone settle: the rest of row 6, rows 8, 9 and 10 for the builder, the actor
/// and the seats, and the rest of row 16.
fn judge_people(
    terms: &Terms,
    actor: &Actor,
    people: &People,
    evidence: &Evidence,
    judged: &mut Judgement,
) -> Builder {
    let actor_key = agent_signer(&actor.agent);
    if let Some(steward) = &actor.steward {
        if !people.acts_for(&actor_key, steward) {
            judged.refuse(
                Code::NotASteward,
                format!("{} is not shown to act for {steward}", actor.agent),
                None,
            );
        }
    }

    let signer = agent_signer(&terms.result.signer);
    let root = people.builder(&signer);
    if let Err(reason) = &root {
        judged.refuse(
            Code::BuilderUnresolved,
            format!("{}: {}", terms.result.signer, reason.as_str()),
            Some("the builder's key is shown to be one identity's own, by its Human or its roster"),
        );
    }
    let side = root
        .as_ref()
        .map(|root| people.side_of(root, &evidence.grants))
        .unwrap_or_default();
    let mut acting = people.groups_of(&actor_key);
    acting.extend(actor.steward.iter().map(|steward| people.group(steward)));
    if let Some(shared) = acting.intersection(&side).next() {
        judged.refuse(
            Code::BuilderIsActor,
            format!("the actor is on the builder's side, in the group {shared}"),
            Some("a steward who is not the builder and does not act for them proposes"),
        );
    }

    // Whoever acts or holds a seat is shown by a complete key set too. A key that nobody named could
    // put them on the builder's side.
    let seats = judge_seats(terms, people, judged);
    let mut certified = acting.clone();
    certified.extend(seats.keys().cloned());
    certified.extend(root.iter().map(|root| people.group(root)));
    judge_certificates(&certified, people, judged);
    Builder {
        signer,
        root,
        side,
        certified,
        actor: acting,
        seats,
    }
}

/// Row 9 for `groups`.
fn judge_certificates<'a>(
    groups: impl IntoIterator<Item = &'a ActionHash>,
    people: &People,
    judged: &mut Judgement,
) {
    for open in groups.into_iter().filter_map(|one| people.uncertified(one)) {
        judged.refuse(Code::ClosureUncertified, open, None);
    }
}

/// Row 14, and row 9 for everyone who is counted.
fn judge_count(
    request: &Request,
    terms: &Terms,
    builder: &Builder,
    read: &Read,
    judged: &mut Judgement,
) -> Result<Tally, Halt> {
    let people = &read.people;
    let (supporting, mut aside) = supporting(request, &read.found);
    let mut resolved = BTreeMap::new();
    for one in &supporting {
        resolved.insert(one.signer.clone(), counts_as(read, &one.signer));
    }
    // S4: a collective's record beside one of its own members' is the same voice twice.
    let voices: BTreeSet<ActionHash> = resolved
        .values()
        .flatten()
        .map(|root| people.group(root))
        .collect();
    let holds_a_voice: BTreeSet<&ActionHash> = voices
        .iter()
        .filter(|group| !people.members(group).is_disjoint(&voices))
        .collect();
    let (doubled, voiced): (Vec<_>, Vec<_>) = supporting.into_iter().partition(|one| {
        resolved[&one.signer]
            .as_ref()
            .is_ok_and(|root| holds_a_voice.contains(&people.group(root)))
    });
    aside.extend(
        doubled
            .into_iter()
            .map(|one| set_aside(one, SetAside::MemberCounted)),
    );

    let mut snapshot: BTreeMap<Signer, Resolution> = resolved
        .into_iter()
        .map(|(signer, root)| (signer, resolution(people, root, Vec::new())))
        .collect();
    let represents = builder.side.iter().map(principal).collect();
    snapshot.insert(
        builder.signer.clone(),
        resolution(people, builder.root.clone(), represents),
    );
    let records: Vec<(&Admitted, Signer)> = voiced
        .into_iter()
        .map(|one| (one, one.signer.clone()))
        .collect();
    let mut tally = Tally {
        aside,
        ..Tally::default()
    };
    let counted = count(
        &records,
        terms.space.as_str(),
        &read.found.head.head,
        &builder.signer,
        &Snapshot(snapshot),
    );
    let found = match counted {
        Ok(found) => found,
        // Refused with the builder's reason when the identities were read.
        Err(CountRefusal::BuilderUnresolved(_)) => return Ok(tally),
        Err(CountRefusal::NoCertifiedClosure) => {
            judged.refuse(Code::ClosureUncertified, "the count's own closure", None);
            return Ok(tally);
        }
    };
    judge_certificates(
        voices.iter().filter(|group| {
            found.principals.contains(&principal(group)) && !builder.certified.contains(*group)
        }),
        people,
        judged,
    );
    tally.observed_k =
        u32::try_from(found.principals.len()).map_err(|error| Halt::fault(error.to_string()))?;
    if tally.observed_k < terms.graduation.required_k {
        judged.refuse(
            Code::TooFewPrincipals,
            format!(
                "{} independent reproduction(s) count, {} are asked",
                tally.observed_k, terms.graduation.required_k
            ),
            Some("someone outside the builder's side reproduces the result"),
        );
    }
    let counted = found.counted.into_iter();
    tally.counted = counted
        .map(|(one, Principal(name))| (one.id.clone(), name))
        .collect();
    let uncounted = found.uncounted.into_iter();
    tally
        .aside
        .extend(uncounted.map(|(one, why)| set_aside(one, SetAside::Uncounted(why))));
    let builders = found.builder_excluded.into_iter();
    tally
        .aside
        .extend(builders.map(|one| set_aside(one, SetAside::BuildersSide)));
    Ok(tally)
}

fn set_aside(one: &Admitted, why: SetAside) -> Aside {
    Aside {
        id: one.id.clone(),
        signer: Some(one.signer.clone()),
        why,
    }
}

/// The admitted records that support the result, and those that do not with their reasons.
fn supporting<'a>(request: &Request, found: &'a Found) -> (Vec<&'a Admitted>, Vec<Aside>) {
    let mut supporting = Vec::new();
    let mut aside = found.aside.clone();
    let made = Made::by(&found.admitted);
    let grants: BTreeSet<(&str, &Signer)> = standing(&found.evidence)
        .map(|grant| (grant.id.as_str(), &grant.grantee))
        .collect();
    for one in &found.admitted {
        let judged = match &one.record.basis {
            // Judged by its own grant, before anyone is counted: `count` takes a signer and not a
            // record. The grant's other work, whom the signer represents, is in `side_of`.
            DerivationBasis::UnderGrant { grant } => {
                Err(if grants.contains(&(grant.as_str(), &one.signer)) {
                    SetAside::UnderGrant
                } else {
                    SetAside::Uncounted(Uncounted::GrantInvalid)
                })
            }
            _ => supports(one, &made, &request.output),
        };
        match judged {
            Ok(()) => supporting.push(one),
            Err(reason) => aside.push(set_aside(one, reason)),
        }
    }
    (supporting, aside)
}

/// The identity a reproducer counts as in the space, or why it counts as nobody.
fn counts_as(read: &Read, signer: &Signer) -> Result<ActionHash, Uncounted> {
    let root = read.people.person(signer)?;
    let standing = read.memberships.get(&root).map(|held| held.standing);
    match standing.map_or(Some(Uncounted::NotAMember), |held| held.uncounted()) {
        Some(reason) => Err(reason),
        None => Ok(root),
    }
}

fn principal(group: &ActionHash) -> Principal {
    Principal(group.as_str().to_string())
}

fn resolution(
    people: &People,
    root: Result<ActionHash, Uncounted>,
    represents: Vec<Principal>,
) -> Resolution {
    match root {
        Ok(root) => Resolution::Counted {
            principal: principal(&people.group(&root)),
            represents,
        },
        Err(reason) => Resolution::Uncounted(reason),
    }
}

/// The resolver `count` is given: the groups already read, under their canonical names.
struct Snapshot(BTreeMap<Signer, Resolution>);

impl StandingResolver for Snapshot {
    fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
        self.0
            .get(signer)
            .cloned()
            .unwrap_or(Resolution::Uncounted(Uncounted::UnboundSigner))
    }

    fn label(&self) -> &'static str {
        "graduation-snapshot"
    }
}

/// Row 11, and the contests of row 13: what the space holds against the input or the result.
fn judge_dependencies(evidence: &Evidence, judged: &mut Judgement) {
    for check in &evidence.checks {
        let cure = match check.state {
            CheckState::Green => continue,
            CheckState::Claimed => "settle it",
            CheckState::Red => "withdraw its contest or move the pin",
        };
        judged.refuse(
            Code::InheritedDebt,
            format!(
                "the input's check `{}` is {}",
                check.name,
                check.state.as_str()
            ),
            Some(cure),
        );
    }
    for contest in evidence.contests.iter().filter(|held| held.standing) {
        judged.refuse(
            Code::Contested,
            format!("{}: {}", BlobCid::compute(&contest.signed), contest.reason),
            None,
        );
    }
}

/// Row 12, and the records of row 13: whether every admitted record gives one answer.
fn judge_answers(request: &Request, admitted: &[Admitted], judged: &mut Judgement) {
    let mut by_signer: BTreeMap<&Signer, BTreeSet<&BlobCid>> = BTreeMap::new();
    for one in admitted {
        let outputs = by_signer.entry(&one.signer).or_default();
        outputs.insert(&one.record.output);
    }
    if admitted
        .iter()
        .any(|one| one.record.output != request.output)
    {
        judged.refuse(Code::OutputDiverges, outputs(request, admitted), None);
    }
    for one in admitted {
        let failed = matches!(
            one.record.basis,
            DerivationBasis::Recomputed { matched: false, .. }
        );
        let why = if failed {
            "is a recomputation that did not match"
        } else if by_signer[&one.signer].len() > 1 {
            "has a signer with two outputs"
        } else {
            continue;
        };
        judged.refuse(Code::Contested, format!("{} {why}", one.id), None);
    }
}

/// The outputs that were made and by whom: one line of each output first, the requested one before
/// the others, then the records that repeat one.
fn outputs(request: &Request, admitted: &[Admitted]) -> Shown {
    let mut seen = BTreeSet::new();
    let mut lines: Vec<(bool, bool, String)> = admitted
        .iter()
        .map(|one| {
            let record = &one.record;
            (
                !seen.insert(&record.output),
                record.output != request.output,
                format!("{} by {}", record.output, record.computed_by),
            )
        })
        .collect();
    lines.sort();
    let lines = lines.into_iter().map(|(_, _, line)| line).collect();
    Shown::list(format!("{} outputs were made: ", seen.len()), lines)
}

/// Row 16, past the majority: each seat a different person's. Returns the groups that hold seats,
/// each with its seat's number.
fn judge_seats(
    terms: &Terms,
    people: &People,
    judged: &mut Judgement,
) -> BTreeMap<ActionHash, usize> {
    let mut weak = |why: String| {
        judged.refuse(
            Code::WitnessPolicyWeak,
            format!("{}: {why}", terms.witness_action),
            None,
        );
    };
    let mut holders: BTreeMap<ActionHash, usize> = BTreeMap::new();
    for (index, keys) in terms.witness.seats.iter().enumerate() {
        let seat = index + 1;
        let held: Result<BTreeSet<ActionHash>, &str> = keys
            .iter()
            .map(|key| people.seat_holder(&agent_signer(key)))
            .collect();
        match held {
            Err(why) => weak(format!("seat {seat} is not shown to be a person's: {why}")),
            Ok(groups) if groups.len() != 1 => {
                weak(format!("seat {seat} is held by {} people", groups.len()));
            }
            Ok(groups) => {
                for group in groups {
                    if let Some(other) = holders.insert(group, seat) {
                        weak(format!("seats {other} and {seat} are one person's"));
                    }
                }
            }
        }
    }
    holders
}

/// The two frames. Everything they say was established above.
fn write(
    request: &Request,
    terms: &Terms,
    actor: &Actor,
    read: Read,
    tally: Tally,
    account: Account,
    moment: &Moment,
) -> Result<Proposal, Halt> {
    let found = read.found;
    let first = tally
        .counted
        .first()
        .and_then(|(id, _)| found.admitted.iter().find(|one| one.id == *id))
        .ok_or_else(|| Halt::fault("nothing was counted and nothing refused"))?;
    let draft = first
        .record
        .to_attestation(&found.head)
        .map_err(|error| Halt::fault(error.to_string()))?;
    let (keys, identities) = read.people.entries(&read.memberships);
    let evidence = found.evidence;
    let closure = evidence.closure.into_iter().map(|object| MaterialEntry {
        cid: object.cid,
        bytes: Raw(object.bytes),
    });
    let checks = evidence.checks.into_iter().map(|check| CheckEntry {
        name: check.name,
        state: check.state,
    });
    let counted = tally.counted.into_iter();
    let uncounted = tally.aside.into_iter().map(|one| UncountedEntry {
        record: one.id,
        reason: one.why.reason(),
    });
    let bundle = Bundle {
        epoch: EPOCH,
        salt: Raw(moment.salt.to_vec()),
        content_record: Raw(terms.result.signed.clone()),
        closure: closure.collect(),
        checks: checks.collect(),
        candidate_records: found.candidates,
        dependency_records: evidence.dependency_records.into_iter().map(Raw).collect(),
        contests: evidence
            .contests
            .into_iter()
            .map(|held| Raw(held.signed))
            .collect(),
        grants: evidence
            .grants
            .into_iter()
            .map(|held| Raw(held.signed))
            .collect(),
        keys,
        identities,
        sources: evidence.heads,
        observed_k: tally.observed_k,
        counted: counted
            .map(|(record, principal)| CountedEntry { record, principal })
            .collect(),
        uncounted: uncounted.collect(),
        draft,
    };
    let bundle = bundle.canonical().map_err(Halt::fault)?;
    let (bundle_cid, bundle_bytes) = encode(&bundle).map_err(Halt::fault)?;
    if bundle_bytes.len() > MAX_BUNDLE_BYTES {
        return Err(Halt::Unmeasured(Short::new(
            "the bundle",
            format!(
                "it is {} bytes, above the limit of {MAX_BUNDLE_BYTES}",
                bundle_bytes.len()
            ),
        )));
    }

    let decision = Decision {
        epoch: EPOCH,
        author_agent: actor.agent.clone(),
        method_cid: request.derivation.method.clone(),
        input_form: InputForm::of(&request.derivation),
        input_cid: request.derivation.input.cid().clone(),
        output_cid: request.output.clone(),
        bundle_cid: bundle_cid.clone(),
        result_action: request.result_action.clone(),
        declaration_action: terms.declaration.clone(),
        graduation_policy_action: terms.graduation_action.clone(),
        witness_policy_action: terms.witness_action.clone(),
        space_action: terms.space.clone(),
        target_reach: request.target_reach,
        required_k: terms.graduation.required_k,
        read_at: moment.read_at,
        mint_by: terms.mint_by,
    };
    let (decision_cid, decision_bytes) = encode(&decision).map_err(Halt::fault)?;
    Ok(Proposal {
        decision,
        decision_cid,
        decision_bytes,
        bundle,
        bundle_cid,
        bundle_bytes,
        account,
    })
}

/// A reach by the name the schema gives it.
fn named(reach: Reach) -> String {
    serde_json::to_value(reach)
        .ok()
        .and_then(|name| name.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{reach:?}"))
}
