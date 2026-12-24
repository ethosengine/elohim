//! What a graduation is judged from, and the two readers that supply it (the contract's §2, §3.1
//! and §3.2).
//!
//! Every answer says whether it is whole. A reader that stopped at a limit, skipped a source or
//! could not verify what it found answers [`Reading::Short`], never a shorter list.

use std::collections::BTreeSet;

use elohim_epr::Reach;
use elohim_epr_rea::participants::SignerReading;
use elohim_epr_rea::standing::{Signer, Uncounted};
use eprfs_core::{AdoptedHead, BlobCid, DerivationKey, MethodDescriptor};
use serde::{Deserialize, Serialize};

use super::refusal::Short;
use super::request::{ActionHash, AgentKey, Request};

/// One answer, and whether it is the whole of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading<T> {
    Whole(T),
    Short(Short),
}

impl<T> Reading<T> {
    pub(super) fn whole(self) -> Result<T, Short> {
        match self {
            Reading::Whole(answer) => Ok(answer),
            Reading::Short(short) => Err(short),
        }
    }
}

/// Whether the bytes of a record were given. A record that is named and has none was not read.
pub(super) fn is_given(signed: &[u8]) -> bool {
    !signed.is_empty()
}

/// What a whole read of one address found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sought<T> {
    Found(T),
    Absent,
    /// Something is there, and its signature or its address does not hold.
    Unauthentic(String),
}

/// Reads the result, its policies and the space's evidence.
pub trait EvidenceReader {
    /// The session's steward and the agent key that would author the entry.
    fn actor(&self) -> Reading<Actor>;
    /// The result's own signed record.
    fn result(&self, action: &ActionHash) -> Reading<Sought<ResultRecord>>;
    fn declaration(&self, action: &ActionHash) -> Reading<Sought<Declaration>>;
    fn graduation_policy(&self, action: &ActionHash) -> Reading<Sought<GraduationPolicy>>;
    fn witness_policy(&self, action: &ActionHash) -> Reading<Sought<WitnessPolicy>>;
    /// The reaches of the result's graduations that nothing has revoked.
    fn live_graduations(&self, request: &Request) -> Reading<Vec<Reach>>;
    /// The space's current stewards.
    fn stewards(&self, space: &ActionHash) -> Reading<BTreeSet<ActionHash>>;
    fn method(&self, method: &BlobCid) -> Reading<Sought<MethodDescriptor>>;
    /// Everything `sources` hold that bears on `derivation` or its input closure.
    fn evidence(&self, sources: &[String], derivation: &DerivationKey) -> Reading<Evidence>;
    fn membership(&self, space: &ActionHash, member: &ActionHash) -> Reading<Membership>;
    /// The head that `channel`, the result's own release channel, has adopted.
    fn adopted_head(&self, channel: &str) -> Reading<Option<AdoptedHead>>;
}

/// Reads which keys and which people belong together.
pub trait IdentityReader {
    /// The `Human` this key itself created, and every standing binding of the key.
    fn roots_of(&self, key: &Signer) -> Reading<KeyTies>;
    /// Every key bound to `root`, now or before.
    fn keys_of(&self, root: &ActionHash) -> Reading<RootKeys>;
    /// Who belongs to `root` when it is a collective; `None` when it is a person.
    fn members_of(&self, root: &ActionHash) -> Reading<Option<Members>>;
}

/// The acting session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub agent: AgentKey,
    /// The steward the session's registered claim names; `None` when no steward is behind it.
    pub steward: Option<ActionHash>,
}

/// What the graduation needs of the result's signed content record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultRecord {
    /// The record's bytes as received.
    pub signed: Vec<u8>,
    /// Who signed it: the builder.
    pub signer: AgentKey,
    /// The declaration it names. A record signed before the field existed names none.
    pub declaration: Option<ActionHash>,
    /// The release channel it was published on, `channelId`.
    pub channel: String,
    pub artifact_class: String,
    pub reach: Option<Reach>,
    pub artifacts: Vec<ArtifactClaim>,
    /// `provenance.builderAgent`: an agent key, or a legacy label that is only shown.
    pub builder_label: String,
}

/// One artifact of a result: its bytes, and the derivation it says made them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactClaim {
    pub derivation: Option<DerivationKey>,
    pub output: BlobCid,
}

/// The record that names the space and its policies for each kind of result and reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub space: ActionHash,
    /// Whether the reader showed that `space` authorized it.
    pub authorized: bool,
    pub covers: Vec<DeclaredPolicies>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredPolicies {
    pub artifact_class: String,
    pub reach: Reach,
    pub graduation_policy: ActionHash,
    pub witness_policy: ActionHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduationPolicy {
    pub space: ActionHash,
    pub authorized: bool,
    pub required_k: u32,
    /// The stores that together hold what the space holds.
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WitnessPolicy {
    pub space: ActionHash,
    pub authorized: bool,
    /// Each seat's keys.
    pub seats: Vec<Vec<AgentKey>>,
    pub quorum: u32,
    /// The longest time from reading to minting, in seconds.
    pub max_age_secs: u64,
}

/// One evidence source and the head it was read to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceHead {
    pub source: String,
    pub head: String,
}

/// What the space holds that bears on one derivation, kept apart by what it can show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evidence {
    /// Every listed source, with the head it was read to.
    pub heads: Vec<SourceHead>,
    /// Candidate records of the derivation: brit derivation notes, as received.
    pub records: Vec<Vec<u8>>,
    /// The input closure as the material it is rebuilt from. A reader answers [`Reading::Whole`]
    /// only after it rebuilt the closure from exactly this material, every pinned version included.
    /// Graduation itself checks that each object is what its address says and that the requested
    /// input is among them; it does not walk the tree.
    pub closure: Vec<ClosureObject>,
    /// Every check that closure holds. A record about one says nothing about how many there are, so
    /// a reader answers [`Reading::Whole`] only after it derived this list from the rebuilt closure.
    /// An empty list says that the closure holds no check.
    pub checks: Vec<ClosureCheck>,
    /// The signed records that settle or contest those checks.
    pub dependency_records: Vec<Vec<u8>>,
    pub contests: Vec<Contest>,
    /// Every grant that names a signer, also one that no record cites.
    pub grants: Vec<Grant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureObject {
    pub cid: BlobCid,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureCheck {
    pub name: String,
    pub state: CheckState,
    /// The dependency record that settled it. Only a `Claimed` check has none.
    pub settled_by: Option<BlobCid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    /// Settled green.
    Green,
    /// Read as claimed, and nothing has settled it.
    Claimed,
    /// Settled red, and still contested.
    Red,
}

impl CheckState {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckState::Green => "green",
            CheckState::Claimed => "claimed",
            CheckState::Red => "red",
        }
    }
}

/// A contest of the derivation's result. One that no longer stands is still carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contest {
    pub signed: Vec<u8>,
    pub standing: bool,
    pub reason: String,
}

/// A grant under which `grantee` acts for `principal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// The name a record's `under-grant` basis cites.
    pub id: String,
    pub grantee: Signer,
    pub principal: ActionHash,
    /// Whether the reader showed it authored by `principal`, in scope and current.
    pub standing: bool,
    pub signed: Vec<u8>,
}

/// A person's or collective's standing in the space (link d), with the record that shows it. Only
/// `NotAMember` has no record to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub standing: MemberStanding,
    pub signed: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberStanding {
    Member,
    NotAMember,
    /// Held, and no existing member is shown to have admitted them.
    Unauthenticated,
    OtherSpace,
    Withdrawn,
}

impl MemberStanding {
    /// Why this standing counts zero; `None` for a member.
    pub(super) fn uncounted(self) -> Option<Uncounted> {
        match self {
            MemberStanding::Member => None,
            MemberStanding::NotAMember => Some(Uncounted::NotAMember),
            MemberStanding::Unauthenticated => Some(Uncounted::UnauthenticatedMembership),
            MemberStanding::OtherSpace => Some(Uncounted::SpaceMismatch),
            MemberStanding::Withdrawn => Some(Uncounted::Withdrawn),
        }
    }
}

/// What ties one key to people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTies {
    pub holder: KeyHolder,
    /// Whether the key still speaks for anyone: it was not closed or replaced. A former key still
    /// joins identities and still excludes, and gives no authority to act or to hold a seat.
    pub current: bool,
    /// The identities this key itself created.
    pub created: BTreeSet<ActionHash>,
    /// The identities a standing binding lets it act for. A right to act, not an identity.
    pub bindings: BTreeSet<ActionHash>,
    pub roster: RosterTie,
    /// The signed records these answers were read from. A tie without one is not a whole answer.
    pub proofs: Vec<Vec<u8>>,
}

/// What kind of party holds a key. Only a member's own key can count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyHolder {
    Member,
    ElohimAgent,
    SponsoredRunner,
}

/// What the participant roster says of a key (links a to c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RosterTie {
    Unnamed,
    /// More than one row claims the key, so it is nobody's.
    Contested,
    /// One row that both keys signed. `identity` is the authenticated fact from that row's chain
    /// root and handle to a `Human`, where one exists.
    Named {
        identity: Option<ActionHash>,
    },
}

impl RosterTie {
    /// The tie a roster reading makes, with the identity fact read for the row's lineage.
    pub fn from_reading(reading: &SignerReading, identity: Option<ActionHash>) -> Self {
        match reading {
            SignerReading::OneDevice { .. } => RosterTie::Named { identity },
            SignerReading::Contested { .. } => RosterTie::Contested,
            SignerReading::UnboundSigner => RosterTie::Unnamed,
        }
    }
}

/// The keys of one identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootKeys {
    pub keys: BTreeSet<Signer>,
    /// Other identities that are this one by a shared chain root or a rotation.
    pub same_as: BTreeSet<ActionHash>,
    /// The certificate that `keys` is the complete set, where the space holds one.
    pub certificate: Option<Vec<u8>>,
}

/// The people and collectives inside a collective.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Members {
    pub members: BTreeSet<ActionHash>,
    /// The certificate that `members` is the complete overlap, where the space holds one.
    pub certificate: Option<Vec<u8>>,
}
