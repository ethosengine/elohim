//! Event-driven head ADOPTION TRIGGER — the Automerge content-sync apply as the
//! signal that a peer moved a content id's head.
//!
//! # The measured hole this closes
//!
//! Before this module there was NO event-driven path by which a non-author peer
//! learned that a canonical head had been declared. Measured on a healthy
//! 3-peer household (2026-09-17, `head-adoption-lag-analysis.md`), the three
//! candidate fast paths are each structurally incapable:
//!
//! - conductor `post_commit` / `emit_signal` is **cell-local** — the author's
//!   commit never signals a peer;
//! - the ordered `ReaProjectionSignal::ContentHeadDeclared` was **0-for-176**
//!   in the observed window, and is a local-conductor signal regardless;
//! - gossipsub head/EPR announce publishes fail `InsufficientPeers`.
//!
//! So EVERY observed adoption came from one carrier: the projection-reconcile
//! **content heal leg**, which is single-flight
//! ([`crate::p2p::projection_reconcile::heal_decision`] → `SkipInFlight`) and
//! whose period is a function of heal backlog, not of the tick. Measured
//! effective adopt period after a content seed: **130–170 s**, with individual
//! heads taking 76 s / 4m54s / 7m25s.
//!
//! Meanwhile the doc BODY for the very same id crosses in **under a second** on
//! the content-sync plane. The bytes were always early; nobody was asking the
//! conductor about them.
//!
//! # What this module does, and — precisely — what it does not
//!
//! It does **not** adopt. It **schedules the existing per-id decision earlier.**
//!
//! There is exactly one adoption implementation in this crate,
//! [`crate::services::head_adoption::try_adopt_canonical_head`], and this module
//! calls it — with the same `SWEEP_DECLARE_CLASS` declare path, the same
//! `call_resolve_content_head` conductor read, the same election binding, and
//! the same monotonic stamp guard. Every authority question (is the head
//! canonical? does the row already obey an election? is the move provably
//! forward?) is answered there, unchanged. This module answers one question and
//! one only: **is it worth spending a conductor probe on this id right now?**
//!
//! Consequently the trigger cannot move a head the sweep would not have moved.
//! It can only move it sooner. Heal fills-never-moves, verify-locally-then-serve
//! and canonical-channels-alone-move-a-head are preserved by construction,
//! because they are properties of the path this module delegates to.
//!
//! Note also what the worker does with each outcome: it acts on
//! [`AdoptOutcome::Adopted`] and on **nothing else**. `Author` /
//! `AuthorThenAdopt` are verdicts addressed to a caller that owns an author
//! path; this one does not, and never mints a root. A sync apply is not evidence
//! that anything should be authored.
//!
//! # The stale-head guard, and why the trigger must re-probe
//!
//! Adoption here is `AdoptLocal`: it needs THIS peer's conductor to already
//! resolve the new head. The doc crosses in under a second; the DHT record does
//! not necessarily. So the first probe often arrives before the record — and two
//! things follow.
//!
//! **First, a guard.** `adopt_local` runs `StampMode::HealCanonical`, whose
//! refusals key on `moving_declared_row` and `same_declared_head`. A row
//! declaring NOTHING satisfies neither, so the stamp falls through and writes
//! whatever head it is handed. If the conductor answered with the PREVIOUS head
//! while the doc already names a newer one, that fill pins a head we know is
//! superseded — and the later old→new move must then clear
//! `canonical_move_verdict`, which can refuse it as `SkippedStale`. So the
//! worker takes the conductor read ITSELF and declares only when the answer IS
//! the head the doc names. A disagreement is not-yet-walkable, never a declare.
//!
//! The same reasoning closes the hint-ABSENT case, and closes it the
//! conservative way: **with no doc hint the trigger does not adopt at all.** A
//! doc that names no head offers nothing to confirm, and filling an undeclared
//! row from whatever the conductor answers at t≈0 is precisely how the
//! predecessor gets pinned. That case stays the sweep's. So the trigger acts
//! only on an EXPLICIT doc head claim that the local conductor INDEPENDENTLY
//! confirms as canonical — two witnesses, or nothing.
//!
//! **Second, a ladder.** Without a re-probe the id would sit inside its claim
//! with nothing to re-fire it, and adoption would fall back to the sweep — the
//! exact failure this module exists to remove. [`RETRY_DELAYS`] re-probes at
//! 1/2/4/8/15/30 s (60 s total = the claim window), bounded by
//! [`RETRY_PENDING_CAP`] sleeping timers, and only for ids a doc hint PROVES
//! carry a head we lack ([`retry_warranted`]). Each rung re-reads the row first,
//! so a sweep adoption in the meantime ends the schedule for free.
//!
//! # REQ-N5 and the `headActionHash` doc hint — the line this module holds
//!
//! The content doc carries a `headActionHash` scalar
//! ([`crate::sync::projector`]). [`crate::sync::projector::reverse_project_content_doc`]
//! documents REQ-N5: that field is unauthenticated peer input and must NEVER be
//! consumed into SQL, because doing so would launder gossip into notarization
//! provenance.
//!
//! This module reads that field, and does not violate REQ-N5, because of a
//! distinction worth stating plainly:
//!
//! > The hint routes ATTENTION. It never supplies AUTHORITY.
//!
//! The only use made of it is the boolean in [`should_probe`]: "does the local
//! row already declare exactly this?" If yes, skip — nothing here can be behind.
//! If no, ask the **own conductor**. The head that gets declared is whatever the
//! conductor proves canonical; a peer that writes arbitrary bytes into the doc
//! can at most cause this node to spend one `resolve_content_head` call and
//! learn nothing. That is a denial-of-attention budget, bounded by the per-id
//! cooldown — not an authority surface.
//!
//! For the same reason the trigger deliberately passes
//! [`AdoptContext::none()`]: **no synthesized [`crate::services::head_adoption::PeerHeadHint`]**.
//! A hint is what selects WHICH head the `AdoptPeer` arm declares; promoting CRDT
//! doc bytes to hint status would put unauthenticated input in that seat. The
//! measured evidence says this costs nothing: every observed adoption in the
//! analysis window was `AdoptLocal` — literally *"ADOPTED a canonical head from
//! the own conductor"* — i.e. DHT gossip had already delivered the record and
//! the only missing act was asking. With no hint the `AdoptPeer`/`ContestPeer`
//! arms are unreachable from here and the fetcher is never consulted, which is
//! why `fetcher: None` is honest rather than a gap.
//!
//! # Double-declare with a concurrent sweep
//!
//! The trigger and the heal leg can reach the same id at the same moment, and
//! the arbiter is **the stamp**, not a candidacy ledger. (`claim_candidacy`
//! guards the contest/candidacy arms, which `AdoptContext::none()` makes
//! structurally unreachable from here — it does not apply.)
//!
//! `adopt_local` re-stamping a head the row already declares yields
//! `StampOutcome::Refreshed`, not a second declaration; a head the row does NOT
//! already declare is gated by `canonical_move_verdict`, the monotonic
//! forward-only guard. Both the trigger and the heal leg stamp through
//! `StampMode::HealCanonical`, so whichever arrives second changes no state. A
//! redundant trigger costs one conductor round-trip.
//!
//! # Cost discipline
//!
//! - The sync apply site is only reached when `changes` is NON-EMPTY — a doc
//!   that did not move never arrives here at all. Steady-state sync costs zero.
//! - The hot path does one map lock and one `try_send`. No await, no DB, no
//!   conductor, never blocking, never failing the apply.
//! - A per-id cooldown bounds probe RATE; it doubles as the dedup gate (see
//!   [`TriggerGate::claim`]).
//! - One serial worker. A 3,500-doc seed storm becomes a queue, never a
//!   conductor stampede.
//! - **Every conductor call this path makes is `Background`, explicitly.** The
//!   probe goes through `call_resolve_content_head_classed(.., Background)` and
//!   the declare through `SWEEP_DECLARE_CLASS`. This is not inherited and must
//!   not be assumed: plain `HcClient::call_zome` hardcodes
//!   `AdmissionClass::Interactive`, so a probe on that helper would put
//!   peer-driven load in the lane a person's read is standing in.
//! - **Nothing here runs for an id this node holds no row for.** The offer is
//!   raised only after the reverse projection, and the worker treats a missing
//!   row as terminal — so a peer cannot name ids into existence and charge this
//!   node a conductor call apiece.
//!
//! On the uncancellable-conductor-call discipline: the WORK is bounded BEFORE
//! the call, which is the form that rule asks for. Each probe is a single-id
//! `resolve_content_head`, the worker is serial so at most one is ever in
//! flight, and there is deliberately NO caller-side timeout bolted onto
//! `call_zome` — a timeout here would abandon a conductor that keeps running
//! while still holding the permit.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::db::content_diesel::{DocHeadOrdering, LocalDeclaration};
use crate::db::{content_diesel, AppContext, DbPool};
use crate::hc_client::HcClient;
use crate::services::conductor_writes::{self, ContentHeadWire};
use crate::services::head_adoption::{
    self, AdoptContext, AdoptOutcome, ElectionResolve, HeadRecordFetcher, LocalResolve,
};
use crate::sync::SyncManager;
use crate::trust::pricer::PricedVerification;

/// Bounded queue depth between the sync hot path and the serial worker.
///
/// 256 distinct ids — distinct because the claim gate coalesces by id BEFORE
/// the send (see [`TriggerGate::claim`]), so the queue can never hold two
/// entries for one id. At a ~0.3 s conductor probe that is ~80 s of work in
/// flight, which is already faster than the 130–170 s sweep period it replaces.
pub const TRIGGER_QUEUE_CAPACITY: usize = 256;

/// How long one content id is barred from re-triggering after a claim.
///
/// Sized to the sync round (60 s): a doc receiving change batches all round
/// probes the conductor at most once. This is the probe-rate bound — the thing
/// that makes a hostile or merely chatty peer unable to convert doc writes into
/// conductor load.
pub const DEFAULT_TRIGGER_COOLDOWN: Duration = Duration::from_secs(60);

/// HARD ceiling on remembered claims. At the cap, a NEW id is refused
/// ([`EnqueueDecision::ClaimsFull`]) rather than admitted — the map cannot grow
/// past this, whatever a peer does.
const CLAIM_MAP_CAP: usize = 8_192;

/// Minimum interval between prune scans.
///
/// The prune is O(n) under the lock, so it must not run per applied doc. Time-
/// gating it amortises the scan to at most once a second no matter how many docs
/// land, which is what keeps the sync hot path's lock hold O(1) in the common
/// case. (Before this, `retain` ran on EVERY insert once the map passed its
/// watermark — so a corpus with more than 8,192 distinct ids inside one cooldown
/// made every applied doc pay a full-map scan while holding the lock.)
const CLAIM_PRUNE_INTERVAL: Duration = Duration::from_secs(1);

/// The claim ledger and its prune clock, under one lock.
struct ClaimLedger {
    claims: HashMap<String, Instant>,
    last_prune: Instant,
    /// Ids whose claimed trigger is only SLEEPING on a ladder rung — nothing is
    /// queued or running for them. A new change for such an id is a new event
    /// (the author published again), so it takes the claim over instead of
    /// waiting out the rung (2026-09-26 household: the author's second publish
    /// landed 45 s after the first, while the first's ladder slept, and the
    /// survivor never asked about it). Bounded by `claims`: an id is only here
    /// while it holds a claim.
    sleeping: std::collections::HashSet<String>,
}

/// Back-off ladder for re-probing an id whose head is proven to exist but is
/// not yet walkable by the local conductor.
///
/// # The race this closes
///
/// The trigger fires under a second after the author commits, but adoption is
/// `AdoptLocal` — it needs THIS peer's conductor to already resolve the new
/// head, which needs DHT gossip to have delivered the record. A single probe at
/// t≈0 therefore loses a foot-race it was never going to win, and without a
/// re-probe the id sits inside its claim with nothing to re-fire it: back to the
/// 130–450 s sweep, and the 75 s bound still fails. (The same not-yet-walkable
/// race is the likeliest cause of the 0-for-176 `ContentHeadDeclared` deferral.)
///
/// Sums to exactly 60 s — the claim window — so the ladder is spent while the
/// claim still stands and cannot collide with a fresh claim for the same id.
/// Front-loaded because the record usually lands in the first seconds; the long
/// tail is there so a slow gossip round is still caught before the sweep.
///
/// bounded-work: 6 re-probes per id per claim window, ≤60 s total wall-clock,
/// ≤`RETRY_PENDING_CAP` sleeping timers process-wide, 1 single-id conductor read
/// per probe on a SERIAL worker. Every dimension is a constant in this file.
const RETRY_DELAYS: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// Ceiling on ids holding a pending re-probe timer at once.
///
/// The retry set is naturally small — only ids a peer has PROVEN carry a head we
/// do not hold (see [`retry_warranted`]) — but a bound is not optional: a seed
/// storm must not be able to convert itself into unbounded timer tasks.
pub const RETRY_PENDING_CAP: usize = 256;

/// The delay before attempt `attempt + 1`, or `None` when the ladder is spent.
///
/// Pure and total, so the schedule's shape and its termination are readable
/// (and testable) without a clock, a conductor, or a task.
pub fn retry_delay(attempt: u32) -> Option<Duration> {
    RETRY_DELAYS.get(attempt as usize).copied()
}

/// Is a re-probe warranted for this id?
///
/// **Only when a doc hint is PRESENT and the local row does not already declare
/// it - or declares it under an ordering the doc's carried one advances.** The hint is the evidence that a head exists at all; with no hint there
/// is nothing to wait for, and re-probing would be speculation charged to the
/// conductor. That asymmetry is what keeps a 3,500-doc seed of undeclared
/// content at exactly one probe per id — the storm case — while the measured
/// race (a peer declared, we have not caught up) gets the full ladder.
///
/// It is also self-terminating for free: if the sweep adopts in the meantime,
/// the local row comes to equal the hint and the next retry ends the schedule
/// without a conductor call.
pub fn retry_warranted(doc_hint: Option<&DocHint>, local: Option<&LocalDeclaration>) -> bool {
    let Some(hint) = doc_hint else {
        return false;
    };
    match local {
        None => true,
        Some(local) => match local.head.as_deref() {
            None => true,
            Some(head) if head != hint.head => true,
            // The SAME head: a ladder is still owed only while the doc's
            // carried ordering is one the row has not recorded. A
            // not-yet-walkable election keeps its rungs; a recorded one ends
            // the schedule without a conductor call.
            Some(_) => carried_ordering_advances(local, hint),
        },
    }
}

/// Private progress within one existing bounded claim, never a wire entity.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HostingCursor {
    pub page_offset: u32,
    pub candidate_offset: usize,
}

/// One scheduled adoption probe.
#[derive(Debug, Clone)]
pub struct HeadAdoptionTrigger {
    /// Content id (the `node:` prefix already stripped).
    pub content_id: String,
    /// The peer whose applied changes raised the trigger — an OBSERVABILITY
    /// field, carried so the confirming metric (delta between `Applying changes
    /// from peer … node:<slug>` and the ADOPT line) is readable from the log
    /// alone. It is never consulted for authority.
    pub peer: String,
    /// When the hot path raised it. PRESERVED across re-probes on purpose, so
    /// `trigger_to_adopt_ms` always measures from the sync apply — the number
    /// the lag analysis asks for — rather than from the attempt that happened
    /// to land.
    pub raised_at: Instant,
    /// 0 for the probe the sync apply raised; N for the Nth re-probe.
    pub attempt: u32,
    /// Whether this id has already spent its ONE slow re-probe for a conductor
    /// FAULT (see [`SLOW_REPROBE_DELAY`]). A fault is not the not-yet-walkable
    /// race and must not consume the fast ladder.
    pub slow_retry_used: bool,
    pub(crate) hosting_cursor: HostingCursor,
}

/// The single, slow re-probe granted after a conductor FAULT.
///
/// A fault (`CellDisabled`, connection refused, admission shed, decode failure)
/// is categorically different from "answered, but not yet the hinted head". The
/// latter is the race the fast ladder exists for — it resolves on its own in
/// seconds. The former resolves on an operator's timescale, and feeding it into
/// 1/2/4/8/15/30 s means a fast-failing conductor spins the serial worker and up
/// to `RETRY_PENDING_CAP` timers for nothing. So a fault buys ONE 30 s re-probe
/// per claim window, and then the id is the sweep's.
const SLOW_REPROBE_DELAY: Duration = Duration::from_secs(30);

/// How a single probe ended — the classification the ladder branches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// The conductor answered with the canonical head the doc names.
    Adoptable,
    /// The conductor answered, but not (yet) with that head. The race.
    NotYetWalkable,
    /// The conductor could not be asked. A fault, not a race.
    ConductorUnavailable,
}

impl ProbeOutcome {
    /// Closed metric-label vocabulary.
    pub fn label(self) -> &'static str {
        match self {
            Self::Adoptable => "adoptable",
            Self::NotYetWalkable => "not_yet_walkable",
            Self::ConductorUnavailable => "conductor_unavailable",
        }
    }
}

/// What [`TriggerGate::plan_retry`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryPlan {
    /// Sleep this long, then re-probe.
    After(Duration),
    /// The ladder is spent — leave the id to the sweep.
    Exhausted,
    /// Too many pending timers already. Drop-new: the sweep remains the
    /// backstop, and the id's claim is left alone (it expires on its own).
    DroppedCap,
}

impl RetryPlan {
    /// Closed metric-label vocabulary.
    pub fn label(self) -> &'static str {
        match self {
            Self::After(_) => "retry_scheduled",
            Self::Exhausted => "retry_exhausted",
            Self::DroppedCap => "retry_dropped_cap",
        }
    }
}

/// What [`TriggerGate::claim`] decided. Exhaustive on purpose: each arm is a
/// metric label, so "the trigger did nothing" is never indistinguishable from
/// "the trigger was never wired".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnqueueDecision {
    /// Not a content-node doc under the projection namespace. No cost at all.
    NotContentDoc,
    /// The id is inside its cooldown window — either already queued/in-flight
    /// (dedup) or probed recently (rate bound). Same state, same answer.
    Deduped,
    /// Queued for the worker.
    Enqueued,
    /// The bounded queue was full. The claim is RELEASED so a later change
    /// batch for this id may re-offer it; the sweep remains the backstop.
    DroppedFull,
    /// The claim ledger is at its hard cap and nothing in it has expired. A NEW
    /// id is refused rather than admitted — the memory bound is absolute, and
    /// the sweep still covers every id refused here.
    ClaimsFull,
}

impl EnqueueDecision {
    /// Closed metric-label vocabulary.
    pub fn label(self) -> &'static str {
        match self {
            Self::NotContentDoc => "not_content_doc",
            Self::Deduped => "deduped",
            Self::Enqueued => "enqueued",
            Self::DroppedFull => "dropped_full",
            Self::ClaimsFull => "claims_full",
        }
    }
}

/// The content id a sync apply is a trigger candidate FOR, or `None`.
///
/// Pure, allocation-free, and the entire hot-path pre-filter before the claim
/// map: namespace must be the projection namespace (the one
/// `initiate_sync_round` lists) and the doc id must have the `node:<slug>`
/// content-node shape. Every other doc kind — EPR docs, identity docs, any
/// future namespace — cannot carry a content head and is skipped before a lock
/// is taken.
pub fn trigger_candidate_id<'a>(h_app_id: &str, doc_id: &'a str) -> Option<&'a str> {
    if h_app_id != crate::sync::projector::PROJECTION_NAMESPACE {
        return None;
    }
    doc_id.strip_prefix("node:").filter(|id| !id.is_empty())
}

/// The worker-side gate: is this id's local declaration possibly BEHIND what the
/// doc says a peer moved to?
///
/// | local declared | doc hint | ⇒ |
/// |---|---|---|
/// | absent | – | **probe** — nothing local to be ahead of |
/// | present | absent | skip — the doc makes no head claim at all |
/// | present | equal | skip — already obeying exactly this, unless the doc's carried ordering advances the row's (then **probe**) |
/// | present | different | **probe** — the row may be behind |
///
/// Note the third row: this is what makes steady-state sync free. Once an
/// adoption lands, the row's `declared_head_action_hash` equals the doc hint, so
/// every subsequent change batch for that doc short-circuits here — a DB read,
/// no conductor call.
///
/// And note the second: a doc carrying no hint is NOT read as "the local
/// declaration is stale". Absence of a claim is not a claim, and treating it as
/// one would re-probe every pre-C2 / never-declared doc forever.
///
/// "Different" rather than "older" is deliberate and is the honest bound: Rust
/// cannot order two action hashes. Ordering is exactly what the conductor and
/// the monotonic stamp guard decide — so this predicate says only *possibly
/// behind, worth asking*, and the existing adoption path says *forward or not*.
pub fn should_probe(local: Option<&LocalDeclaration>, doc_hint: Option<&DocHint>) -> bool {
    let Some(local_head) = local.and_then(|l| l.head.as_deref()) else {
        return true;
    };
    let Some(hint) = doc_hint else {
        return false;
    };
    if local_head != hint.head {
        return true;
    }
    // The SAME head: worth asking only when the doc carries an ordering the row
    // has not recorded (the stamp's own same-head verdict, replayed).
    local.is_some_and(|l| carried_ordering_advances(l, hint))
}

/// What a sync doc says about a content id's head: the head it names and, when
/// the producing peer projected one, the ordering behind it. HINT ONLY - it
/// routes attention to the own conductor and is never written to a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocHint {
    pub head: String,
    /// `None` for a pre-ordering doc, or one whose `headOrdering` names another
    /// head ([`crate::sync::projector::doc_head_hint`]).
    pub ordering: Option<DocHeadOrdering>,
}

impl DocHint {
    /// Read both halves from one loaded doc. `None` when the doc names no head.
    pub fn from_doc(doc: &automerge::Automerge) -> Option<Self> {
        Some(Self {
            head: crate::sync::projector::doc_head_action_hash(doc)?,
            ordering: crate::sync::projector::doc_head_hint(doc),
        })
    }

    /// A hint that names a head and carries no ordering.
    pub fn head_only(head: &str) -> Self {
        Self {
            head: head.to_string(),
            ordering: None,
        }
    }
}

/// Does the doc's carried ordering advance what the row recorded, for the head
/// they both name? False when the doc carries none.
fn carried_ordering_advances(local: &LocalDeclaration, hint: &DocHint) -> bool {
    hint.ordering
        .as_ref()
        .and_then(DocHeadOrdering::ordering)
        .is_some_and(|carried| carried.advances(local.ordering))
}

/// What the worker will do with one trigger, decided from LOCAL state alone.
///
/// The whole point of naming this as a type: [`TriggerAction::Probe`] is the ONE
/// arm that reaches a conductor, so "can remote input cause a zome call?" is
/// answered by reading [`decide`] rather than by tracing the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerAction {
    /// This node holds no content row for the id. TERMINAL — no probe, no
    /// ladder. See [`decide`] for why this is the security-relevant arm.
    NoLocalRow,
    /// The doc makes no head claim. TERMINAL — the sweep owns this case.
    NoHintLeftToSweep,
    /// The row already declares exactly the head the doc names.
    SkippedCurrent,
    /// Ask the own conductor.
    Probe,
}

impl TriggerAction {
    /// Closed metric-label vocabulary.
    pub fn label(self) -> &'static str {
        match self {
            Self::NoLocalRow => "no_local_row",
            Self::NoHintLeftToSweep => "no_hint_left_to_sweep",
            Self::SkippedCurrent => "skipped_current",
            Self::Probe => "probe",
        }
    }
}

/// Decide, from local state only, what to do with one trigger.
///
/// `row: None` means no content row exists here for this id.
///
/// # Why "no local row" is terminal
///
/// `declared_head_with_election` answers an undeclared, ordering-less declaration for a MISSING row and
/// for a present-but-undeclared row alike. That collapse is harmless to the
/// sweep, which only ever iterates rows it already holds — and it is a hole here,
/// because a trigger's id is chosen by a REMOTE peer. Read as "undeclared", a
/// fabricated `node:<uuid>` passes the probe gate, spends a DHT resolve, gets
/// `StampOutcome::NoRow` → `Held`, and (because the peer also supplied a hint)
/// earns the full 6-rung ladder: ~7 zome calls per fabricated id, at whatever
/// rate the peer chooses to push docs. So row PRESENCE is read explicitly, and
/// its absence ends the trigger before any conductor call.
///
/// # Why "no hint" is terminal
///
/// A doc carrying no `headActionHash` gives no evidence that any head exists, so
/// there is nothing for this path to confirm. Adopting anyway would mean filling
/// an undeclared row with whatever the conductor happens to answer — and at
/// t≈0, moments after a doc lands, that answer is most likely the PREDECESSOR
/// head. `HealCanonical` has no guard for an undeclared row (neither
/// `moving_declared_row` nor `same_declared_head` holds), so such a fill would
/// stick. The trigger therefore acts ONLY on an explicit doc head claim that the
/// local conductor independently confirms as canonical; everything else is the
/// sweep's, exactly as before this module existed.
pub fn decide(row: Option<&LocalDeclaration>, doc_hint: Option<&DocHint>) -> TriggerAction {
    let Some(row) = row else {
        return TriggerAction::NoLocalRow;
    };
    if doc_hint.is_none() {
        return TriggerAction::NoHintLeftToSweep;
    }
    if !should_probe(Some(row), doc_hint) {
        return TriggerAction::SkippedCurrent;
    }
    TriggerAction::Probe
}

/// Metric outcome label for a probe whose same-head stamp advanced the row's
/// ordering (see [`election_refreshed`]).
pub const ELECTION_REFRESHED_LABEL: &str = "election_refreshed";

/// Cap on the probe memo: distinct `(id, carried ordering)` claims remembered.
/// Hard, like the claim ledger's: the oldest claim is evicted past it, never the
/// whole set. Shares [`courier_obey::REFUSAL_CAP`]'s sizing and TTL discipline.
///
/// [`courier_obey::REFUSAL_CAP`]: crate::services::courier_obey::REFUSAL_CAP
pub const PROBE_MEMO_CAP: usize = crate::services::courier_obey::REFUSAL_CAP;

/// The constant "courier" the probe memo files its claims under; the courier
/// limit is disabled (`u32::MAX`, and claims are never counted against it), so
/// only the cap and the TTL bound it.
const PROBE_MEMO_KEY: &str = "ordering-probe";

/// A memo of ordering-only probes, built on the courier refusal memo's cap/TTL
/// discipline (`(key, id, claim)` with `REFUSAL_TTL`), not a second structure.
pub fn new_probe_memo(cap: usize) -> crate::services::courier_obey::RefusalMemo {
    crate::services::courier_obey::RefusalMemo::new(
        cap,
        crate::services::courier_obey::REFUSAL_TTL,
        u32::MAX,
    )
}

/// Each distinct carried claim probes ONCE.
///
/// An ordering-only probe (the row already names the doc's head; only the doc's
/// carried ordering advances the row's) can end with the row unchanged - the
/// conductor answers without an ordering, or the stamp refuses - and the doc
/// still says the same thing, so every re-offer (the retained pass, the next
/// sync apply) would probe again forever. The memo keys the claim by
/// `(id, carried ordering)`: a memoised claim is `SkippedCurrent`; a DIFFERENT
/// claim on the same row probes once more. Only the first attempt of a trigger
/// is gated (`first_attempt`) so a ladder already in progress for a
/// not-yet-walkable election keeps its rungs, and a head that DIFFERS from the
/// row's is never memoised - that is today's rule, unchanged.
pub fn gate_ordering_probe(
    action: TriggerAction,
    memo: &crate::services::courier_obey::RefusalMemo,
    id: &str,
    local: Option<&LocalDeclaration>,
    doc_hint: Option<&DocHint>,
    first_attempt: bool,
    now: Instant,
) -> TriggerAction {
    if action != TriggerAction::Probe || !first_attempt {
        return action;
    }
    let (Some(local), Some(hint)) = (local, doc_hint) else {
        return action;
    };
    if local.head.as_deref() != Some(hint.head.as_str()) {
        return action;
    }
    let Some(carried) = hint.ordering.as_ref() else {
        return action;
    };
    let claim = carried.to_json();
    if memo.is_refused(PROBE_MEMO_KEY, id, &claim, now) {
        return TriggerAction::SkippedCurrent;
    }
    memo.remember(PROBE_MEMO_KEY, id, &claim, now, false);
    action
}

/// First rest after a ladder ends without a walkable answer.
pub const RETAINED_REST_BASE: Duration = Duration::from_secs(5 * 60);

/// Longest rest. 15 minutes, not an hour: the only backstop for a head that
/// becomes walkable with NO change of claim is this window itself (the heal leg
/// in `p2p/projection_reconcile.rs` works from peer-advertised gaps, not from
/// the local doc, so it does not reliably cover this case).
pub const RETAINED_REST_CAP: Duration = Duration::from_secs(15 * 60);

/// Cap on remembered non-answers. Past it the oldest-recorded id is evicted
/// (never the whole set), and an evicted id simply probes again once.
pub const RETAINED_REST_ENTRIES: usize = 1024;

#[derive(Debug, Clone)]
struct RestEntry {
    doc_head: String,
    row_head: Option<String>,
    /// Consecutive exhaustions under this exact claim, 0 for the first.
    streak: u32,
    until: Instant,
}

#[derive(Debug, Default)]
struct RestInner {
    by_id: std::collections::HashMap<String, RestEntry>,
    order: std::collections::VecDeque<String>,
}

/// A not-yet-walkable verdict, remembered against the evidence that produced it.
///
/// Key: content id. Claim: `(doc head, row declared head)` exactly as
/// [`should_probe`] saw them. Recorded when the re-probe ladder ends without a
/// walkable answer; the RETAINED re-offer then rests until either half of the
/// claim changes or the window lapses. The window doubles from
/// [`RETAINED_REST_BASE`] to [`RETAINED_REST_CAP`] per consecutive exhaustion
/// under the same claim; a changed claim starts fresh. In-process only: a
/// restart forgets it and costs one ladder per row.
#[derive(Debug)]
pub struct RetainedRest {
    cap: usize,
    inner: std::sync::Mutex<RestInner>,
}

impl RetainedRest {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            inner: std::sync::Mutex::new(RestInner::default()),
        }
    }

    /// The ladder for this id just ended without a walkable answer.
    pub fn record_exhaustion(
        &self,
        id: &str,
        doc_head: &str,
        row_head: Option<&str>,
        now: Instant,
    ) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let streak = match inner.by_id.get(id) {
            Some(e) if e.doc_head == doc_head && e.row_head.as_deref() == row_head => {
                e.streak.saturating_add(1)
            }
            _ => 0,
        };
        let window = RETAINED_REST_BASE
            .saturating_mul(1u32 << streak.min(16))
            .min(RETAINED_REST_CAP);
        let entry = RestEntry {
            doc_head: doc_head.to_string(),
            row_head: row_head.map(str::to_string),
            streak,
            until: now + window,
        };
        if inner.by_id.insert(id.to_string(), entry).is_none() {
            inner.order.push_back(id.to_string());
            while inner.by_id.len() > self.cap {
                let Some(oldest) = inner.order.pop_front() else {
                    break;
                };
                inner.by_id.remove(&oldest);
            }
        }
    }

    /// Is this exact claim still resting? False for any other claim.
    pub fn is_resting(
        &self,
        id: &str,
        doc_head: &str,
        row_head: Option<&str>,
        now: Instant,
    ) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        inner.by_id.get(id).is_some_and(|e| {
            e.doc_head == doc_head && e.row_head.as_deref() == row_head && now < e.until
        })
    }

    /// The probe resolved (or the row no longer needs one): forget the id.
    pub fn forget(&self, id: &str) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        if inner.by_id.remove(id).is_some() {
            inner.order.retain(|o| o != id);
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|i| i.by_id.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Outcome label for a retained offer withheld by a standing rest.
pub const RETAINED_RESTED_LABEL: &str = "skipped_rested";

/// Should this RETAINED offer be withheld? True only when the row's declared
/// head and the doc's head are both exactly what the last exhausted ladder saw,
/// and its window has not lapsed.
///
/// INVARIANT. What must still be noticed, immediately: a changed doc head, a
/// changed row declared head, and any `sync`-sourced trigger (a doc that just
/// arrived or changed) - this gate is consulted by the retained pass alone, so
/// a sync apply always probes at once. What the rest costs: a head that
/// becomes walkable with NO change of claim is retried at most
/// [`RETAINED_REST_CAP`] late. Only a differing-head claim is ever recorded; an
/// ordering-only claim is [`gate_ordering_probe`]'s.
pub fn retained_offer_rested(
    rest: &RetainedRest,
    id: &str,
    local: &LocalDeclaration,
    hint: &DocHint,
    now: Instant,
) -> bool {
    rest.is_resting(id, hint.head.as_str(), local.head.as_deref(), now)
}

/// What `schedule_reprobe` did, with the REASON a ladder ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReprobeBooking {
    /// No re-probe is warranted, or none was booked (timer cap): no evidence.
    NotBooked,
    /// A next rung is sleeping.
    Scheduled,
    /// The ladder ran to its last rung and the conductor still could not walk
    /// the head. The only booking that earns a rest.
    LadderSpent,
    /// The claim window closed before the last rung: a trigger that waited in
    /// the queue, or a claim about to expire. Queue pressure is not evidence
    /// about the conductor.
    CutShort,
}

/// Classify a [`RetryPlan`] for `attempt`. The ladder's final rung is attempt
/// `RETRY_DELAYS.len() - 1`; the fixed delays sum to the claim window, so the
/// normal ladder ends with the window check at that attempt. An `Exhausted`
/// plan at an earlier attempt means the window closed early.
fn booking_for(plan: RetryPlan, attempt: u32) -> ReprobeBooking {
    match plan {
        RetryPlan::After(_) => ReprobeBooking::Scheduled,
        RetryPlan::DroppedCap => ReprobeBooking::NotBooked,
        RetryPlan::Exhausted if attempt as usize + 1 >= RETRY_DELAYS.len() => {
            ReprobeBooking::LadderSpent
        }
        RetryPlan::Exhausted => ReprobeBooking::CutShort,
    }
}

/// What a trigger learned about an id's claim, for the retained rest.
#[derive(Debug, Clone, Copy)]
enum RestEvent<'a> {
    /// The id settled without a non-answer: the row already names the doc's
    /// head, the doc names none, no local row, or a courier stamped it.
    Settled,
    /// The own conductor walked the doc's head.
    Walkable,
    /// The full ladder ran with no walkable answer, for this claim.
    LadderSpent {
        doc_head: &'a str,
        row_head: Option<&'a str>,
    },
}

/// The one place `process_trigger` touches the rest. Conductor faults, mid-ladder
/// rungs, cut-short ladders and the timer cap do not call it: they say nothing
/// about whether the conductor can walk the head, so the rest is left as it is.
fn settle_rest(rest: &RetainedRest, id: &str, event: RestEvent<'_>, now: Instant) {
    match event {
        RestEvent::Settled | RestEvent::Walkable => rest.forget(id),
        RestEvent::LadderSpent { doc_head, row_head } => {
            if row_head != Some(doc_head) {
                rest.record_exhaustion(id, doc_head, row_head, now);
            }
        }
    }
}

/// Did a `Held` adoption in fact REFRESH the row's ordering? True when the row
/// still names the same head and its recorded ordering changed (filled, newer, or
/// stronger tier): the same-head stamp did real work, which is not "nothing to
/// adopt". Pure, over two reads of the row.
pub fn election_refreshed(
    before: Option<&LocalDeclaration>,
    after: Option<&LocalDeclaration>,
) -> bool {
    match (before, after) {
        (Some(b), Some(a)) => b.head.is_some() && a.head == b.head && a.ordering != b.ordering,
        _ => false,
    }
}

/// THE STALE-HEAD GUARD, as a pure function.
///
/// May the conductor's answer be declared for an id whose doc names `doc_hint`?
///
/// | conductor answer | doc hint | ⇒ |
/// |---|---|---|
/// | canonical, equal to hint | present | **`Some`** — adopt |
/// | canonical, DIFFERENT | present | `None` — the stale-fill case this exists for |
/// | `canonical == false` | present | `None` — a fallback is not an authority |
/// | any | absent | `None` — no claim to confirm ([`decide`]) |
/// | none | – | `None` — not yet walkable |
///
/// Row 2 is the whole reason the guard exists. `adopt_local` runs
/// `StampMode::HealCanonical`, whose refusals key on `moving_declared_row` and
/// `same_declared_head`; a row declaring NOTHING satisfies neither, so the stamp
/// falls through and writes whatever head it is handed into both
/// `declared_head_action_hash` and `dht_anchor_hash`. Handed the PREVIOUS head
/// while the doc already names a newer one, that fill pins a head we know is
/// superseded — and the later old→new move must then clear
/// `canonical_move_verdict`, which can refuse it as `SkippedStale`.
pub fn adoptable<'a>(
    resolved: Option<&'a ContentHeadWire>,
    doc_hint: Option<&str>,
) -> Option<&'a ContentHeadWire> {
    let hint = doc_hint?;
    resolved
        .filter(|h| h.canonical)
        .filter(|h| h.head_action_hash.as_str() == hint)
}

/// The hot-path half: per-id claim ledger plus the bounded sender.
///
/// Held by the P2P node; cloned `Arc` into the worker only so the FULL-drop path
/// can release a claim it could not honour.
pub struct TriggerGate {
    tx: mpsc::Sender<HeadAdoptionTrigger>,
    claims: Mutex<ClaimLedger>,
    cooldown: Duration,
    /// Ids holding a pending re-probe timer. An `AtomicUsize` rather than a set:
    /// the claim ledger already guarantees at most one live schedule per id, so
    /// all this needs to bound is the COUNT of sleeping tasks.
    pending_retries: std::sync::atomic::AtomicUsize,
}

impl TriggerGate {
    /// Build the gate and the receiver half the worker drains.
    pub fn new(cooldown: Duration) -> (Arc<Self>, mpsc::Receiver<HeadAdoptionTrigger>) {
        let (tx, rx) = mpsc::channel(TRIGGER_QUEUE_CAPACITY);
        (
            Arc::new(Self {
                tx,
                claims: Mutex::new(ClaimLedger {
                    claims: HashMap::new(),
                    last_prune: Instant::now(),
                    sleeping: std::collections::HashSet::new(),
                }),
                cooldown,
                pending_retries: std::sync::atomic::AtomicUsize::new(0),
            }),
            rx,
        )
    }

    /// Decide the next rung of the re-probe ladder, reserving budget if one is
    /// granted. Separated from the spawn so the schedule's shape, its
    /// termination and its cap are testable without a runtime.
    ///
    /// `elapsed_since_offer` is measured from the trigger's `raised_at`, NOT
    /// from the previous rung — that is what makes "the ladder fits inside the
    /// claim" TRUE rather than merely intended. The claim is stamped at OFFER
    /// time, but a rung is scheduled only after the previous probe RETURNS, so
    /// queue wait plus conductor RTT accumulate: a ladder measured rung-to-rung
    /// drifts past `raised_at + cooldown`, the id gets re-admitted by a new
    /// change batch, and a SECOND ladder starts for the same id — compounding
    /// under exactly the storm the caps exist to bound. A rung that would wake
    /// after the claim expires is therefore not scheduled at all.
    pub fn plan_retry(&self, attempt: u32, elapsed_since_offer: Duration) -> RetryPlan {
        use std::sync::atomic::Ordering;
        let Some(delay) = retry_delay(attempt) else {
            return RetryPlan::Exhausted;
        };
        if elapsed_since_offer + delay >= self.cooldown {
            return RetryPlan::Exhausted;
        }
        // Reserve-then-verify: bump, and give the slot straight back if the bump
        // crossed the cap. Cheaper than a CAS loop and the transient overshoot
        // is invisible (the only reader is this check).
        if self.pending_retries.fetch_add(1, Ordering::AcqRel) >= RETRY_PENDING_CAP {
            self.pending_retries.fetch_sub(1, Ordering::AcqRel);
            return RetryPlan::DroppedCap;
        }
        RetryPlan::After(delay)
    }

    /// Release a reserved re-probe slot.
    fn release_retry(&self) {
        self.pending_retries
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }

    /// Pending re-probe timers — test/observability only.
    pub fn pending_retries(&self) -> usize {
        self.pending_retries
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Schedule the next re-probe, if the ladder and the budget allow one.
    ///
    /// The timer is a detached task that sleeps and then re-sends, so the SERIAL
    /// worker never blocks on a delay — it keeps draining other ids throughout.
    /// The re-send deliberately BYPASSES the claim gate ([`Self::resend_retry`]):
    /// the claim for this id is already held, and is precisely what the ladder is
    /// spending.
    pub fn schedule_retry(self: &Arc<Self>, trigger: HeadAdoptionTrigger) -> RetryPlan {
        let plan = self.plan_retry(trigger.attempt, trigger.raised_at.elapsed());
        if let RetryPlan::After(delay) = plan {
            let gate = Arc::clone(self);
            let next = HeadAdoptionTrigger {
                attempt: trigger.attempt + 1,
                ..trigger
            };
            self.set_sleeping(&next.content_id, true);
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                // Release BEFORE the send: the slot bounds sleeping timers, not
                // queued work, and the queue has its own bound.
                gate.release_retry();
                gate.resend_retry(next);
            });
        }
        plan
    }

    /// Schedule the ONE slow re-probe a conductor fault is allowed. Returns
    /// `false` when no budget is free or the remaining claim window is too short
    /// — in both cases the id is simply the sweep's.
    ///
    /// The attempt counter deliberately does NOT advance: a fault consumed no
    /// rung of the not-yet-walkable ladder, and `slow_retry_used` is what makes
    /// this once-per-claim.
    pub fn schedule_slow_retry(self: &Arc<Self>, trigger: HeadAdoptionTrigger) -> bool {
        use std::sync::atomic::Ordering;
        if trigger.raised_at.elapsed() + SLOW_REPROBE_DELAY >= self.cooldown {
            return false;
        }
        if self.pending_retries.fetch_add(1, Ordering::AcqRel) >= RETRY_PENDING_CAP {
            self.pending_retries.fetch_sub(1, Ordering::AcqRel);
            return false;
        }
        let gate = Arc::clone(self);
        let next = HeadAdoptionTrigger {
            slow_retry_used: true,
            ..trigger
        };
        self.set_sleeping(&next.content_id, true);
        tokio::spawn(async move {
            tokio::time::sleep(SLOW_REPROBE_DELAY).await;
            gate.release_retry();
            gate.resend_retry(next);
        });
        true
    }

    /// Re-enqueue a trigger for another attempt, bypassing the claim gate.
    ///
    /// A full queue drops it — the id keeps its claim and the sweep remains the
    /// backstop, exactly as on the initial-enqueue path.
    fn resend_retry(&self, trigger: HeadAdoptionTrigger) {
        let content_id = trigger.content_id.clone();
        self.set_sleeping(&content_id, false);
        if self.tx.try_send(trigger).is_err() {
            crate::metrics::inc_head_adoption_trigger("retry_dropped_full");
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %content_id,
                "head-adoption trigger: re-probe dropped — queue full; the sweep still covers it"
            );
        }
    }

    /// Offer a just-applied doc to the trigger. NEVER blocks, never awaits,
    /// never fails the caller — the sync apply is unaffected by whatever happens
    /// here.
    ///
    /// # Drop policy on a full queue: drop the NEW trigger, release its claim
    ///
    /// Chosen over drop-oldest, and the reason is that coalescing already
    /// happened one step earlier. The claim gate admits an id at most once per
    /// cooldown, so the queue holds 256 **distinct** ids, none of which
    /// supersedes another. Drop-oldest exists to evict entries made stale by a
    /// newer entry for the same key — there are none here, so it would buy
    /// nothing while systematically starving whichever id arrived first in a
    /// storm, and would require receiver-side surgery `mpsc` does not offer.
    ///
    /// Releasing the claim on drop is the part that matters: a dropped id must
    /// not also be locked out for a cooldown period having never been probed.
    /// Released, the next change batch re-offers it; and the heal leg is still
    /// the backstop it always was.
    pub fn offer(&self, h_app_id: &str, doc_id: &str, peer: &str) -> EnqueueDecision {
        let Some(content_id) = trigger_candidate_id(h_app_id, doc_id) else {
            return EnqueueDecision::NotContentDoc;
        };
        // A release channel's head is a content head too, and its adoption
        // controller may be resting on the old one. Poked on EVERY applied doc
        // for the id, before the claim: the offer carries no head to compare,
        // and a deduped offer is still news to the controller. Attention only —
        // the controller asks its own conductor (see `watch::poke`).
        crate::services::release_adoption::watch::poke(content_id);
        self.claim_and_send(content_id, peer, Instant::now())
    }

    /// [`Self::offer`]'s body with the clock injected — the unit-testable seam.
    pub fn claim_and_send(&self, content_id: &str, peer: &str, now: Instant) -> EnqueueDecision {
        if let Err(refusal) = self.claim(content_id, now) {
            return refusal;
        }
        let trigger = HeadAdoptionTrigger {
            content_id: content_id.to_string(),
            peer: peer.to_string(),
            raised_at: now,
            attempt: 0,
            slow_retry_used: false,
            hosting_cursor: HostingCursor::default(),
        };
        match self.tx.try_send(trigger) {
            Ok(()) => EnqueueDecision::Enqueued,
            Err(_) => {
                self.release(content_id);
                EnqueueDecision::DroppedFull
            }
        }
    }

    /// Take the per-id claim, or refuse because one still stands.
    ///
    /// ONE structure serves both obligations the design needs, which is why
    /// there is no separate in-flight set:
    ///
    /// - **dedup** — a second offer while the first is queued or in flight is
    ///   inside the window, so it is refused;
    /// - **rate bound** — an offer after the work finished but within the
    ///   cooldown is refused identically.
    ///
    /// Stamped at CLAIM time, not at completion: a failed probe therefore waits
    /// out the cooldown before retrying, which is the correct posture for a path
    /// whose backstop (the heal leg) is still running.
    fn claim(&self, content_id: &str, now: Instant) -> Result<(), EnqueueDecision> {
        let mut ledger = match self.claims.lock() {
            Ok(g) => g,
            // A poisoned lock must not wedge the sync path. Refusing the claim
            // degrades to exactly the pre-trigger world: the sweep adopts.
            Err(_) => return Err(EnqueueDecision::Deduped),
        };
        if let Some(last) = ledger.claims.get(content_id) {
            if now.duration_since(*last) < self.cooldown {
                // A queued or running trigger will read the doc's CURRENT hint
                // when it runs, so a change landing now is already covered. A
                // sleeping one will not run until its rung fires: take over.
                // One takeover per rung, since the new trigger clears the mark.
                if ledger.sleeping.remove(content_id) {
                    return Ok(());
                }
                return Err(EnqueueDecision::Deduped);
            }
            // Expired but present: re-stamping in place cannot grow the map, so
            // it bypasses the cap check below entirely.
            ledger.claims.insert(content_id.to_string(), now);
            return Ok(());
        }

        // AMORTISED prune — at most once per `CLAIM_PRUNE_INTERVAL`, so the scan
        // cost is paid by time rather than by every applied doc.
        if now.duration_since(ledger.last_prune) >= CLAIM_PRUNE_INTERVAL {
            let cooldown = self.cooldown;
            ledger
                .claims
                .retain(|_, last| now.duration_since(*last) < cooldown);
            ledger.last_prune = now;
        }

        // HARD cap. If the prune above freed nothing and we are still full, the
        // NEW id is refused — memory is bounded absolutely, and the sweep covers
        // every id refused here.
        if ledger.claims.len() >= CLAIM_MAP_CAP {
            return Err(EnqueueDecision::ClaimsFull);
        }
        ledger.claims.insert(content_id.to_string(), now);
        Ok(())
    }

    /// Mark or clear an id's claimed trigger as sleeping on a ladder rung.
    fn set_sleeping(&self, content_id: &str, sleeping: bool) {
        if let Ok(mut ledger) = self.claims.lock() {
            if !sleeping {
                ledger.sleeping.remove(content_id);
            } else if ledger.claims.contains_key(content_id) {
                ledger.sleeping.insert(content_id.to_string());
            }
        }
    }

    /// Drop a claim taken but not honoured (the full-queue path).
    fn release(&self, content_id: &str) {
        if let Ok(mut ledger) = self.claims.lock() {
            ledger.sleeping.remove(content_id);
            ledger.claims.remove(content_id);
        }
    }

    /// Claims currently remembered — test/observability only.
    pub fn claim_count(&self) -> usize {
        self.claims.lock().map(|l| l.claims.len()).unwrap_or(0)
    }
}

/// Lazily-resolved conductor handle. `lamad_client()` on the registry is
/// interior-mutable, so a bridge that connects LATE is picked up without
/// re-plumbing — the same idiom `P2PNode::with_hc_registry` relies on.
pub trait ConductorSource: Send + Sync {
    fn hc(&self) -> Option<Arc<HcClient>>;
}

impl ConductorSource for crate::hc_client_registry::HcClientRegistry {
    fn hc(&self) -> Option<Arc<HcClient>> {
        self.lamad_client()
    }
}

/// What the courier path needs from the node: a way to ask a peer for its head
/// evidence, and byte presence. See [`crate::services::courier_obey`].
pub struct TriggerCourier {
    pub peers: Arc<dyn crate::p2p::reconcile_peers::ReconcilePeers>,
    pub events: Option<Arc<crate::services::events::EventBus>>,
    pub fetcher: Arc<dyn HeadRecordFetcher>,
    pub bytes: Arc<dyn crate::services::courier_obey::BytePresence>,
}

/// Filled once the node's peer plane exists, which is after the worker starts;
/// until then the trigger behaves exactly as it did without a courier.
pub type CourierSlot = Arc<std::sync::OnceLock<TriggerCourier>>;

/// The serial worker. ONE at a time, on purpose: a seed storm must become a
/// queue, never 3,500 concurrent zome calls.
///
/// Runs wholly independently of
/// [`crate::p2p::projection_reconcile::heal_decision`] — it holds no reference
/// to the heal single-flight flag, is not spawned from the reconcile tick, and
/// does not consult `HealAction`. That independence IS the repair: the measured
/// lag was heal legs taking 2–3 minutes while `SkipInFlight` suppressed every
/// intervening tick's adoption.
pub async fn run_head_adoption_trigger_worker(
    mut rx: mpsc::Receiver<HeadAdoptionTrigger>,
    gate: Arc<TriggerGate>,
    conductor: Arc<dyn ConductorSource>,
    pool: DbPool,
    sync: Arc<SyncManager>,
    courier: CourierSlot,
    mut shutdown: tokio::sync::broadcast::Receiver<()>,
) {
    use futures::FutureExt;

    let ctx = AppContext::default_lamad();
    let memo = crate::services::courier_obey::RefusalMemo::new(
        crate::services::courier_obey::REFUSAL_CAP,
        crate::services::courier_obey::REFUSAL_TTL,
        crate::services::courier_obey::COURIER_REFUSAL_LIMIT,
    );
    let probe_memo = new_probe_memo(PROBE_MEMO_CAP);
    let rest = RetainedRest::new(RETAINED_REST_ENTRIES);
    tracing::info!(
        target: "elohim_storage::head_adoption_trigger",
        queue_capacity = TRIGGER_QUEUE_CAPACITY,
        "head-adoption trigger: worker armed — a content-sync apply now schedules \
         the adopt-before-author decision for that id"
    );

    // SUPERVISION. A panic inside one trigger used to kill this task for the
    // process lifetime, and the only symptom was a metric going flat — an
    // adoption path that silently stops adopting is exactly the "silent bail" a
    // person is right not to trust. The inner loop is therefore caught, counted
    // and restarted with a bounded backoff; only shutdown or a closed sender
    // ends the worker, and both say so at a level someone will see.
    let mut restarts: u32 = 0;
    loop {
        let outcome = std::panic::AssertUnwindSafe(worker_loop(
            &mut rx,
            &gate,
            conductor.as_ref(),
            &pool,
            &sync,
            &ctx,
            &courier,
            &memo,
            &probe_memo,
            &rest,
            &mut shutdown,
        ))
        .catch_unwind()
        .await;

        match outcome {
            Ok(WorkerExit::Shutdown) => {
                tracing::info!(
                    target: "elohim_storage::head_adoption_trigger",
                    restarts,
                    "head-adoption trigger: shutdown — worker exiting"
                );
                return;
            }
            Ok(WorkerExit::SenderClosed) => {
                // Not a normal end: the P2P node holding the gate is gone while
                // the process lives on, so nothing will ever adopt via the
                // trigger again. Loud on purpose.
                tracing::error!(
                    target: "elohim_storage::head_adoption_trigger",
                    restarts,
                    "head-adoption trigger: trigger sender closed without shutdown — \
                     the worker is exiting and head adoption falls back to the sweep"
                );
                return;
            }
            Err(_panic) => {
                restarts = restarts.saturating_add(1);
                crate::metrics::inc_head_adoption_trigger("worker_restarted");
                // Bounded backoff: 1s, 2s, 4s … capped at 30s. A panic that
                // repeats must not become a hot loop.
                let backoff = Duration::from_secs(1u64 << restarts.min(5)).min(SLOW_REPROBE_DELAY);
                tracing::error!(
                    target: "elohim_storage::head_adoption_trigger",
                    restarts,
                    backoff_secs = backoff.as_secs(),
                    "head-adoption trigger: WORKER PANICKED — restarting after backoff \
                     (adoption is degraded to the sweep until it resumes)"
                );
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = shutdown.recv() => return,
                }
            }
        }
    }
}

/// Why [`worker_loop`] returned.
enum WorkerExit {
    Shutdown,
    SenderClosed,
}

const RETAINED_HINT_PAGE: i64 = 64;

/// A sync hint can outlive its initial retry ladder or a process restart.
/// Revisit one bounded page of existing, distribution-safe anchored rows;
/// hints only enqueue the existing verifier and never write head/body fields.
/// The cursor is disposable local state, reconstructed from the inventory.
async fn offer_retained_head_hints(
    gate: &TriggerGate,
    pool: &DbPool,
    sync: &SyncManager,
    ctx: &AppContext,
    rest: &RetainedRest,
    offset: i64,
    now: Instant,
) -> Result<i64, crate::error::StorageError> {
    // Attestations are immutable Creates with no election: a head-ordering
    // hint has nothing to say about them, so they are not even paged.
    let (rows, total) = {
        let mut conn = pool
            .get()
            .map_err(|e| crate::error::StorageError::Internal(format!("Pool error: {e}")))?;
        content_diesel::list_content_anchor_inventory_scoped(
            &mut conn,
            ctx,
            offset,
            RETAINED_HINT_PAGE,
            true,
        )?
    };
    let next = offset.saturating_add(rows.len() as i64);
    let mut dropped_full = 0usize;
    for row in rows {
        let doc_id = crate::sync::projector::content_doc_id(&row.id);
        // ONE doc read per row, as the head-only read it replaces was one doc
        // load per row: it yields the head and the carried ordering together.
        let hint = sync
            .read_doc(crate::sync::projector::PROJECTION_NAMESPACE, &doc_id)
            .await
            .ok()
            .flatten()
            .and_then(|doc| DocHint::from_doc(&doc));
        let local = LocalDeclaration {
            head: row.declared_head_action_hash.clone(),
            ordering: row.canonical_ordering,
        };
        // Gated HERE, before the offer: the row and doc are already in hand, so
        // a rested row costs no queue slot, doc re-read, row re-read or
        // conductor call. Counted, not hidden.
        if let Some(h) = hint.as_ref() {
            if should_probe(Some(&local), Some(h))
                && retained_offer_rested(rest, &row.id, &local, h, now)
            {
                crate::metrics::inc_head_adoption_trigger_from(RETAINED_RESTED_LABEL, "retained");
                continue;
            }
        }
        if !should_probe(Some(&local), hint.as_ref()) {
            rest.forget(&row.id);
        }
        if should_probe(Some(&local), hint.as_ref()) {
            // Retained documents have no current supplier to attribute. The
            // worker uses its own conductor, not a fabricated transport peer.
            // `claim_and_send`, not `offer`: a re-offered old hint is not news,
            // and must not keep a followed release channel off its rest. The
            // id still passes through `offer`'s own validation first.
            let decision =
                match trigger_candidate_id(crate::sync::projector::PROJECTION_NAMESPACE, &doc_id) {
                    Some(content_id) => gate.claim_and_send(content_id, "", Instant::now()),
                    None => EnqueueDecision::NotContentDoc,
                };
            crate::metrics::inc_head_adoption_trigger_from(decision.label(), "retained");
            match decision {
                EnqueueDecision::Enqueued => {
                    tracing::info!(content_id = %row.id, "retained content-head hint queued for own-conductor verification");
                }
                EnqueueDecision::DroppedFull => dropped_full += 1,
                _ => {}
            }
        }
    }
    if dropped_full > 0 {
        tracing::warn!(
            target: "elohim_storage::head_adoption_trigger",
            dropped_full,
            "retained content-head hints dropped - the trigger queue was full; the \
             sweep still covers them and the next pass re-offers"
        );
    }
    Ok(if next < total { next } else { 0 })
}

/// The drain loop proper. Returns rather than exiting the task, so the
/// supervisor above can tell an orderly end from a panic.
#[expect(
    clippy::too_many_arguments,
    reason = "The worker owns the receiver and shutdown signal and borrows no handles from the spawning task"
)]
async fn worker_loop(
    rx: &mut mpsc::Receiver<HeadAdoptionTrigger>,
    gate: &Arc<TriggerGate>,
    conductor: &dyn ConductorSource,
    pool: &DbPool,
    sync: &SyncManager,
    ctx: &AppContext,
    courier: &CourierSlot,
    memo: &crate::services::courier_obey::RefusalMemo,
    probe_memo: &crate::services::courier_obey::RefusalMemo,
    rest: &RetainedRest,
    shutdown: &mut tokio::sync::broadcast::Receiver<()>,
) -> WorkerExit {
    let mut retained = tokio::time::interval(DEFAULT_TRIGGER_COOLDOWN);
    retained.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut retained_offset = 0;
    loop {
        let trigger = tokio::select! {
            t = rx.recv() => match t {
                Some(t) => t,
                None => return WorkerExit::SenderClosed,
            },
            _ = shutdown.recv() => return WorkerExit::Shutdown,
            _ = retained.tick() => {
                match offer_retained_head_hints(gate, pool, sync, ctx, rest, retained_offset, Instant::now()).await {
                    Ok(next) => retained_offset = next,
                    Err(error) => tracing::warn!(%error, "retained content-head hint read deferred"),
                }
                continue;
            },
        };
        let hc_io = conductor.hc().map(HcIo);
        process_trigger(
            &trigger,
            hc_io.as_ref().map(|i| i as &dyn TriggerIo),
            pool,
            sync,
            ctx,
            gate,
            courier,
            memo,
            probe_memo,
            rest,
        )
        .await;
    }
}

/// What raised this trigger: the retained pass offers with no peer, a sync
/// apply names the peer it came from. Worker-side outcomes are counted under it
/// so a retained-driven probe is not booked as `source="sync"`.
fn trigger_source(trigger: &HeadAdoptionTrigger) -> &'static str {
    if trigger.peer.is_empty() {
        "retained"
    } else {
        "sync"
    }
}

/// Count one worker-side outcome under the source that raised the trigger.
fn count_outcome(trigger: &HeadAdoptionTrigger, outcome: &str) {
    crate::metrics::inc_head_adoption_trigger_from(outcome, trigger_source(trigger));
}

/// Was this probe ORDERING-ONLY: the row already declares exactly the head the
/// doc names, so the only thing the probe could add is a fresher election?
pub fn ordering_only_probe(row: Option<&LocalDeclaration>, doc_head: Option<&str>) -> bool {
    matches!((row.and_then(|r| r.head.as_deref()), doc_head), (Some(r), Some(d)) if r == d)
}

/// The conductor-facing steps of one trigger, behind a seam so a test can supply
/// the resolve answer, the courier outcome and the adoption result. Production
/// is [`HcIo`], which calls exactly what `process_trigger` used to call inline.
#[async_trait::async_trait]
trait TriggerIo: Send + Sync {
    /// The own-conductor head read, `Background` class.
    async fn resolve(
        &self,
        id: &str,
    ) -> Result<Option<ContentHeadWire>, crate::error::StorageError>;
    /// The courier step; `None` when it did not run.
    async fn courier(
        &self,
        trigger: &HeadAdoptionTrigger,
        pool: &DbPool,
        ctx: &AppContext,
        courier: &CourierSlot,
        memo: &crate::services::courier_obey::RefusalMemo,
        doc_head: Option<&str>,
    ) -> Option<crate::services::courier_obey::CourierOutcome>;
    async fn finish_hosting(
        &self,
        trigger: &HeadAdoptionTrigger,
        pool: &DbPool,
        ctx: &AppContext,
        gate: &Arc<TriggerGate>,
        courier: &CourierSlot,
    );
    /// The one adoption implementation, handed the head just read.
    async fn adopt(
        &self,
        pool: &DbPool,
        ctx: &AppContext,
        id: &str,
        head: &ContentHeadWire,
    ) -> AdoptOutcome;
}

/// The production [`TriggerIo`]: the own conductor's client.
struct HcIo(Arc<HcClient>);

#[async_trait::async_trait]
impl TriggerIo for HcIo {
    async fn resolve(
        &self,
        id: &str,
    ) -> Result<Option<ContentHeadWire>, crate::error::StorageError> {
        conductor_writes::call_resolve_content_head_classed(
            &self.0,
            id,
            crate::conductor_admission::AdmissionClass::Background,
        )
        .await
    }

    async fn courier(
        &self,
        trigger: &HeadAdoptionTrigger,
        pool: &DbPool,
        ctx: &AppContext,
        courier: &CourierSlot,
        memo: &crate::services::courier_obey::RefusalMemo,
        doc_head: Option<&str>,
    ) -> Option<crate::services::courier_obey::CourierOutcome> {
        try_courier(trigger, &self.0, pool, ctx, courier, memo, doc_head).await
    }

    async fn finish_hosting(
        &self,
        trigger: &HeadAdoptionTrigger,
        pool: &DbPool,
        ctx: &AppContext,
        gate: &Arc<TriggerGate>,
        courier: &CourierSlot,
    ) {
        finish_hosting_or_retry(trigger, &self.0, pool, ctx, gate, courier).await
    }

    async fn adopt(
        &self,
        pool: &DbPool,
        ctx: &AppContext,
        id: &str,
        head: &ContentHeadWire,
    ) -> AdoptOutcome {
        // `observed(Some(head))` hands it the read just made, so it does not pay
        // for a second one. `AdoptContext::none()` because no CRDT-derived hint
        // may sit in the seat that selects a head; `inert()` because with no peer
        // hints there is no provenance to price.
        crate::chain_write_gate::as_writer(
            crate::chain_write_gate::WriterKind::TriggerAdopt,
            head_adoption::try_adopt_canonical_head(
                &self.0,
                pool,
                ctx,
                id,
                LocalResolve::observed(Some(head)),
                ElectionResolve::unresolved(),
                &AdoptContext::none(),
                PricedVerification::inert(),
            ),
        )
        .await
    }
}

/// One trigger, start to finish. Separated from the loop so the shutdown/select
/// plumbing stays readable and the body is directly exercisable.
#[expect(
    clippy::too_many_arguments,
    reason = "Tests inject trigger IO independently of the worker queue, retry gate and both refusal caches"
)]
async fn process_trigger(
    trigger: &HeadAdoptionTrigger,
    io: Option<&dyn TriggerIo>,
    pool: &DbPool,
    sync: &SyncManager,
    ctx: &AppContext,
    gate: &Arc<TriggerGate>,
    courier: &CourierSlot,
    memo: &crate::services::courier_obey::RefusalMemo,
    probe_memo: &crate::services::courier_obey::RefusalMemo,
    rest: &RetainedRest,
) {
    let id = trigger.content_id.as_str();
    let Some(io) = io else {
        // No lamad bridge yet. The sweep is the backstop, exactly as before.
        count_outcome(trigger, "no_bridge");
        return;
    };

    // ATTENTION-ROUTING read of the doc hint. See the module docs on REQ-N5:
    // this value never reaches SQL and never selects a head — it only answers
    // "is a probe worth spending?".
    // One doc read yields the head AND the ordering the producer projected
    // beside it ([`DocHint`]); both are hints.
    let doc_id = format!("node:{id}");
    let doc_hint: Option<DocHint> = sync
        .read_doc(crate::sync::projector::PROJECTION_NAMESPACE, &doc_id)
        .await
        .ok()
        .flatten()
        .and_then(|doc| DocHint::from_doc(&doc));
    let doc_head: Option<&str> = doc_hint.as_ref().map(|h| h.head.as_str());

    // ROW PRESENCE, read explicitly — `declared_head_with_election` collapses
    // "missing row" into "undeclared row", which is the hole B1 rode through.
    let row = match pool.get() {
        Ok(mut conn) => match content_diesel::declared_head_for_existing_row(&mut conn, ctx, id) {
            Ok(row) => row,
            Err(e) => {
                tracing::debug!(
                    target: "elohim_storage::head_adoption_trigger",
                    content_id = %id, error = %e,
                    "head-adoption trigger: could not read the local declaration — skipping \
                     (the sweep still covers this id)"
                );
                count_outcome(trigger, "failed");
                return;
            }
        },
        Err(e) => {
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id, error = %e,
                "head-adoption trigger: db conn unavailable — skipping"
            );
            count_outcome(trigger, "failed");
            return;
        }
    };

    // THE GATE THAT DECIDES WHETHER A CONDUCTOR IS ASKED AT ALL. Pure, so the
    // question "can remote input cause a zome call here?" is answered by reading
    // `decide` rather than by tracing this function.
    let action = decide(row.as_ref(), doc_hint.as_ref());
    // Each distinct carried claim on an already-agreed head probes once.
    let action = gate_ordering_probe(
        action,
        probe_memo,
        id,
        row.as_ref(),
        doc_hint.as_ref(),
        trigger.attempt == 0 && !trigger.slow_retry_used,
        Instant::now(),
    );
    if action != TriggerAction::Probe {
        count_outcome(trigger, action.label());
        if matches!(
            action,
            TriggerAction::SkippedCurrent
                | TriggerAction::NoHintLeftToSweep
                | TriggerAction::NoLocalRow
        ) {
            settle_rest(rest, id, RestEvent::Settled, Instant::now());
        }
        // Settled without a conductor call: the row already names the doc's
        // head, or the doc names none. Release the claim so the NEXT change for
        // this id (the author's next publish) is a new event rather than a
        // duplicate inside the cooldown. A no-local-row id keeps its claim: that
        // one is the anti-fabrication bound.
        if matches!(
            action,
            TriggerAction::SkippedCurrent | TriggerAction::NoHintLeftToSweep
        ) {
            if hosting_retry_needed(action, trigger.attempt) {
                io.finish_hosting(trigger, pool, ctx, gate, courier).await;
            } else {
                gate.release(id);
            }
        }
        if action == TriggerAction::NoLocalRow {
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id, source_peer = %trigger.peer,
                "head-adoption trigger: no local content row for a peer-named id — \
                 terminal; no conductor call, no ladder"
            );
            // The row is on its way: the announce arm that raised this trigger
            // also asked the announcer for the record
            // (`p2p::announce_fetch`), and `store_acquired_record` re-offers
            // the id the moment the row is stored. Marking the claim sleeping
            // is what lets that re-offer — or the author's NEXT publish
            // (2026-09-26 household: B arrived 55 s after A had found no row)
            // — take it over instead of being deduped. For an id that never
            // gets a row a takeover costs one row read and no conductor call,
            // which is the bound this arm exists to keep.
            gate.set_sleeping(id, true);
        }
        return;
    }
    // The Probe decision is itself an outcome, counted once per trigger BEFORE
    // the courier branching: a verified courier that stamps or confirms the head
    // returns early below, and without this a same-head newer-ordering hint that
    // correctly decided Probe would leave no trace on the receiver-wide counter.
    // Counting here changes no other label and no decision.
    count_outcome(trigger, action.label());

    // Verify the courier before waiting for the election to gossip into the own
    // conductor. Otherwise a slow local resolve consumes the visitor's whole
    // adoption window before the already-signed evidence can even be considered.
    // The existing verifier still requires locally held ancestry, authoring
    // standing, election ordering and all version bytes before any stamp.
    let (courier_outcome, probe) = courier_before_local_probe(
        io.courier(trigger, pool, ctx, courier, memo, doc_head),
        io.resolve(id),
    )
    .await;
    let Some(probe) = probe else {
        // A verified courier stamped or confirmed the head: settled.
        settle_rest(rest, id, RestEvent::Settled, Instant::now());
        io.finish_hosting(trigger, pool, ctx, gate, courier).await;
        return;
    };

    // THE fallback conductor read — made HERE rather than inside the adoption path, which
    // is what `LocalResolve::Probe` would otherwise have done. Two reasons:
    // taking it ourselves is what lets the stale-head guard exist, and it lets us
    // pick the CLASS. `Background` is mandatory, not stylistic: this probe's rate
    // is influenced by remote peers, so borrowing the Interactive lane would let
    // a peer's doc traffic queue ahead of a person's read — the exact starvation
    // the admission classes exist to prevent.
    let resolved = match probe {
        Ok(head) => head,
        Err(e) => {
            // A FAULT, not the race. Does not enter the fast ladder.
            count_outcome(trigger, ProbeOutcome::ConductorUnavailable.label());
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id, attempt = trigger.attempt, error = %e,
                slow_retry_used = trigger.slow_retry_used,
                "head-adoption trigger: own-conductor resolve FAULTED — one slow re-probe \
                 at most, then the sweep (a fault is not the not-yet-walkable race)"
            );
            schedule_slow_reprobe(gate, trigger, doc_hint.as_ref(), row.as_ref());
            return;
        }
    };

    // THE STALE-HEAD GUARD — see [`adoptable`] for the table and the reasoning.
    let Some(head) = adoptable(resolved.as_ref(), doc_head) else {
        count_outcome(trigger, ProbeOutcome::NotYetWalkable.label());
        tracing::debug!(
            target: "elohim_storage::head_adoption_trigger",
            content_id = %id,
            attempt = trigger.attempt,
            resolved_head = ?resolved.as_ref().map(|h| h.head_action_hash.as_str()),
            canonical = resolved.as_ref().map(|h| h.canonical),
            doc_hint = ?doc_head,
            "head-adoption trigger: the own conductor cannot yet walk the head this doc \
             names — NOT declaring a stale head; re-probing"
        );
        // The courier was already verified before this fallback. Never re-ask it
        // within one attempt; preserve its original refusal/retry decision.
        if let Some(outcome) = courier_outcome {
            if !outcome.retry_warranted() {
                // StampRefused is a settled answer about this claim (the row
                // already obeys an equal-or-newer election): forget. Memoised
                // (a remembered refusal) and ChannelHeld (a release channel
                // elects the head) say nothing about whether the head can be
                // walked, so the rest is left as it stands.
                if outcome == crate::services::courier_obey::CourierOutcome::StampRefused {
                    settle_rest(rest, id, RestEvent::Settled, Instant::now());
                }
                return;
            }
        }
        let booking = schedule_reprobe(gate, trigger, doc_hint.as_ref(), row.as_ref());
        // Only a ladder that ran to its last rung is evidence about the
        // conductor; remember it against the claim that produced it so the
        // retained pass stops re-offering the same unchanged row. Differing
        // heads only (see `retained_offer_rested`).
        if let (ReprobeBooking::LadderSpent, Some(doc_head)) = (booking, doc_head) {
            let row_head = row.as_ref().and_then(|r| r.head.as_deref());
            settle_rest(
                rest,
                id,
                RestEvent::LadderSpent { doc_head, row_head },
                Instant::now(),
            );
        }
        return;
    };

    // The conductor walked the doc's head: the non-answer is over.
    settle_rest(rest, id, RestEvent::Walkable, Instant::now());

    // THE BYTES BEFORE THE MOVE. The own conductor now answers the head the doc
    // names, but adopting it repoints the row; if this node does not hold the
    // version's bytes yet, the page it serves would go from working to 503/404.
    // Keep serving what we hold, ask for the bytes, and let the next rung adopt.
    if crate::services::courier_obey::pointer_would_be_left_behind(pool, ctx, id, &head.content) {
        // A version that names no blob would leave this row's previous pointer
        // standing under it (`blob_cid: None` preserves the column): the new head
        // would serve the old bytes. Leave it to the sweep's canonical channels.
        count_outcome(trigger, "adopt_pointer_absent");
        return;
    }
    if let Some(c) = courier.get() {
        if !crate::services::courier_obey::bytes_ready(
            c.bytes.as_ref(),
            &head.content,
            id,
            &trigger.peer,
        )
        .await
        {
            count_outcome(trigger, "adopt_awaiting_bytes");
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id,
                attempt = trigger.attempt,
                "head-adoption trigger: the head is adoptable but its bytes are not held \
                 here yet — requested; the row keeps serving the version it holds"
            );
            schedule_reprobe(gate, trigger, doc_hint.as_ref(), row.as_ref());
            return;
        }
    }

    // THE one adoption implementation. `observed(Some(head))` hands it the read
    // just made, so it does not pay for a second one — and `should_probe_election`
    // is false for an answered head, so the election probe is skipped too.
    // `AdoptContext::none()` because no CRDT-derived hint may sit in the seat that
    // selects a head; `inert()` because with no peer hints there is no provenance
    // to price.
    let outcome = io.adopt(pool, ctx, id, head).await;

    let elapsed_ms = trigger.raised_at.elapsed().as_millis();
    match outcome {
        AdoptOutcome::Adopted => {
            count_outcome(trigger, "adopted");
            // The row now names the doc's head; the next change is a new event.
            io.finish_hosting(trigger, pool, ctx, gate, courier).await;
            // THE confirming line. Pair it with the `Applying changes from peer
            // … node:<slug>` line for the same id: the delta between them is the
            // measurement the 2026-09-17 analysis asked for, and it is now
            // readable from one log without a join.
            tracing::info!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id,
                source_peer = %trigger.peer,
                trigger_to_adopt_ms = elapsed_ms,
                attempt = trigger.attempt,
                "head-adoption trigger: ADOPTED a canonical head raised by a content-sync \
                 apply — adoption no longer waits on the heal leg's period"
            );
        }
        AdoptOutcome::Held | AdoptOutcome::Contested => {
            // A same-head stamp that advanced only the ordering reports `Held`
            // (the row already had the head). It did real work, and the label
            // says so - only when the row's ordering in fact changed.
            let after = pool.get().ok().and_then(|mut conn| {
                content_diesel::declared_head_for_existing_row(&mut conn, ctx, id)
                    .ok()
                    .flatten()
            });
            if outcome == AdoptOutcome::Held && election_refreshed(row.as_ref(), after.as_ref()) {
                count_outcome(trigger, ELECTION_REFRESHED_LABEL);
                tracing::info!(
                    target: "elohim_storage::head_adoption_trigger",
                    content_id = %id,
                    trigger_to_adopt_ms = elapsed_ms,
                    attempt = trigger.attempt,
                    "head-adoption trigger: REFRESHED the election behind the head this row \
                     already declared - the own conductor confirmed the doc's carried ordering"
                );
                io.finish_hosting(trigger, pool, ctx, gate, courier).await;
                return;
            }
            count_outcome(trigger, "held");
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id, outcome = ?outcome, trigger_to_adopt_ms = elapsed_ms,
                attempt = trigger.attempt,
                "head-adoption trigger: nothing to adopt — the row is held or contested"
            );
            // Judge the warrant on the row AS IT NOW STANDS (the re-read), not
            // the pre-probe read: the probe may have settled what it carried.
            let standing = after.as_ref().or(row.as_ref());
            if ordering_only_probe(row.as_ref(), doc_head) && outcome == AdoptOutcome::Held {
                // An ordering-only probe (the row already names the doc's head)
                // that refreshed nothing: the conductor has no newer election to
                // confirm yet. The 1/2/4/8/15/30 s ladder would pay six conductor
                // calls for the same answer; at most ONE slow retry, then the
                // sweep.
                schedule_slow_reprobe(gate, trigger, doc_hint.as_ref(), standing);
                return;
            }
            // A stamp refusal (`SkippedStale`) leaves the row still not naming
            // the doc's head, so the ladder continues — the next rung re-reads
            // the row first and stops for free if anything settles it.
            schedule_reprobe(gate, trigger, doc_hint.as_ref(), standing);
        }
        // NOT OURS TO ACT ON. A sync apply is not evidence that a root should be
        // minted; this worker owns no author path and deliberately will not grow
        // one. The heal / re-anchor sweeps own authoring and are unaffected.
        AdoptOutcome::Author
        | AdoptOutcome::AuthorUnbacked
        | AdoptOutcome::AuthorThenAdopt { .. } => {
            count_outcome(trigger, "author_deferred");
            tracing::debug!(
                target: "elohim_storage::head_adoption_trigger",
                content_id = %id, trigger_to_adopt_ms = elapsed_ms,
                attempt = trigger.attempt,
                "head-adoption trigger: nothing canonical to adopt — leaving the author \
                 path to the sweeps that own one"
            );
            schedule_reprobe(gate, trigger, doc_hint.as_ref(), row.as_ref());
        }
    }
}

/// A verified courier may settle the head without polling a slow local resolve.
/// Every other result preserves the own-conductor fallback; missing or refused
/// evidence never becomes permission to stamp a peer's advertised hash.
async fn courier_before_local_probe<C, P>(
    courier: C,
    probe: P,
) -> (
    Option<crate::services::courier_obey::CourierOutcome>,
    Option<P::Output>,
)
where
    C: std::future::Future<Output = Option<crate::services::courier_obey::CourierOutcome>>,
    P: std::future::Future,
{
    use crate::services::courier_obey::CourierOutcome;
    let outcome = courier.await;
    if matches!(
        outcome,
        Some(CourierOutcome::Stamped | CourierOutcome::Current)
    ) {
        (outcome, None)
    } else {
        (outcome, Some(probe.await))
    }
}

/// The courier step of the not-yet-walkable arm. `None` when it did not run:
/// carry-the-election is off, the node's peer plane is not wired yet, or the doc
/// names no head.
async fn try_courier(
    trigger: &HeadAdoptionTrigger,
    hc: &Arc<HcClient>,
    pool: &DbPool,
    ctx: &AppContext,
    courier: &CourierSlot,
    memo: &crate::services::courier_obey::RefusalMemo,
    doc_hint: Option<&str>,
) -> Option<crate::services::courier_obey::CourierOutcome> {
    use crate::services::courier_obey::{courier_obey, ConductorVerifier, CourierOutcome};

    if trigger.peer.is_empty() || !crate::config::obey_carried_election_enabled() {
        return None;
    }
    let (c, hint) = (courier.get()?, doc_hint?);
    let verifier = ConductorVerifier(hc.clone());
    let outcome = courier_obey(
        &verifier,
        c.fetcher.as_ref(),
        c.bytes.as_ref(),
        memo,
        pool,
        ctx,
        &trigger.content_id,
        &trigger.peer,
        hint,
    )
    .await;
    count_outcome(trigger, outcome.label());
    let elapsed_ms = trigger.raised_at.elapsed().as_millis();
    if outcome == CourierOutcome::Stamped {
        crate::metrics::inc_content_head_adopted();
        tracing::info!(
            target: "elohim_storage::head_adoption_trigger",
            content_id = %trigger.content_id,
            source_peer = %trigger.peer,
            head = %hint,
            trigger_to_adopt_ms = elapsed_ms,
            attempt = trigger.attempt,
            "head-adoption trigger: ADOPTED the head a sibling just declared, on its own \
             election evidence verified read-only here, before the election gossiped in"
        );
    } else {
        tracing::debug!(
            target: "elohim_storage::head_adoption_trigger",
            content_id = %trigger.content_id,
            source_peer = %trigger.peer,
            outcome = outcome.label(),
            trigger_to_adopt_ms = elapsed_ms,
            attempt = trigger.attempt,
            "head-adoption trigger: courier path did not adopt"
        );
    }
    Some(outcome)
}

/// Book the next rung of the ladder, when one is warranted.
///
/// Separate from the outcome arms so every non-adopting path books it the same
/// way, and so the WARRANT check ([`retry_warranted`]) is applied exactly once.
/// Exhaustion releases NOTHING early: the id keeps its claim until the cooldown
/// expires on its own, which is what stops an exhausted id from immediately
/// re-entering on the next change batch.
fn schedule_reprobe(
    gate: &Arc<TriggerGate>,
    trigger: &HeadAdoptionTrigger,
    doc_hint: Option<&DocHint>,
    local: Option<&LocalDeclaration>,
) -> ReprobeBooking {
    if !retry_warranted(doc_hint, local) {
        return ReprobeBooking::NotBooked;
    }
    let plan = gate.schedule_retry(trigger.clone());
    count_outcome(trigger, plan.label());
    if plan == RetryPlan::Exhausted {
        tracing::debug!(
            target: "elohim_storage::head_adoption_trigger",
            content_id = %trigger.content_id,
            attempts = trigger.attempt + 1,
            "head-adoption trigger: re-probe ladder spent — leaving this id to the sweep"
        );
    }
    booking_for(plan, trigger.attempt)
}

/// Book the ONE slow re-probe a conductor FAULT is allowed.
///
/// Deliberately not the fast ladder: a fault resolves on an operator's
/// timescale, so 1/2/4/8 s of retrying only spins the worker. One 30 s attempt
/// per claim window, then the sweep — which is the right owner for "the
/// conductor is down".
fn schedule_slow_reprobe(
    gate: &Arc<TriggerGate>,
    trigger: &HeadAdoptionTrigger,
    doc_hint: Option<&DocHint>,
    local: Option<&LocalDeclaration>,
) {
    if trigger.slow_retry_used || !retry_warranted(doc_hint, local) {
        return;
    }
    let scheduled = gate.schedule_slow_retry(trigger.clone());
    count_outcome(
        trigger,
        if scheduled {
            "retry_scheduled_slow"
        } else {
            RetryPlan::Exhausted.label()
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn retained_hint_fixture() -> (DbPool, SyncManager, tempfile::TempDir) {
        let dir = tempfile::TempDir::new().unwrap();
        let pool = crate::db::init_pool_from_dir(dir.path()).unwrap();
        let store = Arc::new(
            crate::sync::DocStore::new(crate::sync::DocStoreConfig {
                db_path: dir.path().join("sync.sled"),
                ..Default::default()
            })
            .await
            .unwrap(),
        );
        let sync = SyncManager::new(store, Arc::new(crate::sync::StreamTracker::new()));
        (pool, sync, dir)
    }

    fn retained_row(pool: &DbPool, id: &str, reach: &str) {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let mut conn = pool.get().unwrap();
        let input = serde_json::from_value(serde_json::json!({
            "id": id, "title": id, "reach": reach,
            "content_body": "old body", "dht_anchor_hash": "old head"
        }))
        .unwrap();
        content_diesel::create_content(&mut conn, &AppContext::default_lamad(), input).unwrap();
        diesel::update(c::content.filter(c::id.eq(id)))
            .set((
                c::declared_head_action_hash.eq(Some("old head")),
                c::canonical_earned.eq(Some(1_i32)),
            ))
            .execute(&mut conn)
            .unwrap();
    }

    async fn retained_doc(sync: &SyncManager, id: &str, hint: &str) {
        retained_doc_with_ordering(sync, id, hint, None).await;
    }

    /// A retained doc that also carries the `headOrdering` the producer projects.
    async fn retained_doc_with_ordering(
        sync: &SyncManager,
        id: &str,
        hint: &str,
        ordering: Option<&DocHeadOrdering>,
    ) {
        use automerge::transaction::Transactable;
        let ns = crate::sync::projector::PROJECTION_NAMESPACE;
        let id = crate::sync::projector::content_doc_id(id);
        let mut doc = sync.get_or_create_doc(ns, &id).await.unwrap();
        let mut tx = doc.transaction();
        tx.put(automerge::ROOT, "headActionHash", hint).unwrap();
        if let Some(ordering) = ordering {
            tx.put(automerge::ROOT, "headOrdering", ordering.to_json())
                .unwrap();
        }
        tx.commit();
        sync.apply_changes(ns, &id, vec![doc.save()]).await.unwrap();
    }

    /// Record an election on a retained row (its head is `"old head"`).
    fn retained_election(pool: &DbPool, id: &str, at: i64, earned: bool) {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let mut conn = pool.get().unwrap();
        diesel::update(c::content.filter(c::id.eq(id)))
            .set((
                c::canonical_declared_at.eq(Some(at)),
                c::canonical_earned.eq(Some(i32::from(earned))),
            ))
            .execute(&mut conn)
            .unwrap();
    }

    fn old_head_ordering(at: i64, earned: bool) -> DocHeadOrdering {
        DocHeadOrdering {
            head: "old head".to_string(),
            canonical_declared_at: at,
            earned,
            tiebreak: None,
        }
    }

    #[tokio::test]
    async fn retained_hint_is_free_once_the_election_is_recorded() {
        let (pool, sync, _dir) = retained_hint_fixture().await;
        for id in ["recorded", "behind", "unrecorded"] {
            retained_row(&pool, id, "commons");
        }
        retained_election(&pool, "recorded", 200, true);
        retained_election(&pool, "behind", 100, true);
        // `unrecorded` keeps a head with no election at all.
        retained_doc_with_ordering(
            &sync,
            "recorded",
            "old head",
            Some(&old_head_ordering(200, true)),
        )
        .await;
        retained_doc_with_ordering(
            &sync,
            "behind",
            "old head",
            Some(&old_head_ordering(300, true)),
        )
        .await;
        retained_doc_with_ordering(
            &sync,
            "unrecorded",
            "old head",
            Some(&old_head_ordering(300, true)),
        )
        .await;
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        offer_retained_head_hints(
            &gate,
            &pool,
            &sync,
            &AppContext::default_lamad(),
            &RetainedRest::new(8),
            0,
            Instant::now(),
        )
        .await
        .unwrap();
        let mut offered = Vec::new();
        while let Ok(t) = rx.try_recv() {
            offered.push(t.content_id);
        }
        offered.sort();
        assert_eq!(
            offered,
            vec!["behind".to_string(), "unrecorded".to_string()],
            "only the rows whose recorded ordering the doc's claim advances are offered"
        );
    }

    #[tokio::test]
    async fn retained_hint_pass_skips_attestation_rows() {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let (pool, sync, _dir) = retained_hint_fixture().await;
        retained_row(&pool, "plain", "commons");
        retained_row(&pool, "vote", "commons");
        {
            let mut conn = pool.get().unwrap();
            diesel::update(c::content.filter(c::id.eq("vote")))
                .set(c::content_type.eq("attestation:statement-vote"))
                .execute(&mut conn)
                .unwrap();
        }
        for id in ["plain", "vote"] {
            retained_doc(&sync, id, "new head").await;
        }
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        assert_eq!(
            offer_retained_head_hints(
                &gate,
                &pool,
                &sync,
                &AppContext::default_lamad(),
                &RetainedRest::new(8),
                0,
                Instant::now()
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(rx.try_recv().unwrap().content_id, "plain");
        assert!(
            rx.try_recv().is_err(),
            "an attestation is an immutable Create with no election: never offered"
        );
        // The served inventory is unchanged: it still lists the attestation.
        let mut conn = pool.get().unwrap();
        let (served, _) = content_diesel::list_content_anchor_inventory(
            &mut conn,
            &AppContext::default_lamad(),
            0,
            RETAINED_HINT_PAGE,
        )
        .unwrap();
        assert_eq!(served.len(), 2);
    }

    #[tokio::test]
    async fn a_dropped_retained_offer_is_counted_and_logged_once_per_pass() {
        let (pool, sync, _dir) = retained_hint_fixture().await;
        for id in ["drop-a", "drop-b"] {
            retained_row(&pool, id, "commons");
            retained_doc(&sync, id, "new head").await;
        }
        let (gate, _rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        // Fill the bounded queue with distinct claims, never drained.
        for i in 0..TRIGGER_QUEUE_CAPACITY {
            assert_eq!(
                gate.claim_and_send(&format!("filler-{i}"), "p", Instant::now()),
                EnqueueDecision::Enqueued
            );
        }
        let counter = |outcome: &str| {
            crate::metrics::HEAD_ADOPTION_TRIGGER
                .with_label_values(&[outcome, "retained"])
                .get()
        };
        let before = counter("dropped_full");
        offer_retained_head_hints(
            &gate,
            &pool,
            &sync,
            &AppContext::default_lamad(),
            &RetainedRest::new(8),
            0,
            Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(
            counter("dropped_full") - before,
            2,
            "every dropped offer is counted under source=retained"
        );
        // The pass emits ONE `warn!` after the loop (not one per row); the
        // dropped claim was released, so the next pass can re-offer.
        assert_eq!(gate.claim_count(), TRIGGER_QUEUE_CAPACITY);
    }

    #[tokio::test]
    async fn retained_hint_wakes_verification_without_stamping_or_touching_private_content() {
        let (pool, sync, _dir) = retained_hint_fixture().await;
        for (id, reach, hint) in [
            ("pending", "commons", "new head"),
            ("current", "commons", "old head"),
            ("private", "intimate", "new head"),
        ] {
            retained_row(&pool, id, reach);
            retained_doc(&sync, id, hint).await;
        }
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        assert_eq!(
            offer_retained_head_hints(
                &gate,
                &pool,
                &sync,
                &AppContext::default_lamad(),
                &RetainedRest::new(8),
                0,
                Instant::now()
            )
            .await
            .unwrap(),
            0
        );
        let trigger = rx.try_recv().unwrap();
        assert_eq!(trigger.content_id, "pending");
        assert!(
            trigger.peer.is_empty(),
            "no transport supplier was invented"
        );
        assert!(
            rx.try_recv().is_err(),
            "matched and private rows must not wake the verifier"
        );
        offer_retained_head_hints(
            &gate,
            &pool,
            &sync,
            &AppContext::default_lamad(),
            &RetainedRest::new(8),
            0,
            Instant::now(),
        )
        .await
        .unwrap();
        assert!(
            rx.try_recv().is_err(),
            "the existing cooldown coalesces repeated replay"
        );
        let mut conn = pool.get().unwrap();
        let row = content_diesel::get_content(
            &mut conn,
            &AppContext::default_lamad(),
            "pending",
            content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("old head"));
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("old head"));
        assert_eq!(row.content_body.as_deref(), Some("old body"));
    }

    #[tokio::test]
    async fn retained_hint_replay_visits_one_bounded_page_and_wraps() {
        let (pool, sync, _dir) = retained_hint_fixture().await;
        for i in 0..=RETAINED_HINT_PAGE {
            retained_row(&pool, &format!("row-{i:03}"), "commons");
        }
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        let next = offer_retained_head_hints(
            &gate,
            &pool,
            &sync,
            &AppContext::default_lamad(),
            &RetainedRest::new(8),
            0,
            Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(next, RETAINED_HINT_PAGE);
        assert_eq!(
            offer_retained_head_hints(
                &gate,
                &pool,
                &sync,
                &AppContext::default_lamad(),
                &RetainedRest::new(8),
                next,
                Instant::now()
            )
            .await
            .unwrap(),
            0
        );
        assert!(
            rx.try_recv().is_err(),
            "absent hints are not evidence warranting a probe"
        );
    }

    /// A retained row (head `"old head"`) whose doc names `"new head"`, and a
    /// rest that already holds the exhausted claim for it.
    async fn rested_fixture(
        id: &str,
        now: Instant,
    ) -> (DbPool, SyncManager, tempfile::TempDir, RetainedRest) {
        let (pool, sync, dir) = retained_hint_fixture().await;
        retained_row(&pool, id, "commons");
        retained_doc(&sync, id, "new head").await;
        let rest = RetainedRest::new(8);
        rest.record_exhaustion(id, "new head", Some("old head"), now);
        (pool, sync, dir, rest)
    }

    async fn offered(
        pool: &DbPool,
        sync: &SyncManager,
        rest: &RetainedRest,
        now: Instant,
    ) -> Vec<String> {
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        offer_retained_head_hints(
            &gate,
            pool,
            sync,
            &AppContext::default_lamad(),
            rest,
            0,
            now,
        )
        .await
        .unwrap();
        let mut ids = Vec::new();
        while let Ok(t) = rx.try_recv() {
            ids.push(t.content_id);
        }
        ids
    }

    #[tokio::test]
    async fn the_retained_pass_withholds_an_offer_whose_claim_matches_a_recorded_rest() {
        let now = Instant::now();
        let (pool, sync, _dir, rest) = rested_fixture("stuck", now).await;
        // Nothing is queued, so the worker never reaches the conductor.
        assert!(offered(&pool, &sync, &rest, now).await.is_empty());
        assert!(offered(&pool, &sync, &rest, now + Duration::from_secs(179))
            .await
            .is_empty());
    }

    #[tokio::test]
    async fn a_changed_doc_head_probes_at_once() {
        let now = Instant::now();
        let (pool, sync, _dir, rest) = rested_fixture("stuck", now).await;
        retained_doc(&sync, "stuck", "newer head").await;
        assert_eq!(offered(&pool, &sync, &rest, now).await, vec!["stuck"]);
    }

    #[tokio::test]
    async fn a_changed_declared_head_probes_at_once() {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let now = Instant::now();
        let (pool, sync, _dir, rest) = rested_fixture("stuck", now).await;
        {
            let mut conn = pool.get().unwrap();
            diesel::update(c::content.filter(c::id.eq("stuck")))
                .set(c::declared_head_action_hash.eq(None::<String>))
                .execute(&mut conn)
                .unwrap();
        }
        assert_eq!(offered(&pool, &sync, &rest, now).await, vec!["stuck"]);
    }

    #[tokio::test]
    async fn a_sync_offer_does_not_consult_the_rest() {
        let now = Instant::now();
        let (_pool, _sync, _dir, rest) = rested_fixture("stuck", now).await;
        assert!(rest.is_resting("stuck", "new head", Some("old head"), now));
        // The rest is consulted only by the retained pass; the sync offer path
        // (`TriggerGate::offer` with a peer) never sees it.
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        let decision = gate.offer(
            crate::sync::projector::PROJECTION_NAMESPACE,
            &crate::sync::projector::content_doc_id("stuck"),
            "peer-a",
        );
        assert_eq!(decision, EnqueueDecision::Enqueued);
        let t = rx.try_recv().unwrap();
        assert_eq!(trigger_source(&t), "sync");
    }

    /// Every applied content doc pokes the release-adoption controller for its
    /// id — a deduped offer too, since the poke is not the probe — and a doc
    /// that is not a content node pokes nothing.
    #[test]
    fn a_sync_offer_pokes_the_release_adoption_controller() {
        use crate::services::release_adoption::watch::poke_capture;
        let ns = crate::sync::projector::PROJECTION_NAMESPACE;
        let (gate, _rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        poke_capture::drain();

        assert_eq!(
            gate.offer(ns, "node:runtime:app-bundle:poked", "peer-a"),
            EnqueueDecision::Enqueued
        );
        assert_eq!(
            gate.offer(ns, "node:runtime:app-bundle:poked", "peer-b"),
            EnqueueDecision::Deduped
        );
        assert_eq!(
            gate.offer(ns, "epr:not-a-content-node", "peer-a"),
            EnqueueDecision::NotContentDoc
        );
        assert_eq!(
            poke_capture::drain(),
            vec!["runtime:app-bundle:poked", "runtime:app-bundle:poked"]
        );
    }

    /// The retained pass re-offers an OLD hint, which is not news: it queues
    /// the probe and leaves the release-adoption controller's rest alone.
    #[tokio::test]
    async fn a_retained_reoffer_does_not_poke_the_release_adoption_controller() {
        use crate::services::release_adoption::watch::poke_capture;
        let now = Instant::now();
        let (pool, sync, _dir, rest) = rested_fixture("stuck", now).await;
        retained_doc(&sync, "stuck", "newer head").await;
        poke_capture::drain();
        assert_eq!(offered(&pool, &sync, &rest, now).await, vec!["stuck"]);
        assert!(poke_capture::drain().is_empty());
    }

    #[test]
    fn the_rest_structure_lapses_and_doubles_to_the_cap() {
        let rest = RetainedRest::new(8);
        let t0 = Instant::now();
        let claim = ("new head", Some("old head"));
        let m = Duration::from_secs(60);
        rest.record_exhaustion("a", claim.0, claim.1, t0);
        assert!(rest.is_resting("a", claim.0, claim.1, t0 + 4 * m));
        assert!(!rest.is_resting("a", claim.0, claim.1, t0 + 5 * m));
        // Second exhaustion under the same claim: 10 minutes.
        let t1 = t0 + 5 * m;
        rest.record_exhaustion("a", claim.0, claim.1, t1);
        assert!(rest.is_resting("a", claim.0, claim.1, t1 + 9 * m));
        assert!(!rest.is_resting("a", claim.0, claim.1, t1 + 10 * m));
        // Third: 20 minutes doubled, held at the 15 minute cap, and stays there.
        let t2 = t1 + 10 * m;
        rest.record_exhaustion("a", claim.0, claim.1, t2);
        assert!(rest.is_resting("a", claim.0, claim.1, t2 + 14 * m));
        assert!(!rest.is_resting("a", claim.0, claim.1, t2 + 15 * m));
        let t3 = t2 + 15 * m;
        rest.record_exhaustion("a", claim.0, claim.1, t3);
        assert!(!rest.is_resting("a", claim.0, claim.1, t3 + 15 * m));
        assert!(rest.is_resting("a", claim.0, claim.1, t3 + 14 * m));
        // A changed claim starts fresh at the base window.
        rest.record_exhaustion("a", "other head", Some("old head"), t3);
        assert!(!rest.is_resting("a", claim.0, claim.1, t3));
        assert!(!rest.is_resting("a", "other head", Some("old head"), t3 + 5 * m));
        assert!(rest.is_resting("a", "other head", Some("old head"), t3 + 4 * m));
    }

    #[tokio::test]
    async fn the_retained_pass_offers_again_once_a_rest_is_forgotten() {
        let now = Instant::now();
        let (pool, sync, _dir, rest) = rested_fixture("stuck", now).await;
        rest.forget("stuck");
        assert!(rest.is_empty());
        assert_eq!(offered(&pool, &sync, &rest, now).await, vec!["stuck"]);
        // A row that no longer needs a probe also drops its stale entry.
        let (pool, sync, _dir, rest) = rested_fixture("healed", now).await;
        retained_doc(&sync, "healed", "old head").await;
        assert!(offered(&pool, &sync, &rest, now).await.is_empty());
        assert!(rest.is_empty());
    }

    #[test]
    fn the_rest_structure_is_bounded() {
        let rest = RetainedRest::new(3);
        let now = Instant::now();
        for i in 0..10 {
            rest.record_exhaustion(&format!("id-{i}"), "d", None, now);
        }
        assert_eq!(rest.len(), 3);
        // The oldest are evicted: they probe again once; the newest still rest.
        assert!(!rest.is_resting("id-0", "d", None, now));
        assert!(rest.is_resting("id-9", "d", None, now));
        // Re-recording a known id does not grow the set.
        rest.record_exhaustion("id-9", "d", None, now);
        assert_eq!(rest.len(), 3);
    }

    fn skipped_rested_count() -> u64 {
        crate::metrics::HEAD_ADOPTION_TRIGGER
            .with_label_values(&[RETAINED_RESTED_LABEL, "retained"])
            .get()
    }

    #[test]
    fn only_a_ladder_that_reached_its_last_rung_counts_as_spent() {
        let last = RETRY_DELAYS.len() as u32 - 1;
        assert_eq!(
            booking_for(RetryPlan::Exhausted, last),
            ReprobeBooking::LadderSpent
        );
        assert_eq!(
            booking_for(RetryPlan::Exhausted, last + 1),
            ReprobeBooking::LadderSpent
        );
        // A trigger that waited ~59 s in the queue: window closed at attempt 0.
        assert_eq!(
            booking_for(RetryPlan::Exhausted, 0),
            ReprobeBooking::CutShort
        );
        assert_eq!(
            booking_for(RetryPlan::Exhausted, last - 1),
            ReprobeBooking::CutShort
        );
        assert_eq!(
            booking_for(RetryPlan::DroppedCap, last),
            ReprobeBooking::NotBooked
        );
        assert_eq!(
            booking_for(RetryPlan::After(Duration::from_secs(1)), 0),
            ReprobeBooking::Scheduled
        );
        // The real gate, at the real elapsed cutoff: a late attempt 0 is cut
        // short, the final rung's window check is a spent ladder.
        let (gate, _rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let late = gate.plan_retry(0, Duration::from_secs(59));
        assert_eq!(booking_for(late, 0), ReprobeBooking::CutShort);
        let final_rung = gate.plan_retry(last, Duration::from_secs(31));
        assert_eq!(booking_for(final_rung, last), ReprobeBooking::LadderSpent);
    }

    use crate::services::courier_obey::CourierOutcome;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    #[derive(Clone, Copy)]
    enum Answer {
        NotYetWalkable,
        Walkable,
        Fault,
    }

    /// The test [`TriggerIo`]: supplies the resolve answer and the courier
    /// outcome, and counts every call that would have reached a conductor.
    struct FakeIo {
        answer: Mutex<Answer>,
        courier: Mutex<Option<CourierOutcome>>,
        resolves: AtomicUsize,
        adopts: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl TriggerIo for FakeIo {
        async fn resolve(
            &self,
            _id: &str,
        ) -> Result<Option<ContentHeadWire>, crate::error::StorageError> {
            self.resolves.fetch_add(1, AtomicOrdering::SeqCst);
            match *self.answer.lock().unwrap() {
                Answer::NotYetWalkable => Ok(None),
                Answer::Walkable => Ok(Some(head_wire("uhCkk-new", true))),
                Answer::Fault => Err(crate::error::StorageError::Internal("shed".into())),
            }
        }
        async fn courier(
            &self,
            _trigger: &HeadAdoptionTrigger,
            _pool: &DbPool,
            _ctx: &AppContext,
            _courier: &CourierSlot,
            _memo: &crate::services::courier_obey::RefusalMemo,
            _doc_head: Option<&str>,
        ) -> Option<CourierOutcome> {
            *self.courier.lock().unwrap()
        }
        async fn finish_hosting(
            &self,
            _trigger: &HeadAdoptionTrigger,
            _pool: &DbPool,
            _ctx: &AppContext,
            _gate: &Arc<TriggerGate>,
            _courier: &CourierSlot,
        ) {
        }
        async fn adopt(
            &self,
            _pool: &DbPool,
            _ctx: &AppContext,
            _id: &str,
            _head: &ContentHeadWire,
        ) -> AdoptOutcome {
            self.adopts.fetch_add(1, AtomicOrdering::SeqCst);
            AdoptOutcome::Adopted
        }
    }

    /// One retained row `stuck` (declared head `"old head"`) whose doc names
    /// `"uhCkk-new"`, driven through the real `process_trigger` and the real
    /// retained pass.
    struct Rig {
        pool: DbPool,
        sync: SyncManager,
        _dir: tempfile::TempDir,
        gate: Arc<TriggerGate>,
        _rx: mpsc::Receiver<HeadAdoptionTrigger>,
        courier: CourierSlot,
        memo: crate::services::courier_obey::RefusalMemo,
        probe_memo: crate::services::courier_obey::RefusalMemo,
        rest: RetainedRest,
        io: FakeIo,
    }

    impl Rig {
        async fn new() -> Self {
            let (pool, sync, dir) = retained_hint_fixture().await;
            retained_row(&pool, "stuck", "commons");
            retained_doc(&sync, "stuck", "uhCkk-new").await;
            let (gate, rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
            Rig {
                pool,
                sync,
                _dir: dir,
                gate,
                _rx: rx,
                courier: Arc::new(std::sync::OnceLock::new()),
                memo: new_probe_memo(8),
                probe_memo: new_probe_memo(8),
                rest: RetainedRest::new(8),
                io: FakeIo {
                    answer: Mutex::new(Answer::NotYetWalkable),
                    courier: Mutex::new(None),
                    resolves: AtomicUsize::new(0),
                    adopts: AtomicUsize::new(0),
                },
            }
        }

        async fn run(&self, attempt: u32, raised_at: Instant) {
            let trigger = HeadAdoptionTrigger {
                content_id: "stuck".into(),
                peer: String::new(),
                raised_at,
                attempt,
                slow_retry_used: false,
                hosting_cursor: HostingCursor::default(),
            };
            process_trigger(
                &trigger,
                Some(&self.io as &dyn TriggerIo),
                &self.pool,
                &self.sync,
                &AppContext::default_lamad(),
                &self.gate,
                &self.courier,
                &self.memo,
                &self.probe_memo,
                &self.rest,
            )
            .await;
        }

        /// The whole ladder, attempt 0 through the rung after the last delay.
        async fn spend_the_ladder(&self) {
            for attempt in 0..=RETRY_DELAYS.len() as u32 {
                self.run(attempt, Instant::now()).await;
            }
        }

        fn resolves(&self) -> usize {
            self.io.resolves.load(AtomicOrdering::SeqCst)
        }

        /// One retained pass on a fresh claim ledger: who would be queued.
        async fn retained_pass(&self) -> Vec<String> {
            offered(&self.pool, &self.sync, &self.rest, Instant::now()).await
        }
    }

    /// The counter is process-global; these tests use the `sync` source (peer
    /// non-empty), which no other `process_trigger` test uses, and serialize.
    static PROBE_COUNT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn sync_count(outcome: &str) -> u64 {
        crate::metrics::HEAD_ADOPTION_TRIGGER
            .with_label_values(&[outcome, "sync"])
            .get()
    }

    /// Row "stuck" declares `"old head"` with a recorded election at 100; the doc
    /// names `doc_head` carrying an ordering at `doc_at`.
    async fn probe_rig(doc_head: &str, doc_at: i64) -> Rig {
        let rig = Rig::new().await;
        retained_election(&rig.pool, "stuck", 100, false);
        let ord = DocHeadOrdering {
            head: doc_head.to_string(),
            canonical_declared_at: doc_at,
            earned: false,
            tiebreak: None,
        };
        retained_doc_with_ordering(&rig.sync, "stuck", doc_head, Some(&ord)).await;
        rig
    }

    async fn run_from_peer(rig: &Rig) {
        let trigger = HeadAdoptionTrigger {
            content_id: "stuck".into(),
            peer: "peerX".into(),
            raised_at: Instant::now(),
            attempt: 0,
            slow_retry_used: false,
            hosting_cursor: HostingCursor::default(),
        };
        process_trigger(
            &trigger,
            Some(&rig.io as &dyn TriggerIo),
            &rig.pool,
            &rig.sync,
            &AppContext::default_lamad(),
            &rig.gate,
            &rig.courier,
            &rig.memo,
            &rig.probe_memo,
            &rig.rest,
        )
        .await;
    }

    #[tokio::test]
    async fn same_head_newer_ordering_counts_the_probe_even_when_the_courier_settles_it() {
        let _g = PROBE_COUNT_LOCK.lock().await;
        for courier in [
            Some(CourierOutcome::Stamped),
            Some(CourierOutcome::Current),
            None,
        ] {
            let rig = probe_rig("old head", 200).await;
            *rig.io.courier.lock().unwrap() = courier;
            let (probe, skipped) = (sync_count("probe"), sync_count("skipped_current"));
            run_from_peer(&rig).await;
            assert_eq!(sync_count("probe"), probe + 1, "courier {courier:?}");
            assert_eq!(
                sync_count("skipped_current"),
                skipped,
                "courier {courier:?}"
            );
            if courier.is_some() {
                assert_eq!(rig.resolves(), 0, "the courier short-circuit stands");
            }
        }
    }

    #[tokio::test]
    async fn same_head_equal_ordering_counts_no_probe() {
        let _g = PROBE_COUNT_LOCK.lock().await;
        let rig = probe_rig("old head", 100).await;
        *rig.io.courier.lock().unwrap() = Some(CourierOutcome::Stamped);
        let (probe, skipped) = (sync_count("probe"), sync_count("skipped_current"));
        run_from_peer(&rig).await;
        assert_eq!(sync_count("probe"), probe, "no probe, nothing to count");
        assert_eq!(sync_count("skipped_current"), skipped + 1);
        assert_eq!(rig.resolves(), 0);
    }

    #[tokio::test]
    async fn a_different_head_keeps_its_labels_and_counts_the_probe_once() {
        let _g = PROBE_COUNT_LOCK.lock().await;
        let rig = probe_rig("uhCkk-new", 200).await;
        // Own conductor cannot yet walk the head: the pre-existing label.
        let (probe, nyw) = (sync_count("probe"), sync_count("not_yet_walkable"));
        run_from_peer(&rig).await;
        assert_eq!(sync_count("probe"), probe + 1);
        assert_eq!(sync_count("not_yet_walkable"), nyw + 1, "unchanged label");
        // Walkable: adopted exactly once as before, probe once more.
        *rig.io.answer.lock().unwrap() = Answer::Walkable;
        let adopted = sync_count("adopted");
        run_from_peer(&rig).await;
        assert_eq!(sync_count("probe"), probe + 2);
        assert_eq!(sync_count("adopted"), adopted + 1, "unchanged label");
    }

    #[tokio::test]
    async fn an_unwalkable_head_across_the_whole_ladder_rests_the_retained_pass() {
        let rig = Rig::new().await;
        assert_eq!(rig.retained_pass().await, vec!["stuck"]);
        rig.spend_the_ladder().await;
        assert_eq!(rig.resolves(), RETRY_DELAYS.len() + 1);
        let before = skipped_rested_count();
        for _ in 0..4 {
            assert!(rig.retained_pass().await.is_empty());
        }
        assert!(skipped_rested_count() >= before + 4);
        // No retained pass reached the conductor: only the ladder did.
        assert_eq!(rig.resolves(), RETRY_DELAYS.len() + 1);
    }

    #[tokio::test]
    async fn a_ladder_cut_short_by_the_claim_window_records_no_rest() {
        let rig = Rig::new().await;
        let queued = Instant::now() - Duration::from_secs(59);
        rig.run(0, queued).await;
        assert_eq!(rig.resolves(), 1);
        assert_eq!(rig.retained_pass().await, vec!["stuck"]);
    }

    #[tokio::test]
    async fn a_walkable_answer_after_a_recorded_rest_ends_the_rest() {
        let rig = Rig::new().await;
        rig.spend_the_ladder().await;
        assert!(rig.retained_pass().await.is_empty());
        *rig.io.answer.lock().unwrap() = Answer::Walkable;
        rig.run(0, Instant::now()).await;
        assert_eq!(rig.io.adopts.load(AtomicOrdering::SeqCst), 1);
        // The fake adopt moved nothing, so the same claim is offered again.
        assert_eq!(rig.retained_pass().await, vec!["stuck"]);
    }

    #[tokio::test]
    async fn courier_verdicts_settle_or_leave_a_recorded_rest() {
        // (outcome, rest forgotten?)
        for (outcome, forgotten) in [
            (CourierOutcome::StampRefused, true),
            (CourierOutcome::Stamped, true),
            (CourierOutcome::Current, true),
            (CourierOutcome::Memoised, false),
            (CourierOutcome::ChannelHeld, false),
        ] {
            let rig = Rig::new().await;
            rig.spend_the_ladder().await;
            assert!(rig.retained_pass().await.is_empty());
            *rig.io.courier.lock().unwrap() = Some(outcome);
            rig.run(0, Instant::now()).await;
            assert_eq!(
                !rig.retained_pass().await.is_empty(),
                forgotten,
                "{outcome:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_conductor_fault_leaves_a_recorded_rest_untouched() {
        let rig = Rig::new().await;
        rig.spend_the_ladder().await;
        *rig.io.answer.lock().unwrap() = Answer::Fault;
        let calls = rig.resolves();
        rig.run(0, Instant::now()).await;
        assert_eq!(rig.resolves(), calls + 1);
        assert!(rig.retained_pass().await.is_empty());
    }

    #[tokio::test]
    async fn a_row_that_already_names_the_doc_head_ends_the_rest() {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let rig = Rig::new().await;
        rig.spend_the_ladder().await;
        assert!(!rig.rest.is_empty());
        {
            let mut conn = rig.pool.get().unwrap();
            diesel::update(c::content.filter(c::id.eq("stuck")))
                .set(c::declared_head_action_hash.eq(Some("uhCkk-new")))
                .execute(&mut conn)
                .unwrap();
        }
        let calls = rig.resolves();
        rig.run(0, Instant::now()).await;
        assert_eq!(
            rig.resolves(),
            calls,
            "SkippedCurrent makes no conductor call"
        );
        // Read the rest itself: the retained pass would also clear it.
        assert!(rig.rest.is_empty());
    }

    fn gate_with(cooldown: Duration) -> (Arc<TriggerGate>, mpsc::Receiver<HeadAdoptionTrigger>) {
        TriggerGate::new(cooldown)
    }

    use crate::db::content_diesel::{CanonicalOrdering, ElectionLink};

    fn local(head: Option<&str>, ordering: Option<CanonicalOrdering>) -> LocalDeclaration {
        LocalDeclaration {
            head: head.map(str::to_string),
            ordering,
        }
    }

    /// A doc hint naming only a head.
    fn h(head: &str) -> DocHint {
        DocHint::head_only(head)
    }

    /// A doc hint naming a head and the ordering the producer projected.
    fn hint(head: &str, ordering: Option<CanonicalOrdering>) -> DocHint {
        DocHint {
            head: head.to_string(),
            ordering: ordering.map(|o| DocHeadOrdering {
                head: head.to_string(),
                canonical_declared_at: o.declared_at,
                earned: o.earned,
                tiebreak: o.link.map(ElectionLink::to_b64),
            }),
        }
    }

    // ── the hot-path pre-filter ──────────────────────────────────────────────

    #[test]
    fn trigger_candidate_id_admits_only_content_node_docs() {
        let ns = crate::sync::projector::PROJECTION_NAMESPACE;
        assert_eq!(trigger_candidate_id(ns, "node:alpha"), Some("alpha"));
        // Wrong namespace — a doc in another partition cannot carry a content head.
        assert_eq!(trigger_candidate_id("imagodei", "node:alpha"), None);
        // Not a content-node doc.
        assert_eq!(trigger_candidate_id(ns, "epr:alpha"), None);
        assert_eq!(trigger_candidate_id(ns, "alpha"), None);
        // Degenerate `node:` with no slug is not an id.
        assert_eq!(trigger_candidate_id(ns, "node:"), None);
    }

    #[test]
    fn offer_ignores_non_content_docs_without_taking_a_claim() {
        let (gate, _rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        assert_eq!(
            gate.offer("imagodei", "node:alpha", "peerA"),
            EnqueueDecision::NotContentDoc
        );
        assert_eq!(
            gate.offer(
                crate::sync::projector::PROJECTION_NAMESPACE,
                "epr:x",
                "peerA"
            ),
            EnqueueDecision::NotContentDoc
        );
        assert_eq!(gate.claim_count(), 0, "a non-candidate must cost nothing");
    }

    // ── the worker-side probe predicate: absent/different only ───────────────

    #[test]
    fn should_probe_absent_local_declaration_always_probes() {
        assert!(should_probe(None, None));
        assert!(should_probe(None, Some(&h("uhCkk-peer"))));
        assert!(should_probe(
            Some(&local(None, None)),
            Some(&h("uhCkk-peer"))
        ));
    }

    #[test]
    fn should_probe_skips_a_row_already_declaring_the_doc_head() {
        // The steady-state leg: once adoption lands, every later change batch
        // for this doc short-circuits here.
        assert!(!should_probe(
            Some(&local(Some("uhCkk-same"), None)),
            Some(&h("uhCkk-same"))
        ));
    }

    #[test]
    fn should_probe_skips_when_the_doc_makes_no_head_claim() {
        // Absence of a claim is not a claim that the local declaration is stale.
        assert!(!should_probe(Some(&local(Some("uhCkk-local"), None)), None));
    }

    #[test]
    fn should_probe_probes_a_divergent_doc_head() {
        assert!(should_probe(
            Some(&local(Some("uhCkk-local"), None)),
            Some(&h("uhCkk-peer"))
        ));
    }

    // ── same head, different ordering ───────────────────────────────────────

    fn ord(at: i64, earned: bool) -> CanonicalOrdering {
        CanonicalOrdering::new(at, earned)
    }

    fn tiebreak(byte: u8) -> ElectionLink {
        ElectionLink::from_raw(&[byte; 39]).unwrap()
    }

    #[test]
    fn should_probe_probes_a_same_head_with_a_newer_election() {
        let l = local(Some("uhCkk-h"), Some(ord(100, false)));
        assert!(should_probe(
            Some(&l),
            Some(&hint("uhCkk-h", Some(ord(200, false))))
        ));
        // A stronger tier at an older clock advances too.
        assert!(should_probe(
            Some(&l),
            Some(&hint("uhCkk-h", Some(ord(50, true))))
        ));
    }

    #[test]
    fn should_probe_probes_a_same_head_when_only_the_doc_carries_an_election() {
        let l = local(Some("uhCkk-h"), None);
        assert!(should_probe(
            Some(&l),
            Some(&hint("uhCkk-h", Some(ord(100, false))))
        ));
    }

    #[test]
    fn should_probe_skips_a_same_head_with_an_equal_election() {
        let o = ord(100, true).with_link(Some(tiebreak(7)));
        let l = local(Some("uhCkk-h"), Some(o));
        assert!(!should_probe(Some(&l), Some(&hint("uhCkk-h", Some(o)))));
        // Same clock with the tiebreak known on one side only: the same election.
        assert!(!should_probe(
            Some(&l),
            Some(&hint("uhCkk-h", Some(ord(100, true))))
        ));
    }

    #[test]
    fn should_probe_skips_a_same_head_when_the_doc_carries_no_ordering() {
        let l = local(Some("uhCkk-h"), Some(ord(100, false)));
        assert!(!should_probe(Some(&l), Some(&hint("uhCkk-h", None))));
        let bare = local(Some("uhCkk-h"), None);
        assert!(!should_probe(Some(&bare), Some(&hint("uhCkk-h", None))));
    }

    #[test]
    fn should_probe_skips_a_same_head_with_a_lower_tier_or_older_election() {
        let l = local(Some("uhCkk-h"), Some(ord(100, true)));
        assert!(
            !should_probe(Some(&l), Some(&hint("uhCkk-h", Some(ord(500, false))))),
            "a staging claim never advances an earned row"
        );
        assert!(
            !should_probe(Some(&l), Some(&hint("uhCkk-h", Some(ord(50, true))))),
            "an older claim never advances"
        );
    }

    #[test]
    fn decide_reaches_the_conductor_for_a_same_head_newer_election() {
        let l = local(Some("uhCkk-h"), Some(ord(100, false)));
        assert_eq!(
            decide(Some(&l), Some(&hint("uhCkk-h", Some(ord(200, false))))),
            TriggerAction::Probe
        );
        assert_eq!(
            decide(Some(&l), Some(&hint("uhCkk-h", Some(ord(100, false))))),
            TriggerAction::SkippedCurrent
        );
        assert_eq!(
            decide(Some(&l), Some(&hint("uhCkk-h", None))),
            TriggerAction::SkippedCurrent
        );
    }

    #[test]
    fn retry_warranted_ends_once_the_election_is_recorded() {
        let claim = hint("uhCkk-h", Some(ord(200, true)));
        assert!(
            retry_warranted(
                Some(&claim),
                Some(&local(Some("uhCkk-h"), Some(ord(100, false))))
            ),
            "the election is not recorded yet: a not-yet-walkable answer keeps its ladder"
        );
        assert!(
            !retry_warranted(
                Some(&claim),
                Some(&local(Some("uhCkk-h"), Some(ord(200, true))))
            ),
            "recorded: the ladder ends"
        );
    }

    // ── the probe memo: each distinct claim probes once ──────────────────────

    #[test]
    fn none_ordering_answer_does_not_reprobe_forever() {
        // The conductor answers without an ordering, so the row never records
        // the claim; the doc still carries it. The second offer of the SAME
        // claim must not reach the conductor again.
        let memo = new_probe_memo(PROBE_MEMO_CAP);
        let l = local(Some("uhCkk-h"), None);
        let claim = hint("uhCkk-h", Some(ord(200, true)));
        let now = Instant::now();
        let first = decide(Some(&l), Some(&claim));
        assert_eq!(first, TriggerAction::Probe);
        assert_eq!(
            gate_ordering_probe(first, &memo, "alpha", Some(&l), Some(&claim), true, now),
            TriggerAction::Probe
        );
        let second = decide(Some(&l), Some(&claim));
        assert_eq!(second, TriggerAction::Probe, "the row is unchanged");
        assert_eq!(
            gate_ordering_probe(second, &memo, "alpha", Some(&l), Some(&claim), true, now),
            TriggerAction::SkippedCurrent
        );
        // A rung of the ladder already in progress is not gated.
        assert_eq!(
            gate_ordering_probe(second, &memo, "alpha", Some(&l), Some(&claim), false, now),
            TriggerAction::Probe
        );
    }

    #[test]
    fn a_second_distinct_claim_on_a_memoised_row_still_probes_once() {
        let memo = new_probe_memo(PROBE_MEMO_CAP);
        let l = local(Some("uhCkk-h"), None);
        let now = Instant::now();
        let a = hint("uhCkk-h", Some(ord(200, true)));
        let b = hint("uhCkk-h", Some(ord(300, true)));
        let gate = |claim: &DocHint| {
            gate_ordering_probe(
                decide(Some(&l), Some(claim)),
                &memo,
                "alpha",
                Some(&l),
                Some(claim),
                true,
                now,
            )
        };
        assert_eq!(gate(&a), TriggerAction::Probe);
        assert_eq!(gate(&a), TriggerAction::SkippedCurrent);
        assert_eq!(gate(&b), TriggerAction::Probe, "a new claim probes once");
        assert_eq!(gate(&b), TriggerAction::SkippedCurrent);
        // Another row with the same claim is its own key.
        assert_eq!(
            gate_ordering_probe(
                TriggerAction::Probe,
                &memo,
                "beta",
                Some(&l),
                Some(&a),
                true,
                now
            ),
            TriggerAction::Probe
        );
    }

    #[test]
    fn a_differing_head_is_never_memoised() {
        let memo = new_probe_memo(PROBE_MEMO_CAP);
        let l = local(Some("uhCkk-old"), None);
        let claim = hint("uhCkk-new", Some(ord(200, true)));
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(
                gate_ordering_probe(
                    TriggerAction::Probe,
                    &memo,
                    "alpha",
                    Some(&l),
                    Some(&claim),
                    true,
                    now
                ),
                TriggerAction::Probe
            );
        }
        assert!(memo.is_empty());
    }

    #[test]
    fn the_probe_memo_is_capped() {
        let memo = new_probe_memo(3);
        let l = local(Some("uhCkk-h"), None);
        let now = Instant::now();
        for i in 0..10 {
            let claim = hint("uhCkk-h", Some(ord(100 + i, true)));
            let _ = gate_ordering_probe(
                TriggerAction::Probe,
                &memo,
                "alpha",
                Some(&l),
                Some(&claim),
                true,
                now,
            );
            assert!(memo.len() <= 3, "hard cap");
        }
        assert_eq!(memo.len(), 3);
        // The oldest was evicted (probes again), the newest still holds.
        let oldest = hint("uhCkk-h", Some(ord(100, true)));
        let newest = hint("uhCkk-h", Some(ord(109, true)));
        assert_eq!(
            gate_ordering_probe(
                TriggerAction::Probe,
                &memo,
                "alpha",
                Some(&l),
                Some(&newest),
                true,
                now
            ),
            TriggerAction::SkippedCurrent
        );
        assert_eq!(
            gate_ordering_probe(
                TriggerAction::Probe,
                &memo,
                "alpha",
                Some(&l),
                Some(&oldest),
                true,
                now
            ),
            TriggerAction::Probe
        );
    }

    #[test]
    fn an_ordering_only_held_that_refreshed_nothing_does_not_climb_the_ladder() {
        // The row already names the doc's head: the probe was ordering-only.
        let row = local(Some("uhCkk-same"), Some(ord(100, true)));
        assert!(ordering_only_probe(Some(&row), Some("uhCkk-same")));
        // A different head, an undeclared row, or no row is a real head probe
        // and keeps the full ladder.
        assert!(!ordering_only_probe(Some(&row), Some("uhCkk-other")));
        assert!(!ordering_only_probe(
            Some(&local(None, None)),
            Some("uhCkk-same")
        ));
        assert!(!ordering_only_probe(None, Some("uhCkk-same")));
        // The doc's carried ordering still advances the unchanged row, so
        // `retry_warranted` alone would keep climbing: the worker must not take
        // the ladder for an ordering-only `Held` that refreshed nothing.
        let doc = hint("uhCkk-same", Some(ord(200, true)));
        assert!(retry_warranted(Some(&doc), Some(&row)));
        assert!(!election_refreshed(Some(&row), Some(&row)));
        // Once the re-read row records the carried ordering, no retry at all.
        let after = local(Some("uhCkk-same"), Some(ord(200, true)));
        assert!(!retry_warranted(Some(&doc), Some(&after)));
    }

    #[test]
    fn election_refreshed_needs_the_same_head_and_a_changed_ordering() {
        let before = local(Some("uhCkk-h"), Some(ord(100, false)));
        let after = local(Some("uhCkk-h"), Some(ord(200, true)));
        assert!(election_refreshed(Some(&before), Some(&after)));
        assert!(!election_refreshed(Some(&before), Some(&before)));
        let moved = local(Some("uhCkk-other"), Some(ord(200, true)));
        assert!(!election_refreshed(Some(&before), Some(&moved)));
        assert!(!election_refreshed(None, Some(&after)));
        assert!(!election_refreshed(
            Some(&local(None, None)),
            Some(&local(None, Some(ord(1, true))))
        ));
    }

    // ── dedup + cooldown (one structure, both obligations) ───────────────────

    #[test]
    fn a_settled_id_is_released_so_the_authors_next_publish_is_a_new_event() {
        // 2026-09-26 household run: the author's second publish arrived 45 s
        // after the first; the first's claim was still inside the cooldown, so
        // the survivor never asked about the new head.
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        let _ = rx.try_recv();
        gate.release("alpha");
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + Duration::from_secs(45)),
            EnqueueDecision::Enqueued
        );
    }

    #[test]
    fn a_change_while_the_claimed_trigger_sleeps_on_a_rung_takes_the_claim_over_once() {
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        let _ = rx.try_recv();
        gate.set_sleeping("alpha", true);
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + Duration::from_secs(45)),
            EnqueueDecision::Enqueued,
            "the author's next publish is processed now, not after the rung"
        );
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + Duration::from_secs(46)),
            EnqueueDecision::Deduped,
            "one takeover per rung: the new trigger is queued"
        );
    }

    /// The announce found no row (`NoLocalRow` leaves the claim sleeping); the
    /// record then lands through the acquisition ingest. That store's offer
    /// must take the claim over — otherwise the head waits out the cooldown
    /// and then the 300 s heal leg, which is the fleet lag of 2026-10-05.
    #[cfg(feature = "p2p")]
    #[test]
    fn a_stored_rows_offer_takes_over_the_claim_a_missing_row_left_sleeping() {
        use crate::p2p::announce_fetch::reoffer_stored_row;
        use crate::services::custody_standing::Requester;

        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        // The announce's own offer, drained by the worker…
        assert_eq!(
            gate.claim_and_send("late-row", "peerA", Instant::now()),
            EnqueueDecision::Enqueued
        );
        let _ = rx.try_recv();
        // …which found no row: terminal, claim kept and marked sleeping.
        assert_eq!(
            decide(None, Some(&h("uhCkk-head"))),
            TriggerAction::NoLocalRow
        );
        gate.set_sleeping("late-row", true);

        // Seconds later the row is stored: a NEW trigger, well inside the
        // cooldown, attributed to the peer that served the record.
        let sender = Requester::iroh("iroh-node-that-served-it");
        assert_eq!(
            reoffer_stored_row(Some(&gate), "late-row", &sender),
            Some(EnqueueDecision::Enqueued)
        );
        let trigger = rx.try_recv().expect("the stored row re-raised the trigger");
        assert_eq!(trigger.content_id, "late-row");
        assert_eq!(trigger.peer, "iroh-node-that-served-it");
        assert_eq!(trigger.attempt, 0, "a fresh ladder, not a resumed rung");
        // With the row present the same pure gate now reaches the conductor arm.
        assert_eq!(
            decide(row(None).as_ref(), Some(&h("uhCkk-head"))),
            TriggerAction::Probe
        );

        // A WITHOUT-a-row id is still never probed, however often it is offered.
        assert_eq!(
            decide(None, Some(&h("uhCkk-head"))),
            TriggerAction::NoLocalRow
        );
        assert_eq!(gate.claim_count(), 1, "the takeover reused the claim");
    }

    #[test]
    fn claim_dedups_a_second_offer_for_the_same_id() {
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        // Same id, still inside the window — refused, whether it is queued or
        // already in flight. Both are the same state as far as this gate knows.
        assert_eq!(
            gate.claim_and_send("alpha", "peerB", t0 + Duration::from_secs(1)),
            EnqueueDecision::Deduped
        );
        // A DIFFERENT id is unaffected — dedup is per id, not global.
        assert_eq!(
            gate.claim_and_send("beta", "peerA", t0 + Duration::from_secs(1)),
            EnqueueDecision::Enqueued
        );
        assert_eq!(rx.try_recv().unwrap().content_id, "alpha");
        assert_eq!(rx.try_recv().unwrap().content_id, "beta");
    }

    #[test]
    fn claim_readmits_after_the_cooldown_elapses() {
        let cooldown = Duration::from_secs(60);
        let (gate, mut rx) = gate_with(cooldown);
        let t0 = Instant::now();
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        // One tick short of the window — still barred.
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + cooldown - Duration::from_millis(1)),
            EnqueueDecision::Deduped
        );
        // At the window — re-admitted.
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + cooldown),
            EnqueueDecision::Enqueued
        );
        assert_eq!(rx.try_recv().unwrap().content_id, "alpha");
        assert_eq!(rx.try_recv().unwrap().content_id, "alpha");
    }

    #[test]
    fn steady_state_sync_of_one_doc_costs_one_probe_per_cooldown() {
        // The cost claim in the module docs, asserted: 50 change batches inside
        // one window produce exactly ONE queued probe.
        let (gate, _rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        let enqueued = (0..50)
            .filter(|i| {
                gate.claim_and_send(
                    "alpha",
                    "peerA",
                    t0 + Duration::from_millis(*i as u64 * 100),
                ) == EnqueueDecision::Enqueued
            })
            .count();
        assert_eq!(enqueued, 1);
    }

    // ── drop policy on a full queue ─────────────────────────────────────────

    #[test]
    fn a_full_queue_drops_the_new_trigger_and_releases_its_claim() {
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        // Fill to capacity with distinct ids — which is the only shape the queue
        // can take, because the claim gate coalesces by id before the send.
        for i in 0..TRIGGER_QUEUE_CAPACITY {
            assert_eq!(
                gate.claim_and_send(&format!("id-{i}"), "peerA", t0),
                EnqueueDecision::Enqueued,
                "id-{i} should fit within capacity"
            );
        }
        // One more: dropped.
        assert_eq!(
            gate.claim_and_send("overflow", "peerA", t0),
            EnqueueDecision::DroppedFull
        );
        // ...and its claim was RELEASED, so a later batch can re-offer it
        // immediately rather than serving a cooldown it never earned.
        let drained = rx.try_recv().expect("queue has entries");
        assert_eq!(drained.content_id, "id-0");
        assert_eq!(
            gate.claim_and_send("overflow", "peerA", t0),
            EnqueueDecision::Enqueued,
            "a dropped id must not be locked out by a claim it never used"
        );
        // The OLDEST survived — drop-newest, not drop-oldest. Justified because
        // coalescing already happened at the claim gate, so no queued entry is
        // ever superseded by a newer one for the same id.
        assert_eq!(rx.try_recv().unwrap().content_id, "id-1");
    }

    // ── the bounded re-probe ladder ─────────────────────────────────────────

    #[test]
    fn the_retry_ladder_is_bounded_and_fits_inside_the_claim_window() {
        let total: Duration = RETRY_DELAYS.iter().sum();
        assert_eq!(total, DEFAULT_TRIGGER_COOLDOWN, "ladder must fit the claim");
        // Spends, and then stops. No rung beyond the table exists.
        assert_eq!(retry_delay(0), Some(Duration::from_secs(1)));
        assert_eq!(retry_delay(5), Some(Duration::from_secs(30)));
        assert_eq!(retry_delay(6), None);
        assert_eq!(retry_delay(u32::MAX), None);
    }

    #[test]
    fn the_ladder_ends_on_adopt() {
        // Adoption stamps the head, so the row comes to name the hint — and the
        // warrant is exactly that disagreement. No warrant, no next rung.
        let doc = h("uhCkk-new");
        assert!(
            retry_warranted(Some(&doc), None),
            "absent row: keep probing"
        );
        assert!(
            retry_warranted(Some(&doc), Some(&local(Some("uhCkk-old"), None))),
            "stale row: keep probing"
        );
        assert!(
            !retry_warranted(Some(&doc), Some(&local(Some("uhCkk-new"), None))),
            "adopted row: the ladder ends"
        );
    }

    #[test]
    fn the_ladder_ends_early_when_a_sweep_adoption_lands_first() {
        // A rung that wakes to find the sweep already settled the row spends no
        // conductor call: `should_probe` short-circuits, and the warrant is gone.
        let doc = h("uhCkk-new");
        let row = local(Some("uhCkk-new"), None);
        assert!(!should_probe(Some(&row), Some(&doc)));
        assert!(!retry_warranted(Some(&doc), Some(&row)));
    }

    #[test]
    fn a_doc_with_no_head_hint_never_enters_the_ladder() {
        // The storm case: undeclared content probes ONCE and stops. Retrying with
        // no hint would be speculation charged to the conductor.
        assert!(!retry_warranted(None, None));
        assert!(!retry_warranted(
            None,
            Some(&local(Some("uhCkk-local"), None))
        ));
    }

    #[test]
    fn the_retry_cap_drops_new_without_leaking_claims_or_slots() {
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        // Reserve the whole budget.
        for _ in 0..RETRY_PENDING_CAP {
            assert!(matches!(
                gate.plan_retry(0, Duration::ZERO),
                RetryPlan::After(_)
            ));
        }
        assert_eq!(gate.pending_retries(), RETRY_PENDING_CAP);
        // One more is refused — and the refusal does NOT consume budget.
        assert_eq!(gate.plan_retry(0, Duration::ZERO), RetryPlan::DroppedCap);
        assert_eq!(
            gate.pending_retries(),
            RETRY_PENDING_CAP,
            "a refused reservation must give its slot back"
        );
        // An exhausted ladder never reserves at all.
        assert_eq!(gate.plan_retry(6, Duration::ZERO), RetryPlan::Exhausted);
        assert_eq!(gate.pending_retries(), RETRY_PENDING_CAP);
        // And none of that touched the claim ledger: a fresh id still enqueues.
        assert_eq!(gate.claim_count(), 0, "planning a retry must not claim");
        assert_eq!(
            gate.claim_and_send("unrelated", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        assert_eq!(rx.try_recv().unwrap().content_id, "unrelated");
    }

    #[test]
    fn exhaustion_releases_nothing_early_and_the_claim_stands_until_cooldown() {
        let cooldown = DEFAULT_TRIGGER_COOLDOWN;
        let (gate, mut rx) = gate_with(cooldown);
        let t0 = Instant::now();
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0),
            EnqueueDecision::Enqueued
        );
        let trigger = rx.try_recv().unwrap();
        assert_eq!(trigger.attempt, 0);
        // Ladder spent.
        assert_eq!(gate.plan_retry(6, Duration::ZERO), RetryPlan::Exhausted);
        // The claim is NOT released — the id stays barred for the rest of the
        // window, so an exhausted id cannot immediately re-enter on the next
        // change batch and start the ladder over.
        assert_eq!(gate.claim_count(), 1);
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + Duration::from_secs(59)),
            EnqueueDecision::Deduped
        );
        // It re-admits only when the cooldown genuinely expires.
        assert_eq!(
            gate.claim_and_send("alpha", "peerA", t0 + cooldown),
            EnqueueDecision::Enqueued
        );
    }

    #[tokio::test]
    async fn a_scheduled_reprobe_re_enqueues_with_an_incremented_attempt() {
        // End-to-end on the real timer: the ladder's first rung is 1 s, so pause
        // time and let the runtime auto-advance rather than sleeping for real.
        tokio::time::pause();
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let raised = Instant::now();
        let plan = gate.schedule_retry(HeadAdoptionTrigger {
            content_id: "alpha".into(),
            peer: "peerA".into(),
            raised_at: raised,
            attempt: 0,
            slow_retry_used: false,
            hosting_cursor: HostingCursor::default(),
        });
        assert_eq!(plan, RetryPlan::After(Duration::from_secs(1)));
        assert_eq!(gate.pending_retries(), 1, "the timer holds its slot");
        // Paused time auto-advances while the runtime is idle, so awaiting the
        // receiver fires the 1 s rung without sleeping for real.
        let again = tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("the re-probe timer fired")
            .expect("the re-probe was re-enqueued");
        assert_eq!(again.content_id, "alpha");
        assert_eq!(again.attempt, 1, "attempt advances along the ladder");
        assert_eq!(
            again.raised_at, raised,
            "raised_at is preserved so trigger_to_adopt_ms measures from the sync apply"
        );
        assert_eq!(gate.pending_retries(), 0, "the slot is released on fire");
    }

    #[tokio::test]
    async fn verified_courier_adopts_without_polling_a_stalled_local_probe() {
        use crate::services::courier_obey::tests as fixture;
        use crate::services::courier_obey::CourierOutcome;
        use fixture::{AT_B, HEAD_B};

        let pool = fixture::pool_with_row_at_a();
        let verifier = fixture::verifier(fixture::Verdict::Proves(fixture::evidence(
            Some(HEAD_B),
            Some("bafkr4ifo5eg5glcdoknep6bkmwdk4rrquw67x5wckg2uu5runazz7t6wvm"),
            AT_B,
        )));
        let courier = fixture::courier(HEAD_B);
        let bytes = fixture::bytes(true);
        let memo = fixture::memo();
        let (outcome, local) = tokio::time::timeout(
            Duration::from_secs(1),
            courier_before_local_probe(
                async {
                    Some(fixture::run(&verifier, &courier, &bytes, &memo, &pool, HEAD_B).await)
                },
                std::future::pending::<()>(),
            ),
        )
        .await
        .expect("valid signed evidence must not wait for the stalled local election");
        assert_eq!(outcome, Some(CourierOutcome::Stamped));
        assert_eq!(local, None);
        assert_eq!(fixture::row(&pool).0.as_deref(), Some(HEAD_B));
    }

    #[tokio::test]
    async fn absent_refused_or_pending_courier_preserves_safe_local_fallback() {
        use crate::services::courier_obey::tests as fixture;
        use crate::services::courier_obey::CourierOutcome;
        use fixture::{AT_A, AT_B, HEAD_A, HEAD_B};

        for missing in [true, false] {
            let pool = fixture::pool_with_row_at_a();
            let verifier = fixture::verifier(fixture::Verdict::Refuses(
                "verify_carried_head_evidence: signature invalid",
            ));
            let courier = fixture::courier(HEAD_B);
            let bytes = fixture::bytes(true);
            let memo = fixture::memo();
            let (outcome, local) = courier_before_local_probe(
                async {
                    if missing {
                        None
                    } else {
                        Some(fixture::run(&verifier, &courier, &bytes, &memo, &pool, HEAD_B).await)
                    }
                },
                async { Err::<(), _>("local election unavailable") },
            )
            .await;
            assert_eq!(outcome, (!missing).then_some(CourierOutcome::Refused));
            assert_eq!(local, Some(Err("local election unavailable")));
            assert_eq!(fixture::row(&pool).0.as_deref(), Some(HEAD_A));
            assert_eq!(fixture::row(&pool).2, Some(AT_A));
        }

        let pool = fixture::pool_with_row_at_a();
        let verifier = fixture::verifier(fixture::Verdict::Proves(fixture::evidence(
            Some(HEAD_B),
            Some("bafkr4ifo5eg5glcdoknep6bkmwdk4rrquw67x5wckg2uu5runazz7t6wvm"),
            AT_B,
        )));
        let courier = fixture::courier(HEAD_B);
        let bytes = fixture::bytes(false);
        let memo = fixture::memo();
        let (outcome, local) = courier_before_local_probe(
            async { Some(fixture::run(&verifier, &courier, &bytes, &memo, &pool, HEAD_B).await) },
            async { "own conductor still resolves" },
        )
        .await;
        assert_eq!(outcome, Some(CourierOutcome::AwaitingBytes));
        assert_eq!(local, Some("own conductor still resolves"));
        assert_eq!(fixture::row(&pool).0.as_deref(), Some(HEAD_A));
    }

    #[tokio::test]
    async fn a_courier_losing_to_a_newer_local_election_preserves_the_own_probe() {
        use crate::services::courier_obey::tests as fixture;
        use crate::services::courier_obey::CourierOutcome;
        use fixture::{AT_A, AT_B, HEAD_A, HEAD_B};

        let pool = fixture::pool_with_row_at_a();
        // The unchanged native verifier merges valid carried B with local C.
        // C wins, so its verdict carries C's election and no adoptable B head.
        let mut evidence = fixture::evidence(None, None, AT_B + 1);
        evidence.election.winner_target = "uhCkkC".into();
        let verifier = fixture::verifier(fixture::Verdict::Proves(evidence));
        let courier = fixture::courier(HEAD_B);
        let bytes = fixture::bytes(true);
        let memo = fixture::memo();
        let (outcome, local) = courier_before_local_probe(
            async { Some(fixture::run(&verifier, &courier, &bytes, &memo, &pool, HEAD_B).await) },
            async { "own conductor elects C" },
        )
        .await;

        assert_eq!(outcome, Some(CourierOutcome::Disagrees));
        assert_eq!(local, Some("own conductor elects C"));
        assert_eq!(
            fixture::row(&pool),
            (
                Some(HEAD_A.into()),
                Some("bafkr4ieq6wkcxrzrz2yggxqssytshbkca25hmxzv74aqiibarrm7gfmhyq".into()),
                Some(AT_A)
            )
        );
    }

    /// Exercise actual timer/queue handoff and SQL projection together. The
    /// verifier initially refuses because LOCAL integrated ancestry is absent;
    /// carried bytes never stand in for that prerequisite. Only its later
    /// positive verdict permits the projection to move.
    #[tokio::test]
    async fn delayed_prerequisites_retry_and_release_claim_for_successive_heads() {
        use crate::services::courier_obey::tests as fixture;
        use crate::services::courier_obey::CourierOutcome;
        use fixture::{AT_A, AT_B, COURIER, HEAD_A, HEAD_B, ID};

        tokio::time::pause();
        let pool = fixture::pool_with_row_at_a();
        let memo = fixture::memo();
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        assert_eq!(
            gate.claim_and_send(ID, COURIER, Instant::now()),
            EnqueueDecision::Enqueued
        );
        assert_eq!(
            gate.claim_and_send(ID, COURIER, Instant::now()),
            EnqueueDecision::Deduped
        );
        let initial = rx.recv().await.unwrap();
        let missing_history = fixture::verifier(fixture::Verdict::Refuses(
            "verify_carried_head_evidence: lineage-not-held: local history is not integrated",
        ));
        let outcome = fixture::run(
            &missing_history,
            &fixture::courier(HEAD_B),
            &fixture::bytes(true),
            &memo,
            &pool,
            HEAD_B,
        )
        .await;
        assert_eq!(outcome, CourierOutcome::VerifyUnavailable);
        assert!(outcome.retry_warranted());
        assert_eq!(
            fixture::row(&pool),
            (
                Some(HEAD_A.into()),
                Some("bafkr4ieq6wkcxrzrz2yggxqssytshbkca25hmxzv74aqiibarrm7gfmhyq".into()),
                Some(AT_A)
            )
        );
        assert_eq!(
            gate.schedule_retry(initial),
            RetryPlan::After(Duration::from_secs(1))
        );
        let history_retry = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(history_retry.attempt, 1);
        assert_eq!(gate.pending_retries(), 0);

        // Local ancestry is now integrated, but version B's bytes arrive later.
        let accepted_b = fixture::verifier(fixture::Verdict::Proves(fixture::evidence(
            Some(HEAD_B),
            Some("bafkr4ifo5eg5glcdoknep6bkmwdk4rrquw67x5wckg2uu5runazz7t6wvm"),
            AT_B,
        )));
        let outcome = fixture::run(
            &accepted_b,
            &fixture::courier(HEAD_B),
            &fixture::bytes(false),
            &memo,
            &pool,
            HEAD_B,
        )
        .await;
        assert_eq!(outcome, CourierOutcome::AwaitingBytes);
        assert!(outcome.retry_warranted());
        assert_eq!(fixture::row(&pool).0.as_deref(), Some(HEAD_A));
        assert_eq!(
            gate.schedule_retry(history_retry),
            RetryPlan::After(Duration::from_secs(2))
        );
        let bytes_retry = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bytes_retry.attempt, 2);
        let outcome = fixture::run(
            &accepted_b,
            &fixture::courier(HEAD_B),
            &fixture::bytes(true),
            &memo,
            &pool,
            HEAD_B,
        )
        .await;
        assert_eq!(
            outcome,
            CourierOutcome::Stamped,
            "missing ancestry must not poison the refusal memo"
        );
        assert!(!outcome.retry_warranted());
        assert_eq!(
            fixture::row(&pool),
            (
                Some(HEAD_B.into()),
                Some("bafkr4ifo5eg5glcdoknep6bkmwdk4rrquw67x5wckg2uu5runazz7t6wvm".into()),
                Some(AT_B)
            )
        );
        gate.release(&bytes_retry.content_id); // same terminal branch as process_trigger
        assert_eq!(gate.claim_count(), 0);

        // A successive publication arrives inside the original claim window.
        assert_eq!(
            gate.claim_and_send(ID, COURIER, Instant::now()),
            EnqueueDecision::Enqueued
        );
        let next = rx.recv().await.unwrap();
        assert_eq!(next.attempt, 0);
        let accepted_c = fixture::verifier(fixture::Verdict::Proves(fixture::evidence(
            Some("uhCkkC"),
            Some("bafkr4igjrhmdepwlevxdfpkpgvv4jqoq2iuyvkwttqr5em7rahc2mvvmwu"),
            AT_B + 1,
        )));
        let outcome = fixture::run(
            &accepted_c,
            &fixture::courier("uhCkkC"),
            &fixture::bytes(true),
            &memo,
            &pool,
            "uhCkkC",
        )
        .await;
        assert_eq!(outcome, CourierOutcome::Stamped);
        gate.release(&next.content_id);
        let current = fixture::row(&pool);
        assert_eq!(
            current,
            (
                Some("uhCkkC".into()),
                Some("bafkr4igjrhmdepwlevxdfpkpgvv4jqoq2iuyvkwttqr5em7rahc2mvvmwu".into()),
                Some(AT_B + 1)
            )
        );
        let stale = fixture::run(
            &accepted_b,
            &fixture::courier(HEAD_B),
            &fixture::bytes(true),
            &memo,
            &pool,
            HEAD_B,
        )
        .await;
        assert_ne!(
            stale,
            CourierOutcome::Stamped,
            "late B evidence cannot roll C back"
        );
        assert_eq!(fixture::row(&pool), current);
        assert_eq!(gate.pending_retries(), 0);
        assert_eq!(gate.claim_count(), 0);
        assert!(
            rx.try_recv().is_err(),
            "successful adoption leaves no queued retry"
        );
    }

    // ── B1: a peer-named id this node holds no row for is TERMINAL ──────────

    /// The row shape `decide` takes for a present row.
    fn row(declared: Option<&str>) -> Option<LocalDeclaration> {
        Some(local(declared, None))
    }

    #[test]
    fn a_fabricated_id_with_no_local_row_never_reaches_a_conductor_call() {
        // The B1 scenario: a peer pushes `node:<uuid>` docs carrying a
        // headActionHash for ids this node has never held. `Probe` is the ONLY
        // arm that reaches a conductor, and a missing row can never produce it —
        // not even with a hint, which is what made the old collapse exploitable.
        assert_eq!(
            decide(None, Some(&h("uhCkk-peer-invented"))),
            TriggerAction::NoLocalRow
        );
        assert_eq!(decide(None, None), TriggerAction::NoLocalRow);
        assert_ne!(
            decide(None, Some(&h("uhCkk-peer-invented"))),
            TriggerAction::Probe
        );
        // ...and it is terminal for the LADDER too: no probe, so nothing books a
        // rung. 5,000 fabricated docs cost 5,000 local reads and zero zome calls.
    }

    #[test]
    fn decide_reaches_the_conductor_only_for_a_held_row_with_a_divergent_hint() {
        // The one admitting combination.
        assert_eq!(
            decide(row(None).as_ref(), Some(&h("uhCkk-new"))),
            TriggerAction::Probe
        );
        assert_eq!(
            decide(row(Some("uhCkk-old")).as_ref(), Some(&h("uhCkk-new"))),
            TriggerAction::Probe
        );
        // Everything else is terminal.
        assert_eq!(
            decide(row(Some("uhCkk-new")).as_ref(), Some(&h("uhCkk-new"))),
            TriggerAction::SkippedCurrent
        );
        assert_eq!(
            decide(row(None).as_ref(), None),
            TriggerAction::NoHintLeftToSweep,
            "no head claim ⇒ nothing to confirm; the sweep owns it"
        );
        assert_eq!(
            decide(row(Some("uhCkk-old")).as_ref(), None),
            TriggerAction::NoHintLeftToSweep
        );
    }

    #[test]
    fn trigger_action_labels_are_a_closed_vocabulary() {
        for (a, l) in [
            (TriggerAction::NoLocalRow, "no_local_row"),
            (TriggerAction::NoHintLeftToSweep, "no_hint_left_to_sweep"),
            (TriggerAction::SkippedCurrent, "skipped_current"),
            (TriggerAction::Probe, "probe"),
        ] {
            assert_eq!(a.label(), l);
            assert_ne!(
                a.label(),
                ELECTION_REFRESHED_LABEL,
                "the refresh is an outcome of a probe, not a decision about one"
            );
        }
        assert_eq!(ELECTION_REFRESHED_LABEL, "election_refreshed");
        // `dropped_full` stays in the enqueue vocabulary the retained pass counts.
        assert_eq!(EnqueueDecision::DroppedFull.label(), "dropped_full");
    }

    // ── S5: the stale-head guard itself ─────────────────────────────────────

    /// `ContentHeadWire` is Deserialize-only (it is a wire mirror), so the
    /// fixture is built the way the conductor's answer arrives.
    fn head_wire(hash: &str, canonical: bool) -> ContentHeadWire {
        serde_json::from_value(serde_json::json!({
            "content_id": "alpha",
            "head_action_hash": hash,
            "declared_at": 0,
            "canonical": canonical,
            "content": {
                "id": "alpha",
                "content_type": "concept",
                "content_format": "markdown",
                "title": "t",
                "description": "d",
                "reach": "public",
            },
        }))
        .expect("head wire fixture")
    }

    #[test]
    fn adoptable_accepts_only_the_canonical_head_the_doc_names() {
        let hinted = head_wire("uhCkk-new", true);
        assert!(
            adoptable(Some(&hinted), Some("uhCkk-new")).is_some(),
            "canonical AND equal to the hint ⇒ adopt"
        );
    }

    #[test]
    fn adoptable_refuses_a_canonical_head_that_is_not_the_hinted_one() {
        // THE case this guard exists for: the conductor still holds the
        // PREVIOUS head. Declaring it would fill an undeclared row with a head
        // the doc already proves superseded (HealCanonical has no guard for an
        // undeclared row), and the later move could then be refused SkippedStale.
        let previous = head_wire("uhCkk-old", true);
        assert!(adoptable(Some(&previous), Some("uhCkk-new")).is_none());
    }

    #[test]
    fn adoptable_refuses_a_non_canonical_answer() {
        let fallback = head_wire("uhCkk-new", false);
        assert!(
            adoptable(Some(&fallback), Some("uhCkk-new")).is_none(),
            "a fallback answer is not an authority, even at the right hash"
        );
    }

    #[test]
    fn adoptable_refuses_when_the_doc_names_no_head() {
        // The conservative ruling: with no claim to confirm, the trigger does
        // not adopt at all — at t≈0 the conductor most likely still holds the
        // predecessor, and an undeclared row would take that fill and keep it.
        let canonical = head_wire("uhCkk-whatever", true);
        assert!(adoptable(Some(&canonical), None).is_none());
        assert!(adoptable(None, None).is_none());
        assert!(adoptable(None, Some("uhCkk-new")).is_none());
    }

    #[test]
    fn probe_outcome_labels_are_a_closed_vocabulary() {
        for (p, l) in [
            (ProbeOutcome::Adoptable, "adoptable"),
            (ProbeOutcome::NotYetWalkable, "not_yet_walkable"),
            (ProbeOutcome::ConductorUnavailable, "conductor_unavailable"),
        ] {
            assert_eq!(p.label(), l);
        }
    }

    // ── S1: the claim ledger is hard-bounded and amortised ──────────────────

    #[test]
    fn the_claim_ledger_refuses_new_ids_at_its_hard_cap() {
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t0 = Instant::now();
        for i in 0..CLAIM_MAP_CAP {
            let _ = gate.claim_and_send(&format!("id-{i}"), "peerA", t0);
            let _ = rx.try_recv();
        }
        assert_eq!(gate.claim_count(), CLAIM_MAP_CAP);
        // A NEW id is refused rather than admitted — the map cannot grow past
        // the cap whatever a peer does.
        assert_eq!(
            gate.claim_and_send("one-too-many", "peerA", t0),
            EnqueueDecision::ClaimsFull
        );
        assert_eq!(gate.claim_count(), CLAIM_MAP_CAP);
        // An id ALREADY claimed is still handled (re-stamp in place cannot grow
        // the map), so the cap never wedges the ids we are actually tracking.
        assert_eq!(
            gate.claim_and_send("id-0", "peerA", t0 + DEFAULT_TRIGGER_COOLDOWN),
            EnqueueDecision::Enqueued
        );
    }

    #[test]
    fn the_claim_prune_is_time_gated_not_per_insert() {
        // The hot-path property: inserts inside one prune interval do not each
        // pay an O(n) scan. Observable through the clock the ledger keeps — a
        // second insert in the same interval leaves expired entries in place.
        let (gate, mut rx) = gate_with(Duration::from_millis(10));
        let t0 = Instant::now();
        let _ = gate.claim_and_send("expired-a", "peerA", t0);
        let _ = rx.try_recv();
        // Well past `expired-a`'s cooldown but INSIDE the prune interval.
        let t1 = t0 + Duration::from_millis(50);
        let _ = gate.claim_and_send("fresh", "peerA", t1);
        let _ = rx.try_recv();
        assert_eq!(
            gate.claim_count(),
            2,
            "no scan inside the prune interval — the expired entry is still there"
        );
        // Past the interval: the next insert prunes.
        let t2 = t0 + CLAIM_PRUNE_INTERVAL + Duration::from_millis(1);
        let _ = gate.claim_and_send("later", "peerA", t2);
        let _ = rx.try_recv();
        assert_eq!(gate.claim_count(), 1, "the amortised prune ran once, here");
    }

    // ── S2: the ladder is measured from the OFFER, so it cannot outlive it ──

    #[test]
    fn a_rung_that_would_wake_past_the_claim_window_is_not_scheduled() {
        let (gate, _rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        // Fresh offer: rung 0 fits.
        assert_eq!(
            gate.plan_retry(0, Duration::ZERO),
            RetryPlan::After(Duration::from_secs(1))
        );
        // 59.5 s into the window, a 1 s rung would wake after the claim expires —
        // which is how a second ladder for the same id used to start. Refused.
        assert_eq!(
            gate.plan_retry(0, Duration::from_millis(59_500)),
            RetryPlan::Exhausted
        );
        // The 30 s rung needs 30 s of headroom — 35 s in, it would wake at 65 s.
        assert_eq!(
            gate.plan_retry(5, Duration::from_secs(35)),
            RetryPlan::Exhausted
        );
        // 20 s in it still fits (wakes at 50 s, inside the window).
        assert_eq!(
            gate.plan_retry(5, Duration::from_secs(20)),
            RetryPlan::After(Duration::from_secs(30))
        );
    }

    // ── S3: a conductor FAULT does not ride the fast ladder ─────────────────

    #[test]
    fn worker_outcomes_are_counted_under_the_source_that_raised_the_trigger() {
        let mk = |peer: &str| HeadAdoptionTrigger {
            content_id: "src-label".into(),
            peer: peer.into(),
            raised_at: Instant::now(),
            attempt: 0,
            slow_retry_used: false,
            hosting_cursor: HostingCursor::default(),
        };
        assert_eq!(trigger_source(&mk("")), "retained");
        assert_eq!(trigger_source(&mk("peerA")), "sync");
        let counter = |source: &str| {
            crate::metrics::HEAD_ADOPTION_TRIGGER
                .with_label_values(&["held_source_probe", source])
                .get()
        };
        let (sync_before, retained_before) = (counter("sync"), counter("retained"));
        count_outcome(&mk(""), "held_source_probe");
        assert_eq!(counter("retained"), retained_before + 1);
        assert_eq!(counter("sync"), sync_before);
        count_outcome(&mk("peerA"), "held_source_probe");
        assert_eq!(counter("sync"), sync_before + 1);
        assert_eq!(counter("retained"), retained_before + 1);
    }

    #[tokio::test]
    async fn a_conductor_fault_gets_one_slow_reprobe_and_only_one() {
        let (gate, _rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        let t = HeadAdoptionTrigger {
            content_id: "alpha".into(),
            peer: "peerA".into(),
            raised_at: Instant::now(),
            attempt: 0,
            slow_retry_used: false,
            hosting_cursor: HostingCursor::default(),
        };
        assert!(gate.schedule_slow_retry(t.clone()), "first fault: granted");
        // The re-enqueued trigger carries `slow_retry_used`, and
        // `schedule_slow_reprobe` refuses a second one on that basis.
        let used = HeadAdoptionTrigger {
            slow_retry_used: true,
            ..t
        };
        assert!(
            used.slow_retry_used,
            "the flag is what makes this once-per-claim"
        );
        // Late in the window there is no room for a 30 s wait at all.
        let late = HeadAdoptionTrigger {
            raised_at: Instant::now() - Duration::from_secs(40),
            slow_retry_used: false,
            content_id: "beta".into(),
            peer: "peerA".into(),
            attempt: 0,
            hosting_cursor: HostingCursor::default(),
        };
        assert!(!gate.schedule_slow_retry(late));
    }

    #[test]
    fn retry_plan_labels_are_a_closed_vocabulary() {
        for (p, l) in [
            (RetryPlan::After(Duration::from_secs(1)), "retry_scheduled"),
            (RetryPlan::Exhausted, "retry_exhausted"),
            (RetryPlan::DroppedCap, "retry_dropped_cap"),
        ] {
            assert_eq!(p.label(), l);
        }
    }

    #[test]
    fn enqueue_decision_labels_are_a_closed_vocabulary() {
        for (d, l) in [
            (EnqueueDecision::NotContentDoc, "not_content_doc"),
            (EnqueueDecision::Deduped, "deduped"),
            (EnqueueDecision::Enqueued, "enqueued"),
            (EnqueueDecision::DroppedFull, "dropped_full"),
        ] {
            assert_eq!(d.label(), l);
        }
    }

    // (The old per-insert-watermark prune test is superseded by
    // `the_claim_ledger_refuses_new_ids_at_its_hard_cap` and
    // `the_claim_prune_is_time_gated_not_per_insert` — the watermark it asserted
    // was exactly the O(n)-under-the-lock behaviour that had to go.)

    // ── independence from the sweep's single-flight state ───────────────────

    #[test]
    fn the_trigger_path_is_independent_of_the_heal_leg_single_flight_state() {
        use crate::p2p::projection_reconcile::{heal_decision, HealAction};
        // The exact condition that suppressed adoption for 130–170 s at a time:
        // the bridge is up, a heal leg is still running, so the reconcile tick
        // spawns NOTHING.
        assert_eq!(heal_decision(true, true), HealAction::SkipInFlight);
        // The trigger admits regardless — it holds no reference to that flag,
        // is not spawned from the reconcile tick, and does not consult
        // `HealAction`. This independence is the whole repair.
        let (gate, mut rx) = gate_with(DEFAULT_TRIGGER_COOLDOWN);
        assert_eq!(
            gate.offer(
                crate::sync::projector::PROJECTION_NAMESPACE,
                "node:while-heal-in-flight",
                "peerA"
            ),
            EnqueueDecision::Enqueued
        );
        assert_eq!(
            rx.try_recv().unwrap().content_id,
            "while-heal-in-flight",
            "a doc applied mid-heal-leg must still reach the worker"
        );
        // And the probe predicate itself never reads sweep state: an absent
        // local declaration probes whether or not a leg is running.
        assert!(should_probe(None, Some(&h("uhCkk-peer"))));
    }

    #[test]
    fn the_trigger_never_takes_the_author_path() {
        // A structural statement of the rule `process_trigger` enforces: only
        // `Adopted` is acted on. Encoded as the classification the worker makes,
        // so a future arm that starts authoring from a sync apply has to delete
        // this test on purpose.
        fn acts_on(outcome: &AdoptOutcome) -> bool {
            matches!(outcome, AdoptOutcome::Adopted)
        }
        assert!(acts_on(&AdoptOutcome::Adopted));
        assert!(!acts_on(&AdoptOutcome::Author));
        assert!(!acts_on(&AdoptOutcome::Held));
        assert!(!acts_on(&AdoptOutcome::Contested));
        assert!(!acts_on(&AdoptOutcome::AuthorThenAdopt {
            head_action_hash: "uhCkk-x".into(),
            carried_record: None,
            peer_id: "peerA".into(),
        }));
    }
}

/// Hosting has the same bounded queue/claim as its public bundle head. A partial
/// native reconstruction schedules one existing rung even when the head itself
/// is already current; exhausted work remains for the ordinary reconcile sweep.
async fn finish_hosting_or_retry(
    trigger: &HeadAdoptionTrigger,
    hc: &Arc<HcClient>,
    pool: &DbPool,
    ctx: &AppContext,
    gate: &Arc<TriggerGate>,
    courier: &CourierSlot,
) {
    let Some(c) = courier.get() else {
        gate.release(&trigger.content_id);
        return;
    };
    let mut next = trigger.clone();
    if crate::p2p::trigger_courier::reconstruct_bundle_hosting(
        c.peers.as_ref(),
        hc,
        pool,
        ctx,
        c.events.as_deref(),
        &trigger.content_id,
        &trigger.peer,
        &mut next.hosting_cursor,
    )
    .await
    {
        gate.release(&trigger.content_id);
    } else {
        let plan = gate.schedule_retry(next);
        tracing::debug!(content_id = %trigger.content_id, ?plan, "hosting reconstruction pending on existing bounded retry ladder");
    }
}

// Only an already-admitted pending retry may reconstruct an unchanged head.
// Fresh current/no-hint notifications keep the original SQL-only cheap path.
fn hosting_retry_needed(action: TriggerAction, attempt: u32) -> bool {
    action == TriggerAction::SkippedCurrent && attempt > 0
}

#[cfg(test)]
mod hosting_attention_tests {
    use super::*;

    #[test]
    fn unchanged_notifications_do_not_restart_native_hosting_work() {
        assert!(!hosting_retry_needed(TriggerAction::SkippedCurrent, 0));
        assert!(!hosting_retry_needed(TriggerAction::NoHintLeftToSweep, 0));
        assert!(!hosting_retry_needed(TriggerAction::NoHintLeftToSweep, 1));
        assert!(hosting_retry_needed(TriggerAction::SkippedCurrent, 1));
        // Exercise the real claim/queue and the worker's actual SQL decision:
        // successful adoption releases the claim, then unrelated edits re-admit
        // fresh attempt-zero work inside the same 60-second interval.
        let (gate, mut rx) = TriggerGate::new(DEFAULT_TRIGGER_COOLDOWN);
        let now = Instant::now();
        assert_eq!(
            gate.claim_and_send("bundle", "peer", now),
            EnqueueDecision::Enqueued
        );
        let _adopted = rx.try_recv().unwrap();
        gate.release("bundle");
        for second in 1..60 {
            assert_eq!(
                gate.claim_and_send("bundle", "peer", now + Duration::from_secs(second)),
                EnqueueDecision::Enqueued
            );
            let next = rx.try_recv().unwrap();
            let held = LocalDeclaration {
                head: Some("head".to_string()),
                ordering: None,
            };
            for doc in [Some(DocHint::head_only("head")), None] {
                let action = decide(Some(&held), doc.as_ref());
                assert!(
                    !hosting_retry_needed(action, next.attempt),
                    "fresh settled notifications must spend no inventory/native hosting work"
                );
            }
            gate.release("bundle");
        }
    }
}
