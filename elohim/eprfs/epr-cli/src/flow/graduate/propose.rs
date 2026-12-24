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

use super::evidence::{
    Actor, CheckState, Evidence, EvidenceReader, GraduationPolicy, IdentityReader, MemberStanding,
    Membership, ResultRecord, Sought, WitnessPolicy,
};
use super::frame::{
    encode, input_form, sorted, Bundle, CheckEntry, CountedEntry, Decision, MaterialEntry, Raw,
    UncountedEntry, EPOCH, MAX_BUNDLE_BYTES,
};
use super::people::People;
use super::records::{admit, supports, Admitted, Aside, SetAside};
use super::refusal::{Code, Halt, Judgement, Short};
use super::request::{ActionHash, AgentKey, Request};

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
}

/// Judge `request` and, when nothing refuses it, build the bundle and the decision.
pub fn propose(
    request: &Request,
    evidence: &dyn EvidenceReader,
    identities: &dyn IdentityReader,
    moment: &Moment,
) -> Result<Proposal, Halt> {
    let mut judged = Judgement::default();
    let terms = Terms::read(request, evidence, moment, &mut judged)?;
    let actor = judge_request(request, evidence, &terms, &mut judged)?;
    let read = Read::gather(request, evidence, identities, &terms, &actor, &judged)?;
    let tally = judge_evidence(request, &terms, &actor, &read, &mut judged)?;
    judged.settle()?;
    write(request, &terms, &actor, read, tally, moment)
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
        let witness = judged.whole(evidence.witness_policy(&witness_action))?;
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
        });
        let witness =
            held(witness, &space, |policy| (&policy.space, policy.authorized)).and_then(|policy| {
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
            });
        match (graduation, witness) {
            (Ok(graduation), Ok((witness, mint_by))) => Ok(Self {
                result,
                declaration,
                space,
                graduation_action,
                graduation,
                witness_action,
                witness,
                mint_by,
            }),
            (graduation, witness) => {
                let at = [
                    graduation
                        .err()
                        .map(|why| format!("graduation policy {graduation_action}: {why}")),
                    witness
                        .err()
                        .map(|why| format!("witness policy {witness_action}: {why}")),
                ];
                let at = at.into_iter().flatten().collect::<Vec<_>>().join("; ");
                Err(judged.stop(Code::PolicyInvalid, at, None))
            }
        }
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

/// Rows 5 to 7, as far as they need nobody's identity.
fn judge_request(
    request: &Request,
    evidence: &dyn EvidenceReader,
    terms: &Terms,
    judged: &mut Judgement,
) -> Result<Actor, Halt> {
    let live = judged.whole(evidence.live_graduations(request))?;
    let own = terms.result.reach.unwrap_or(Reach::SelfScope);
    let current = live.into_iter().fold(own, |widest, reach| {
        if reach.openness() > widest.openness() {
            reach
        } else {
            widest
        }
    });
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

    let actor = judged.whole(evidence.actor())?;
    let stewards = judged.whole(evidence.stewards(&terms.space))?;
    match &actor.steward {
        None => judged.refuse(
            Code::NotASteward,
            format!("no steward is behind {}", actor.agent),
            Some("act from a session whose claim names a steward of the space"),
        ),
        Some(steward) if !stewards.contains(steward) => judged.refuse(
            Code::NotASteward,
            format!("{steward} is not a current steward of {}", terms.space),
            None,
        ),
        Some(_) => {}
    }

    // Only an agent key can conflict. A legacy `user@host` is a label.
    let label = AgentKey::parse(&terms.result.builder_label);
    if let Some(label) = label.filter(|label| *label != terms.result.signer) {
        judged.refuse(
            Code::BuilderConflict,
            format!(
                "the record names {label} and {} signed it",
                terms.result.signer
            ),
            None,
        );
    }
    Ok(actor)
}

/// Everything read for the count: whole, or not at all.
struct Read {
    evidence: Evidence,
    /// The candidate records, sorted and each once.
    candidates: Vec<Raw>,
    admitted: Vec<Admitted>,
    aside: Vec<Aside>,
    head: AdoptedHead,
    people: People,
    memberships: BTreeMap<ActionHash, Membership>,
}

impl Read {
    fn gather(
        request: &Request,
        reader: &dyn EvidenceReader,
        identities: &dyn IdentityReader,
        terms: &Terms,
        actor: &Actor,
        judged: &Judgement,
    ) -> Result<Self, Halt> {
        let sources = &terms.graduation.sources;
        let evidence = judged.whole(reader.evidence(sources, &request.derivation))?;
        read_whole(request, sources, &evidence).map_err(|short| judged.short(short))?;
        let method = match judged.whole(reader.method(&request.derivation.method))? {
            Sought::Found(method) if describes(&method, &request.derivation.method) => Some(method),
            Sought::Found(_) | Sought::Absent | Sought::Unauthentic(_) => None,
        };
        let channel = &terms.result.channel;
        let head = judged.whole(reader.adopted_head(channel))?.ok_or_else(|| {
            judged.short(Short::new(
                format!("the adopted head of {channel}"),
                "no head is adopted",
            ))
        })?;

        let candidates = evidence.records.iter().cloned().map(Raw).collect();
        let candidates = sorted(candidates).map_err(Halt::Fault)?;
        let (admitted, aside) = admit(&candidates, &request.derivation, method.as_ref());

        let standing = || evidence.grants.iter().filter(|grant| grant.standing);
        let agents = terms.witness.seats.iter().flatten();
        let keys: BTreeSet<Signer> = agents
            .chain([&terms.result.signer, &actor.agent])
            .map(|agent| Signer::HolochainAgent(agent.as_str().to_string()))
            .chain(admitted.iter().map(|one| one.signer.clone()))
            .chain(aside.iter().filter_map(|one| one.signer.clone()))
            .chain(standing().map(|grant| grant.grantee.clone()))
            .collect();
        let roots = standing()
            .map(|grant| grant.principal.clone())
            .chain(actor.steward.clone())
            .collect();
        let people =
            People::read(identities, keys.clone(), roots).map_err(|short| judged.short(short))?;

        let builder = Signer::HolochainAgent(terms.result.signer.as_str().to_string());
        let shown: BTreeSet<ActionHash> = keys
            .iter()
            .filter_map(|key| people.person(key).ok())
            .chain(people.builder(&builder).ok())
            .chain(actor.steward.clone())
            .collect();
        let mut memberships = BTreeMap::new();
        for root in shown {
            let membership = judged.whole(reader.membership(&terms.space, &root))?;
            if membership.standing != MemberStanding::NotAMember && membership.signed.is_none() {
                return Err(judged.short(Short::new(
                    format!("the membership of {root}"),
                    "the record that shows it was not read",
                )));
            }
            memberships.insert(root, membership);
        }
        Ok(Self {
            evidence,
            candidates,
            admitted,
            aside,
            head,
            people,
            memberships,
        })
    }
}

/// Whether the evidence names one head for every listed source, carries the requested input among
/// material that is what its address says, and has the record of every grant and contest it says
/// stands. Anything else was not read whole.
fn read_whole(request: &Request, sources: &[String], evidence: &Evidence) -> Result<(), Short> {
    let listed: BTreeSet<&String> = sources.iter().collect();
    let mut read = BTreeSet::new();
    for head in &evidence.heads {
        if !read.insert(&head.source) {
            return Err(Short::new(&head.source, "it was read at two heads"));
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
    let grants = evidence
        .grants
        .iter()
        .map(|held| (held.standing, &held.signed));
    let contests = evidence
        .contests
        .iter()
        .map(|held| (held.standing, &held.signed));
    if grants
        .chain(contests)
        .any(|(standing, signed)| standing && signed.is_empty())
    {
        return Err(Short::new(
            "a grant or a contest",
            "the record that shows it was not read",
        ));
    }
    Ok(())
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

/// The rest of row 6, and rows 8 to 14 and 16.
fn judge_evidence(
    request: &Request,
    terms: &Terms,
    actor: &Actor,
    read: &Read,
    judged: &mut Judgement,
) -> Result<Tally, Halt> {
    let people = &read.people;
    let actor_key = Signer::HolochainAgent(actor.agent.as_str().to_string());
    if let Some(steward) = &actor.steward {
        if !people.acts_for(&actor_key, steward) {
            judged.refuse(
                Code::NotASteward,
                format!("{} is not shown to act for {steward}", actor.agent),
                None,
            );
        }
    }

    let builder = Signer::HolochainAgent(terms.result.signer.as_str().to_string());
    let builder_root = people.builder(&builder);
    let side = builder_root
        .as_ref()
        .map(|root| people.side_of(root, &read.evidence.grants))
        .unwrap_or_default();
    let mut actor_groups = people.groups_of(&actor_key);
    actor_groups.extend(actor.steward.iter().map(|steward| people.group(steward)));
    if let Some(shared) = actor_groups.intersection(&side).next() {
        judged.refuse(
            Code::BuilderIsActor,
            format!("the actor is on the builder's side, in the group {shared}"),
            Some("a steward who is not the builder and does not act for them proposes"),
        );
    }

    let (supporting, mut aside) = supporting(request, read);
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
    let represents = side.iter().map(principal).collect();
    snapshot.insert(
        builder.clone(),
        resolution(people, builder_root.clone(), represents),
    );
    let records: Vec<(&Admitted, Signer)> = voiced
        .into_iter()
        .map(|one| (one, one.signer.clone()))
        .collect();
    // §5: whoever acts or holds a seat is shown by a complete key set too. A key that nobody named
    // could put them on the builder's side.
    let mut shown = actor_groups;
    shown.extend(seated(terms, people).into_iter().flatten().flatten());
    let mut tally = Tally {
        aside,
        ..Tally::default()
    };
    match count(
        &records,
        terms.space.as_str(),
        &read.head.head,
        &builder,
        &Snapshot(snapshot),
    ) {
        Err(CountRefusal::BuilderUnresolved(reason)) => judged.refuse(
            Code::BuilderUnresolved,
            format!("{}: {}", terms.result.signer, reason.as_str()),
            Some("the builder's key is shown to be one identity's own, by its Human or its roster"),
        ),
        Err(CountRefusal::NoCertifiedClosure) => {
            judged.refuse(Code::ClosureUncertified, "the count's own closure", None);
        }
        Ok(found) => {
            shown.extend(builder_root.ok().map(|root| people.group(&root)));
            let counted = voices.into_iter();
            shown.extend(counted.filter(|group| found.principals.contains(&principal(group))));
            tally.observed_k = u32::try_from(found.principals.len())
                .map_err(|error| Halt::Fault(error.to_string()))?;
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
        }
    }
    for open in shown.iter().filter_map(|group| people.uncertified(group)) {
        judged.refuse(Code::ClosureUncertified, open, None);
    }

    judge_disputes(request, read, judged);
    judge_seats(terms, people, judged);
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
fn supporting<'a>(request: &Request, read: &'a Read) -> (Vec<&'a Admitted>, Vec<Aside>) {
    let mut supporting = Vec::new();
    let mut aside = read.aside.clone();
    for one in &read.admitted {
        let judged = match &one.record.basis {
            // Judged by its own grant, before anyone is counted: `count` takes a signer and not a
            // record. The grant's other work, whom the signer represents, is in `side_of`.
            DerivationBasis::UnderGrant { grant: cited } => {
                let valid = read.evidence.grants.iter().any(|grant| {
                    grant.standing && grant.id == *cited && grant.grantee == one.signer
                });
                Err(if valid {
                    SetAside::UnderGrant
                } else {
                    SetAside::Uncounted(Uncounted::GrantInvalid)
                })
            }
            _ => supports(one, &read.admitted, &request.output),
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

/// Rows 11 to 13: what the space holds against the input or the result.
fn judge_disputes(request: &Request, read: &Read, judged: &mut Judgement) {
    for check in &read.evidence.checks {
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

    let admitted = &read.admitted;
    if admitted
        .iter()
        .any(|one| one.record.output != request.output)
    {
        let outputs: Vec<String> = admitted
            .iter()
            .map(|one| format!("{} by {}", one.record.output, one.record.computed_by))
            .collect();
        judged.refuse(
            Code::OutputDiverges,
            format!("the outputs are {}", outputs.join(", ")),
            None,
        );
    }

    for one in admitted {
        let failed = matches!(
            one.record.basis,
            DerivationBasis::Recomputed { matched: false, .. }
        );
        let two_answers = admitted
            .iter()
            .any(|other| other.signer == one.signer && other.record.output != one.record.output);
        if failed || two_answers {
            let why = if failed {
                "is a recomputation that did not match"
            } else {
                "has a signer with two outputs"
            };
            judged.refuse(Code::Contested, format!("{} {why}", one.id), None);
        }
    }
    for contest in read.evidence.contests.iter().filter(|held| held.standing) {
        judged.refuse(
            Code::Contested,
            format!("{}: {}", BlobCid::compute(&contest.signed), contest.reason),
            None,
        );
    }
}

/// Row 16: a majority of the seats, each a different person's.
fn judge_seats(terms: &Terms, people: &People, judged: &mut Judgement) {
    let policy = &terms.witness;
    let mut weak = |why: String| {
        judged.refuse(
            Code::WitnessPolicyWeak,
            format!("{}: {why}", terms.witness_action),
            None,
        );
    };
    if policy.quorum as usize * 2 <= policy.seats.len() {
        weak(format!(
            "{} of {} seats is not a majority",
            policy.quorum,
            policy.seats.len()
        ));
    }
    let mut holders = BTreeMap::new();
    for (index, held) in seated(terms, people).into_iter().enumerate() {
        let seat = index + 1;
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
}

/// The groups that hold each witness seat, or why a seat is nobody's. A seat is one person, so a
/// collective holds none.
fn seated(terms: &Terms, people: &People) -> Vec<Result<BTreeSet<ActionHash>, &'static str>> {
    let holder = |key: &AgentKey| {
        let root = people
            .person(&Signer::HolochainAgent(key.as_str().to_string()))
            .map_err(Uncounted::as_str)?;
        if people.is_collective(&root) {
            Err("a collective holds it")
        } else {
            Ok(people.group(&root))
        }
    };
    let seats = terms.witness.seats.iter();
    seats
        .map(|keys| keys.iter().map(holder).collect())
        .collect()
}

/// The two frames. Everything they say was established above.
fn write(
    request: &Request,
    terms: &Terms,
    actor: &Actor,
    read: Read,
    tally: Tally,
    moment: &Moment,
) -> Result<Proposal, Halt> {
    let first = tally
        .counted
        .first()
        .and_then(|(id, _)| read.admitted.iter().find(|one| one.id == *id))
        .ok_or_else(|| Halt::Fault("nothing was counted and nothing refused".to_string()))?;
    let draft = first
        .record
        .to_attestation(&read.head)
        .map_err(|error| Halt::Fault(error.to_string()))?;
    let (keys, identities) = read.people.entries(&read.memberships);
    let evidence = read.evidence;
    let closure = evidence.closure.into_iter().map(|object| MaterialEntry {
        cid: object.cid,
        bytes: Raw(object.bytes),
    });
    let checks = evidence.checks.into_iter().map(|check| CheckEntry {
        name: check.name,
        state: check.state.as_str(),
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
        candidate_records: read.candidates,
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
    let bundle = bundle.canonical().map_err(Halt::Fault)?;
    let (bundle_cid, bundle_bytes) = encode(&bundle).map_err(Halt::Fault)?;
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
        input_form: input_form(&request.derivation),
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
    let (decision_cid, decision_bytes) = encode(&decision).map_err(Halt::Fault)?;
    Ok(Proposal {
        decision,
        decision_cid,
        decision_bytes,
        bundle,
        bundle_cid,
        bundle_bytes,
    })
}

/// A reach by the name the schema gives it.
fn named(reach: Reach) -> String {
    serde_json::to_value(reach)
        .ok()
        .and_then(|name| name.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{reach:?}"))
}
