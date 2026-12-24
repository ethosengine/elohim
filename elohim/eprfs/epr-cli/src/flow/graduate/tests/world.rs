//! Fixture people, and a reader that answers from them.
//!
//! Everything here is invented and in memory: no roster, no store and no network is opened. Keys
//! are derived from the names, so they are the same in every run.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine;
use elohim_epr::signature::{Multikey, SignatureEnvelope};
use elohim_epr::{AgentKeypair, Reach};
use elohim_epr_rea::standing::Signer;
use eprfs_core::{
    AdoptedHead, BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprRef, KeyInput,
    MethodDescriptor, Witness,
};
use serde::Serialize;

use super::super::evidence::{
    Actor, ArtifactClaim, CheckState, ClosureCheck, ClosureObject, Declaration, DeclaredPolicies,
    Evidence, EvidenceReader, GraduationPolicy, Grant, IdentityReader, KeyHolder, KeyTies,
    MemberStanding, Members, Membership, Reading, ResultRecord, RootKeys, RosterTie, Sought,
    SourceHead, WitnessPolicy,
};
use super::super::frame::{encode, Raw};
use super::super::location;
use super::super::propose::{Moment, Proposal};
use super::super::refusal::{Code, Halt, Refused, Short};
use super::super::request::{ActionHash, AgentKey, Request};
use super::super::witness::{HeldBundle, WitnessReader};
use super::super::{propose_and_keep, ProposalStore};
use crate::derivation_note::{hex, DERIVATION_DOMAIN, DERIVATION_EPOCH};

/// Noon on 2026-12-23, UTC.
pub(super) const NOON: u64 = 1_798_027_200;
const TEN_MINUTES: u64 = 600;
const CLASS: &str = "fixture-class";
/// The record that settled the fixture's checks.
const SETTLEMENT: &[u8] = b"the check's settlement";
/// The release channel the fixture's result was published on.
pub(super) const CHANNEL: &str = "fixture-channel";

/// `name` padded with zeros to `N` bytes.
fn padded<const N: usize>(name: &str) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..name.len()].copy_from_slice(name.as_bytes());
    bytes
}

/// The printed Holochain hash of this kind over `core`.
fn printed(kind: [u8; 3], core: &[u8; 32]) -> String {
    let mut bytes = kind.to_vec();
    bytes.extend(core);
    bytes.extend(location::of(core));
    format!(
        "u{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    )
}

pub(super) fn action(name: &str) -> ActionHash {
    ActionHash::parse(&printed([0x84, 0x29, 0x24], &padded(name))).expect("an action hash")
}

/// The agent key called `name`. It is the public half of [`keypair`], so it can sign.
pub(super) fn agent(name: &str) -> AgentKey {
    let core = keypair(name).public_key_bytes();
    AgentKey::parse(&printed([0x84, 0x20, 0x24], &core)).expect("an agent key")
}

pub(super) fn holochain(name: &str) -> Signer {
    Signer::HolochainAgent(agent(name).as_str().to_string())
}

pub(super) fn keypair(name: &str) -> AgentKeypair {
    AgentKeypair::from_secret(&padded::<32>(name)).expect("a keypair")
}

/// The brit key called `name`, as a derivation record names it.
pub(super) fn brit_hex(name: &str) -> String {
    hex(Multikey::ed25519(&keypair(name).public_key_bytes()).as_bytes())
}

pub(super) fn brit(name: &str) -> Signer {
    Signer::BritKey(brit_hex(name))
}

pub(super) fn output(name: &str) -> BlobCid {
    BlobCid::compute_raw(name.as_bytes())
}

/// Sign `body` as the brit key called `signer`, in a note of `epoch`.
pub(super) fn signed(signer: &str, epoch: u16, body: &[u8]) -> Vec<u8> {
    let kp = keypair(signer);
    let envelope = SignatureEnvelope::sign_ed25519(&kp, DERIVATION_DOMAIN, epoch, body);
    note(epoch, envelope, body)
}

/// The note that carries `body` under `envelope`.
pub(super) fn note(epoch: u16, envelope: SignatureEnvelope, body: &[u8]) -> Vec<u8> {
    #[derive(Serialize)]
    struct Note {
        epoch: u16,
        scheme: u16,
        key: Raw,
        sig: Raw,
        body: Raw,
    }
    encode(&Note {
        epoch,
        scheme: envelope.scheme,
        key: Raw(envelope.key),
        sig: Raw(envelope.sig),
        body: Raw(body.to_vec()),
    })
    .expect("a note encodes")
    .1
}

pub(super) struct World {
    pub(super) request: Request,
    pub(super) actor: Actor,
    pub(super) result: Sought<ResultRecord>,
    pub(super) declaration: Sought<Declaration>,
    pub(super) graduation: Sought<GraduationPolicy>,
    pub(super) witness: Sought<WitnessPolicy>,
    pub(super) live: Vec<Reach>,
    pub(super) stewards: BTreeSet<ActionHash>,
    pub(super) method: Sought<MethodDescriptor>,
    pub(super) evidence: Evidence,
    pub(super) memberships: BTreeMap<ActionHash, MemberStanding>,
    /// What each release channel has adopted.
    pub(super) heads: BTreeMap<String, AdoptedHead>,
    /// The method and the derivation the fixture holds something about.
    held: DerivationKey,
    pub(super) keys: BTreeMap<Signer, KeyTies>,
    pub(super) roots: BTreeMap<ActionHash, RootKeys>,
    pub(super) collectives: BTreeMap<ActionHash, Members>,
    /// The reads that stop before the whole, by their name in [`READS`].
    pub(super) cut: BTreeSet<&'static str>,
    /// The identities whose keys lie beyond what the reader could read.
    pub(super) unread: BTreeSet<ActionHash>,
    /// The keys whose ties lie beyond what the reader could read.
    pub(super) unread_keys: BTreeSet<Signer>,
    /// The people whose membership record the reader left out.
    pub(super) unshown: BTreeSet<ActionHash>,
    /// The people whose membership record the reader names and hands over empty.
    pub(super) empty: BTreeSet<ActionHash>,
    pub(super) salt: [u8; 32],
    /// The decisions that were handed over, by address.
    pub(super) decisions: BTreeMap<BlobCid, Vec<u8>>,
    /// The bundles, by address, and who holds them.
    pub(super) bundles: BTreeMap<BlobCid, HeldBundle>,
    /// The registered claim behind an agent key.
    pub(super) claims: BTreeMap<AgentKey, Actor>,
}

/// Every read a proposal makes.
pub(super) const READS: [&str; 14] = [
    "result",
    "declaration",
    "graduation policy",
    "witness policy",
    "live graduations",
    "actor",
    "stewards",
    "method",
    "evidence",
    "membership",
    "adopted head",
    "roots of a key",
    "keys of a root",
    "members of a root",
];

/// The reads that only a witness makes.
pub(super) const WITNESS_READS: [&str; 4] =
    ["decision", "bundle", "claim of the author", "two heads"];

impl World {
    /// The contract's full passing case, up to the proposal: Ana builds, Ben and Cleo each
    /// reproduce, Dov acts, Eli, Fay and Gus hold the seats.
    pub(super) fn passing() -> Self {
        Self::over(true)
    }

    /// The same, over a method that is deterministic or not.
    pub(super) fn over(deterministic: bool) -> Self {
        let method = MethodDescriptor {
            name: "fixture-build".to_string(),
            tools: BTreeMap::new(),
            flags: Vec::new(),
            params: None,
            exec: None,
            step: None,
            embedder: None,
            view: Vec::new(),
            non_path_inputs: BTreeMap::new(),
            deterministic,
        };
        let derivation = DerivationKey {
            method: method.cid().expect("a method CID"),
            input: KeyInput::Raw(BlobCid::compute_raw(b"input")),
        };
        let space = action("space");
        let mut world = Self {
            request: Request {
                result_action: action("result"),
                derivation: derivation.clone(),
                output: output("output"),
                target_reach: Reach::Community,
            },
            actor: Actor {
                agent: agent("dov"),
                steward: Some(action("dov")),
            },
            result: Sought::Found(ResultRecord {
                signed: b"the result's signed record".to_vec(),
                signer: agent("ana"),
                declaration: Some(action("declaration")),
                channel: CHANNEL.to_string(),
                artifact_class: CLASS.to_string(),
                reach: Some(Reach::Intimate),
                artifacts: vec![ArtifactClaim {
                    derivation: Some(derivation.clone()),
                    output: output("output"),
                }],
                builder_label: agent("ana").to_string(),
            }),
            declaration: Sought::Found(Declaration {
                space: space.clone(),
                authorized: true,
                covers: [Reach::Intimate, Reach::Community]
                    .map(|reach| DeclaredPolicies {
                        artifact_class: CLASS.to_string(),
                        reach,
                        graduation_policy: action("graduation-policy"),
                        witness_policy: action("witness-policy"),
                    })
                    .to_vec(),
            }),
            graduation: Sought::Found(GraduationPolicy {
                space: space.clone(),
                authorized: true,
                required_k: 2,
                sources: vec!["store-a".to_string(), "store-b".to_string()],
            }),
            witness: Sought::Found(WitnessPolicy {
                space,
                authorized: true,
                seats: ["eli", "fay", "gus"].map(|name| vec![agent(name)]).to_vec(),
                quorum: 2,
                max_age_secs: TEN_MINUTES,
            }),
            live: Vec::new(),
            stewards: BTreeSet::from([action("dov")]),
            method: Sought::Found(method),
            evidence: Evidence {
                heads: ["store-a", "store-b"]
                    .map(|source| SourceHead {
                        source: source.to_string(),
                        head: format!("{source}@7"),
                    })
                    .to_vec(),
                closure: vec![ClosureObject {
                    cid: BlobCid::compute_raw(b"input"),
                    bytes: b"input".to_vec(),
                }],
                checks: vec![ClosureCheck {
                    name: "input-check".to_string(),
                    state: CheckState::Green,
                    settled_by: Some(BlobCid::compute(SETTLEMENT)),
                }],
                dependency_records: vec![SETTLEMENT.to_vec()],
                ..Evidence::default()
            },
            memberships: BTreeMap::new(),
            heads: BTreeMap::from([(CHANNEL.to_string(), adopted(CHANNEL))]),
            held: derivation,
            keys: BTreeMap::new(),
            roots: BTreeMap::new(),
            collectives: BTreeMap::new(),
            cut: BTreeSet::new(),
            unread: BTreeSet::new(),
            unread_keys: BTreeSet::new(),
            unshown: BTreeSet::new(),
            empty: BTreeSet::new(),
            salt: [7; 32],
            decisions: BTreeMap::new(),
            bundles: BTreeMap::new(),
            claims: BTreeMap::new(),
        };
        for name in ["ana", "ben", "cleo", "dov", "eli", "fay", "gus"] {
            world.admit(name);
        }
        world.reproduces("ben");
        world.reproduces("cleo");
        world
    }

    /// Admit a person: a `Human` their agent key created, a brit key their roster names, and a
    /// certificate that those are all.
    pub(super) fn admit(&mut self, name: &str) {
        let root = action(name);
        self.tie(
            holochain(name),
            KeyTies {
                created: BTreeSet::from([root.clone()]),
                ..ties()
            },
        );
        self.tie(brit(name), rostered(name));
        self.roots.entry(root.clone()).or_default().certificate =
            Some(format!("{name}'s complete key set").into_bytes());
        self.memberships.insert(root, MemberStanding::Member);
    }

    /// Give a key its ties, and list it among the keys of everyone it is tied to.
    pub(super) fn tie(&mut self, key: Signer, ties: KeyTies) {
        let rostered = match &ties.roster {
            RosterTie::Named { identity } => identity.clone(),
            RosterTie::Unnamed | RosterTie::Contested => None,
        };
        for root in ties.created.iter().chain(&ties.bindings).chain(&rostered) {
            let held = self.roots.entry(root.clone()).or_default();
            held.keys.insert(key.clone());
        }
        self.keys.insert(key, ties);
    }

    /// `signer` computed the requested output.
    pub(super) fn reproduces(&mut self, signer: &str) {
        self.records(signer, "output", DerivationBasis::Computed);
    }

    /// Add a record of the requested derivation.
    pub(super) fn records(&mut self, signer: &str, made: &str, basis: DerivationBasis) {
        let body = self.body(signer, made, basis);
        let note = signed(signer, DERIVATION_EPOCH, &body);
        self.evidence.records.push(note);
    }

    pub(super) fn body(&self, signer: &str, made: &str, basis: DerivationBasis) -> Vec<u8> {
        self.record(signer, made, basis)
            .canonical_body()
            .expect("a record body")
            .to_vec()
    }

    pub(super) fn record(
        &self,
        signer: &str,
        made: &str,
        basis: DerivationBasis,
    ) -> DerivationRecord {
        DerivationRecord {
            key: self.request.derivation.clone(),
            output: output(made),
            computed_by: brit_hex(signer),
            basis,
            deterministic: self.method_descriptor().deterministic,
            witness: Witness::Attestation {
                epr: EprRef::new("fixture"),
            },
        }
    }

    fn method_descriptor(&self) -> &MethodDescriptor {
        match &self.method {
            Sought::Found(method) => method,
            other => panic!("the fixture has no method: {other:?}"),
        }
    }

    pub(super) fn result_mut(&mut self) -> &mut ResultRecord {
        found(&mut self.result)
    }

    pub(super) fn declaration_mut(&mut self) -> &mut Declaration {
        found(&mut self.declaration)
    }

    pub(super) fn graduation_mut(&mut self) -> &mut GraduationPolicy {
        found(&mut self.graduation)
    }

    pub(super) fn witness_mut(&mut self) -> &mut WitnessPolicy {
        found(&mut self.witness)
    }

    /// `name`, with an agent key of that name, is the builder.
    pub(super) fn built_by(&mut self, name: &str) {
        let result = self.result_mut();
        result.signer = agent(name);
        result.builder_label = agent(name).to_string();
    }

    /// The input closure holds this check too. One that is settled names the fixture's record.
    pub(super) fn check(&mut self, name: impl Into<String>, state: CheckState) {
        let settled = state != CheckState::Claimed;
        self.evidence.checks.push(ClosureCheck {
            name: name.into(),
            state,
            settled_by: settled.then(|| BlobCid::compute(SETTLEMENT)),
        });
    }

    pub(super) fn grant(&mut self, id: &str, grantee: Signer, principal: &str, standing: bool) {
        self.evidence.grants.push(Grant {
            id: id.to_string(),
            grantee,
            principal: action(principal),
            standing,
            signed: format!("grant {id}").into_bytes(),
        });
    }

    /// Ask for the proposal. Asserts what holds for every answer: a proposal is kept once, and
    /// anything else writes nothing.
    pub(super) fn ask(&self) -> Result<Proposal, Halt> {
        let mut kept = Kept(0);
        let moment = Moment {
            read_at: NOON,
            salt: self.salt,
        };
        let answer = propose_and_keep(&self.request, self, self, &moment, &mut kept);
        assert_eq!(kept.0, usize::from(answer.is_ok()), "{answer:?}");
        answer
    }

    pub(super) fn proposal(&self) -> Proposal {
        self.ask().expect("nothing refuses this proposal")
    }

    pub(super) fn refusal(&self) -> Refused {
        match self.ask() {
            Err(Halt::Refused(refused)) => *refused,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    /// The first refusal's code, and where it points.
    pub(super) fn refused(&self) -> (Code, String) {
        let first = self.refusal().first;
        (first.code, first.at.to_string())
    }

    pub(super) fn codes(&self) -> Vec<Code> {
        let refused = self.refusal();
        std::iter::once(refused.first)
            .chain(refused.also)
            .map(|refusal| refusal.code)
            .collect()
    }

    pub(super) fn unmeasured(&self) -> Short {
        match self.ask() {
            Err(Halt::Unmeasured(short)) => short,
            other => panic!("expected unmeasured, got {other:?}"),
        }
    }

    fn answer<T>(&self, name: &'static str, answer: T) -> Reading<T> {
        let listed = READS.contains(&name) || WITNESS_READS.contains(&name);
        assert!(listed, "{name} is not listed");
        if self.cut.contains(name) {
            Reading::Short(Short::new(name, "the reader stopped at its limit"))
        } else {
            Reading::Whole(answer)
        }
    }
}

/// A key that is tied to nobody.
pub(super) fn ties() -> KeyTies {
    KeyTies {
        holder: KeyHolder::Member,
        current: true,
        created: BTreeSet::new(),
        bindings: BTreeSet::new(),
        roster: RosterTie::Unnamed,
        proofs: vec![b"a proof".to_vec()],
    }
}

/// A key that the roster of the person called `name` names.
pub(super) fn rostered(name: &str) -> KeyTies {
    KeyTies {
        roster: RosterTie::Named {
            identity: Some(action(name)),
        },
        ..ties()
    }
}

/// A key that may act for each of `names`, and is shown to be nobody's own.
pub(super) fn bound(names: &[&str]) -> KeyTies {
    KeyTies {
        bindings: names.iter().map(|name| action(name)).collect(),
        ..ties()
    }
}

fn found<T: std::fmt::Debug>(sought: &mut Sought<T>) -> &mut T {
    match sought {
        Sought::Found(found) => found,
        other => panic!("the fixture has none: {other:?}"),
    }
}

/// The head a channel of this name has adopted.
pub(super) fn adopted(channel: &str) -> AdoptedHead {
    AdoptedHead {
        head: channel.to_string(),
        root: output(&format!("adopted by {channel}")),
    }
}

/// What lies at `asked`: `answer` when that is the address the fixture holds it at, else nothing.
fn at<T: Clone>(asked: &ActionHash, held: &str, answer: &Sought<T>) -> Sought<T> {
    if *asked == action(held) {
        answer.clone()
    } else {
        Sought::Absent
    }
}

/// Counts what was kept.
struct Kept(usize);

impl ProposalStore for Kept {
    fn keep(&mut self, _proposal: &Proposal) -> Result<(), String> {
        self.0 += 1;
        Ok(())
    }
}

impl EvidenceReader for World {
    fn actor(&self) -> Reading<Actor> {
        self.answer("actor", self.actor.clone())
    }

    fn result(&self, action: &ActionHash) -> Reading<Sought<ResultRecord>> {
        self.answer("result", at(action, "result", &self.result))
    }

    fn declaration(&self, action: &ActionHash) -> Reading<Sought<Declaration>> {
        self.answer("declaration", at(action, "declaration", &self.declaration))
    }

    fn graduation_policy(&self, action: &ActionHash) -> Reading<Sought<GraduationPolicy>> {
        let found = at(action, "graduation-policy", &self.graduation);
        self.answer("graduation policy", found)
    }

    fn witness_policy(&self, action: &ActionHash) -> Reading<Sought<WitnessPolicy>> {
        let found = at(action, "witness-policy", &self.witness);
        self.answer("witness policy", found)
    }

    fn live_graduations(&self, request: &Request) -> Reading<Vec<Reach>> {
        let of_result = request.result_action == action("result");
        let live = of_result.then(|| self.live.clone());
        self.answer("live graduations", live.unwrap_or_default())
    }

    fn stewards(&self, space: &ActionHash) -> Reading<BTreeSet<ActionHash>> {
        let own = (*space == action("space")).then(|| self.stewards.clone());
        self.answer("stewards", own.unwrap_or_default())
    }

    fn method(&self, method: &BlobCid) -> Reading<Sought<MethodDescriptor>> {
        let found = if *method == self.held.method {
            self.method.clone()
        } else {
            Sought::Absent
        };
        self.answer("method", found)
    }

    fn evidence(&self, sources: &[String], derivation: &DerivationKey) -> Reading<Evidence> {
        let mut found = self.evidence.clone();
        if *derivation != self.held {
            found = Evidence::default();
        } else if sources != ["store-a", "store-b"] {
            found.heads.clear();
        }
        self.answer("evidence", found)
    }

    fn membership(&self, space: &ActionHash, member: &ActionHash) -> Reading<Membership> {
        let standing = self.memberships.get(member).copied();
        let standing = standing.filter(|_| *space == action("space"));
        let shown = standing.filter(|_| !self.unshown.contains(member));
        let signed = |_| match self.empty.contains(member) {
            true => Vec::new(),
            false => format!("membership of {member}").into_bytes(),
        };
        self.answer(
            "membership",
            Membership {
                standing: standing.unwrap_or(MemberStanding::NotAMember),
                signed: shown.map(signed),
            },
        )
    }

    fn adopted_head(&self, channel: &str) -> Reading<Option<AdoptedHead>> {
        self.answer("adopted head", self.heads.get(channel).cloned())
    }
}

impl WitnessReader for World {
    fn decision(&self, cid: &BlobCid) -> Reading<Vec<u8>> {
        self.answer("decision", self.decisions[cid].clone())
    }

    fn bundle(&self, cid: &BlobCid) -> Reading<HeldBundle> {
        self.answer("bundle", self.bundles[cid].clone())
    }

    fn claim_of(&self, author: &AgentKey) -> Reading<Actor> {
        self.answer("claim of the author", self.claims[author].clone())
    }

    /// The fixture's heads are `<source>@<number>`, and a source only grows.
    fn includes(&self, later: &SourceHead, earlier: &SourceHead) -> Reading<bool> {
        let number = |head: &SourceHead| -> Option<u32> {
            head.head
                .strip_prefix(&format!("{}@", head.source))?
                .parse()
                .ok()
        };
        let known = number(later).zip(number(earlier));
        let later_holds = known.is_some_and(|(later, earlier)| later >= earlier);
        self.answer("two heads", later_holds)
    }
}

impl IdentityReader for World {
    fn roots_of(&self, key: &Signer) -> Reading<KeyTies> {
        if self.unread_keys.contains(key) {
            return Reading::Short(Short::new("roots of a key", "a binding was not read"));
        }
        let held = self.keys.get(key).cloned();
        self.answer("roots of a key", held.unwrap_or_else(ties))
    }

    fn keys_of(&self, root: &ActionHash) -> Reading<RootKeys> {
        if self.unread.contains(root) {
            return Reading::Short(Short::new("keys of a root", "a binding was not read"));
        }
        let held = self.roots.get(root).cloned();
        self.answer("keys of a root", held.unwrap_or_default())
    }

    fn members_of(&self, root: &ActionHash) -> Reading<Option<Members>> {
        self.answer("members of a root", self.collectives.get(root).cloned())
    }
}
