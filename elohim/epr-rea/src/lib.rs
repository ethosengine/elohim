//! # elohim-epr-rea
//!
//! The REA/ValueFlows domain layer over EPR atoms — the value-chain fabric.
//!
//! Spec: `genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md`.
//!
//! Three planes, one mechanism (the ValueFlows levels, materialized):
//! - **Knowledge**: [`model::ProcessSpec`] — a recipe: stages, edges, meaningful joints.
//! - **Plan**: [`model::Intent`] / [`model::Commitment`] — desired and promised flows.
//! - **Observation**: [`model::FlowEvent`] — what actually happened, with `fulfills` /
//!   `satisfies` edges inside the hashed bytes.
//!
//! **Limits are bounds on promises.** A [`model::Commitment`] may declare a [`model::Bound`] —
//! a ceiling on itself — and the flows that discharge the promise (`fulfills`, the edge the DHT
//! spells `bounded_by`) are the same flows that accumulate against that ceiling. Crossing the
//! band edge or the limit is therefore an event against the *commitment*, derived by
//! [`fold::fulfillment`] as `elohim_epr::algedonic` evidence whose `bound_ref` is the
//! commitment's own CID, and projected per-promise by [`store::FlowStore::open_pain`]. A promise
//! that declared no bound is never in pain — honest absence, not a zero.
//!
//! **Stocks and flows** ([`stock`]) are the dynamics layer over the same events: a level with
//! what fills and drains it, plus the derived quantities that separate dynamic equilibrium from
//! silting (turnover time) and name overshoot before it is visible (the emission/absorption and
//! harvest/regeneration indices, and the respite/response controllability ratio). Where the
//! `Bound` above is a ceiling on a promise, a stock is the physics the promise sits inside —
//! Beer's regulator and Meadows' plant, in one crate. Derived like everything else here: a
//! stock is never stored, so two peers folding the same events mint the same stock with no
//! shared clock.
//!
//! **What enters from outside** ([`external`]) is the external-claim envelope a consuming app's
//! observation carries onto the observation plane (source as provenance, signature status, the
//! lowest reach, the governing offer's CID), and the offer declaration that governs it — pure
//! shapes; the offer's standing is read by `epr flow` from Steward verdicts.
//!
//! **Reading the whole** ([`way`]) is a lens over all of the above: authored questions, answered
//! from records that already exist, each answer opening to its record. Computed, never stored.
//!
//! **Who is acting** ([`actor`]) is a fourth, orthogonal record: an [`actor::ActorClaim`] is an
//! honor-system identity an agent registers *for itself, in flight*, session-scoped, superseded
//! by appending rather than by mutation. It is deliberately not a field on the records above —
//! attribution written about an actor after the fact cannot be disputed by the party it names,
//! and cannot be revised mid-run. Nothing here proves the claim; what it buys is that the claim
//! now EXISTS as an addressable record, so a later attestation has something precise to agree or
//! disagree with. Its store is a separate sidecar for a load-bearing reason: a reader that
//! consults identity must be able to fail to read it and still decide.
//! Beside the claim sit two further acts about it — a device's signature over a record and a
//! present agent's witness of a human — and [`participants`] keeps the tracked roster of which
//! devices speak for a human handle; none of it ever refuses an unsigned claim. [`standing`] is the
//! count over such identities: how many principals, not keys, stand behind a set of records.
//!
//! Resource is NOT an entity: anything content-addressed is a resource; resource *state*
//! is a pure fold over event history ([`fold`]). Granularity is scale-free here — what
//! *should* be metered is a governance decision bound via `.epr-meta`, never a constant
//! in this crate.
//!
//! The action vocabulary is [`elohim_epr::witness::ReaVerb`] — deliberately reused, not
//! a fourth REA action enum (reconciliation with the protocol schema enum is tracked in
//! the spec §8).

//! # Features
//!
//! `sidecar` (**default on**) — the `.eprfs/status/` append-only JSONL floor
//! ([`store::SidecarFlowStore`], [`actor::SidecarActorStore`]) and the crate's only `std::fs`
//! surface. Everything else here — the model atoms, the folds, the stock dynamics, the walk —
//! is pure. A consumer whose purity boundary is enforced by a test over its own dependency
//! graph (`elohim-ark-core`) takes this crate `default-features = false` and still speaks the
//! whole vocabulary; the crate that owns the I/O (`elohim-ark-supervisor`) turns the feature
//! back on and is the only ARK construction site of a sidecar store.

pub mod actor;
pub mod epistemic;
pub mod error;
pub mod external;
pub mod feedback;
pub mod feedback_capacity;
#[cfg(feature = "sidecar")]
pub mod feedback_store;
pub mod fold;
pub mod index;
pub mod model;
pub mod participants;
pub mod progress;
pub mod scope;
#[cfg(feature = "sidecar")]
mod sidecar;
pub mod standing;
pub mod stock;
pub mod store;
pub mod walk;
pub mod way;

#[cfg(feature = "sidecar")]
pub use actor::{decode_actor_records, SidecarActorStore};
pub use actor::{
    degenerate_did_key, degenerate_key_reason, parse_acting_participant, parse_agent_ref,
    parse_participant_ref, record_signing_message, refuse_degenerate_did_key, ActorClaim,
    ActorRecord, ActorStore, ActorWitness, AsOfBasis, MemoryActorStore, ParticipantRef,
    RecordSignature, SignatureVerifier, ROOT_COLLECTIVE_DECLARATION,
};
pub use epistemic::{
    cite_gate, classify, fold_standing, CanonizationRef, EpistemicStanding, EpistemicStatus,
    EpistemicThresholds, ReviewEvent,
};
pub use error::{FabricError, Result};
pub use external::{
    Disclosure, ExternalClaim, Externalities, HeldCapability, Inflow, OfferDeclaration,
    OfferDocument, RecipePin, SignatureStatus, Terms,
};
pub use fold::{fulfillment, level_evidence, resource_state, FulfillmentStatus, ResourceState};
pub use index::{
    ArcRange, FoldAttestation, FoldState, IndexError, IndexMeasure, ModelPin, RankingMethod,
    ReachBound, Retention, ShardManifest, SurfaceRule, VectorMetric, PRIVATE_CHAIN_KINDS,
};
pub use model::{
    atom_cid, edge_fp, AgentRef, Bound, Commitment, CommitmentState, Composition, DepEdge,
    EdgeSpec, EdgeStatus, FlowEvent, Governor, Intent, LimitSource, PinnedRef, Process,
    ProcessSpec, ResourceSpec, Sense, StageSpec, ValidatorRef,
};
pub use participants::{
    admitted_endpoints, endpoint_admission, standing_human, standing_human_pinned, verify_binding,
    verify_peer_endpoint, AdmittedEndpoint, EndpointAdmission, ParticipantRow, Roster,
    RosterStanding, RosterVia, SetAsideRow,
};
#[cfg(feature = "sidecar")]
pub use participants::{RosterTransaction, SidecarRoster};
pub use progress::{compose, recurring_return, Composed, Part, ProgressError};
pub use scope::{Containers, Scopes};
pub use stock::{
    coverage_time, respite_response, stock_over_window, stock_over_window_within, Stock,
    StockError, Window, Within,
};
#[cfg(feature = "sidecar")]
pub use store::{decode_flow_records, SidecarFlowStore};
pub use store::{FlowRecord, FlowStore, MemoryFlowStore};
pub use walk::{FlowWalk, Frontier, Lineage};
pub use way::{WayDeclaration, WayDocument};

// Re-export the shared vocabulary so consumers need no direct elohim-epr dep for it.
pub use elohim_epr::algedonic::{AlgedonicEvidence, AlgedonicKind};
pub use elohim_epr::witness::{Magnitude, ReaVerb};
